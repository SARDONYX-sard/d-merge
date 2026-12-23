//! What a Nemesis patch changes of a file of lines.
//!
//! The lines have no keys, so a change is known by which lines of the template's file it replaces. A
//! file is a sequence of single lines and of [lists](ListPatch), e.g. a clip's movement:
//!
//! ```text
//! 200              a line: `clip_id`
//! 2                a line: `duration`
//! 1                a list: `translations`, 1 entry
//! 2 0 0 0
//! 1                a list: `rotations`, 1 entry
//! 2 0 0 0 1
//! ```
//!
//! A change is taken apart along that sequence. What cannot be known, and is guessed:
//!
//! - The numbers before the lists are not used: mods often leave them as they were. An entry is told
//!   by its first line, and the next list by its number.
//! - A mod's tool finds the changes of lines, not of entries, so a change can start in one entry and end
//!   in the next one. Then the entries are read again with the change in them.
//! - Lines added between two lists are of the first one.

mod list;
mod marked;
mod marked_file;

use std::ops::Range;

use array_patch::{ArrayEdit, Ranked};

pub(crate) use self::{
    list::{Entry, read_list, write_list},
    marked_file::{ChangeReader, List, MarkedFile},
};
pub use self::{
    list::{FieldEdit, ListPatch},
    marked::has_changes,
};
use crate::{Result, Str};

/// What a patch does to one place of a file, to compare the patches of mods.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    /// Puts a value there.
    Value(String),
    /// Puts values at these entries of a list. `None` removes one.
    Entries(Vec<(usize, Option<String>)>),
    /// Only adds to a list, which all mods can do.
    Added,
}

/// The single lines of an entry that a patch changes.
pub(crate) type LineEdits<'a, const N: usize> = [Option<Ranked<&'a str>>; N];

/// The higher priority wins. With equal ones, the later.
pub(crate) fn merge_line<T>(edit: &mut Option<Ranked<T>>, other: Option<Ranked<T>>) {
    let priority = |edit: &Option<Ranked<T>>| edit.as_ref().map(|edit| edit.priority);
    if other.is_some() && priority(&other) >= priority(edit) {
        *edit = other;
    }
}

pub(crate) fn merge_lines<'a, const N: usize>(edits: &mut LineEdits<'a, N>, others: LineEdits<'a, N>) {
    for (edit, other) in edits.iter_mut().zip(others) {
        merge_line(edit, other);
    }
}

/// The changed lines by their names, for a debug file.
pub(crate) fn serialize_lines<S: serde::Serializer, const N: usize>(
    map: &mut S::SerializeStruct,
    names: [&'static str; N],
    edits: &LineEdits<'_, N>,
) -> std::result::Result<(), S::Error> {
    use serde::ser::SerializeStruct as _;
    for (name, edit) in names.into_iter().zip(edits) {
        if let Some(edit) = edit {
            map.serialize_field(name, edit)?;
        }
    }
    Ok(())
}

pub(crate) fn written_lines<const N: usize>(
    names: [&'static str; N],
    edits: &LineEdits<'_, N>,
    found: &mut Vec<(String, Written)>,
) {
    for (name, edit) in names.into_iter().zip(edits) {
        if let Some(edit) = edit {
            found.push((name.to_owned(), Written::Value(edit.value.to_owned())));
        }
    }
}

/// e.g. `conditions/[3]/value_b`, and `conditions` for whole entries.
pub(crate) fn written_list<'a, T: Entry<'a>>(name: &str, patch: &ListPatch<T>, found: &mut Vec<(String, Written)>) {
    for Ranked { value: FieldEdit { entry, field, from }, .. } in &patch.fields {
        let field_name = T::FIELDS.get(*field).copied().unwrap_or_default();
        found.push((format!("{name}/[{entry}]/{field_name}"), Written::Value(from.field_text(*field))));
    }
    for edit in &patch.entries {
        let written = edit
            .value
            .written()
            .map(|entries| Written::Entries(entries.map(|(index, entry)| (index, entry.map(Entry::text))).collect()));
        found.push((name.to_owned(), written.unwrap_or(Written::Added)));
    }
}

/// The patch of a file that is only a list of names, a line each. e.g. the projects:
///
/// ```text
/// ChickenProject.txt
/// HareProject.txt
/// <!-- MOD_CODE ~nemesis~ OPEN -->
/// NemesisBehavior.txt
/// <!-- CLOSE -->
/// ```
/// Some have the number of names before them.
///
/// # Errors
/// The changes are not marked right.
pub fn parse_names(patch: &str, priority: usize) -> Result<ListPatch<Str<'_>>> {
    let file = MarkedFile::parse(patch, priority)?;
    let all = file.original_len();
    let has_number = file.first_line().is_some_and(crate::lines::is_count);
    let list = List::of_lines(usize::from(has_number)..all, has_number);

    let mut names = ListPatch::default();
    file.for_each_change(|change| change.list(&list, &mut names))?;
    Ok(names)
}

/// `values` in place of `range` of a list with `len` entries.
fn push_edits<T>(
    edits: &mut Vec<Ranked<ArrayEdit<T>>>,
    range: Range<usize>,
    mut values: Vec<T>,
    len: usize,
    priority: usize,
) {
    if !range.is_empty() {
        let added = values.split_off(range.len().min(values.len()));
        let edit = if values.is_empty() {
            ArrayEdit::Remove { range: range.clone() }
        } else {
            ArrayEdit::Replace { range: range.clone(), values }
        };
        edits.push(Ranked::new(edit, priority));
        values = added;
    }
    if !values.is_empty() {
        let at = range.end;
        let edit = if at < len { ArrayEdit::Insert { at, values } } else { ArrayEdit::Push { values } };
        edits.push(Ranked::new(edit, priority));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(patch: &str) -> Vec<ArrayEdit<Str<'_>>> {
        let patch = parse_names(patch, 0).unwrap_or_else(|e| panic!("{e}"));
        patch.entries.into_iter().map(|edit| edit.value).collect()
    }

    const ADD: &str = "a\n<!-- MOD_CODE ~m~ OPEN -->\nx\ny\n<!-- CLOSE -->\nb\n";

    #[test]
    fn names_are_added_before_a_line() {
        let added = [ArrayEdit::Insert { at: 1, values: vec!["x".into(), "y".into()] }];
        assert_eq!(names(ADD), added);
        assert_eq!(names(&format!("2\n{ADD}")), added, "the number of names is not one of them");
    }

    #[test]
    fn names_are_added_at_the_end_or_removed() {
        let patch = "2\n<!-- MOD_CODE ~m~ OPEN -->\n<!-- ORIGINAL -->\na\n<!-- CLOSE -->\nb\n<!-- MOD_CODE ~m~ OPEN -->\nx\n<!-- CLOSE -->";
        assert_eq!(names(patch), [ArrayEdit::Remove { range: 0..1 }, ArrayEdit::Push { values: vec!["x".into()] }]);
    }

    #[test]
    fn more_new_entries_than_old_ones_stay_together() {
        let mut edits = Vec::new();
        push_edits(&mut edits, 1..2, vec!["x", "y", "z"], 3, 0);
        let mut list = vec!["0", "1", "2"];
        assert!(array_patch::apply(&mut list, edits).is_empty());
        assert_eq!(list, ["0", "x", "y", "z", "2"]);
    }

    #[test]
    fn the_higher_priority_wins_a_line() {
        let edit = |value, priority| [Some(Ranked::new(value, priority))];
        let mut edits = edit("low", 1);
        merge_lines(&mut edits, edit("high", 2));
        merge_lines(&mut edits, edit("lowest", 0));
        merge_lines(&mut edits, [None]);
        assert_eq!(edits, edit("high", 2));
    }
}
