//! The lists of the files, and what patches change of them.
//!
//! ```text
//! 2                               how many entries
//! iRightHandType   1   4          entry 0: `variable_name`, `value_a`, `value_b`, a line each
//! iLeftHandType    0   0          entry 1
//! ```

use array_patch::{ArrayEdit, OutOfRange, Ranked};
use serde::Serialize;

use crate::{
    Counts, Result, Str,
    lines::{Lines, WriteLine as _, is_count},
};

/// An entry of a list.
pub(crate) trait Entry<'a>: Clone + PartialEq {
    /// The names of its lines, if it always has as many of them and more than one: these can be
    /// changed one by one.
    const FIELDS: &'static [&'static str] = &[];

    /// Can an entry start with this line? The number before the next list cannot.
    fn starts_with(line: &str) -> bool;

    fn read(lines: &mut Lines<'_, 'a>, counts: Counts) -> Result<Self>;

    fn write(&self, out: &mut String);

    /// Takes one of [`Self::FIELDS`] from another entry.
    fn take_field(&mut self, _field: usize, _from: Self) {}

    /// Its lines as one.
    fn text(&self) -> String {
        let mut text = String::new();
        self.write(&mut text);
        text.trim_end().replace("\r\n", " ")
    }

    fn field_text(&self, field: usize) -> String {
        let mut text = String::new();
        self.write(&mut text);
        text.lines().nth(field).unwrap_or_default().to_owned()
    }
}

/// A name, or a `name:time`.
impl<'a> Entry<'a> for Str<'a> {
    fn starts_with(line: &str) -> bool {
        !line.trim().is_empty() && !is_count(line)
    }

    fn read(lines: &mut Lines<'_, 'a>, counts: Counts) -> Result<Self> {
        let is_name = |line: &str| match counts {
            Counts::Exact => !line.trim().is_empty(),
            Counts::Ignored => Self::starts_with(line),
        };
        lines.next_if("a name", is_name).map(Str::Borrowed)
    }

    fn write(&self, out: &mut String) {
        out.line(self);
    }
}

/// Reads the number of entries and the entries.
pub(crate) fn read_list<'a, T: Entry<'a>>(
    lines: &mut Lines<'_, 'a>,
    name: &'static str,
    counts: Counts,
) -> Result<Vec<T>> {
    let count: usize = lines.number(format_args!("{name}_len: usize"))?;
    let mut entries = Vec::new();
    match counts {
        Counts::Exact => {
            while entries.len() < count {
                if lines.peek().is_none_or(|line| line.trim().is_empty()) {
                    let found = entries.len();
                    return Err(lines.error(format_args!("expected {count} {name}, but there are only {found}")));
                }
                entries.push(T::read(lines, counts)?);
            }
        }
        Counts::Ignored => {
            while lines.peek().is_some_and(T::starts_with) {
                entries.push(T::read(lines, counts)?);
            }
        }
    }
    Ok(entries)
}

pub(crate) fn write_list<'a, T: Entry<'a>>(out: &mut String, entries: &[T]) {
    out.line(entries.len());
    for entry in entries {
        entry.write(out);
    }
}

/// What mods change of a list. Every index is one of the template's list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ListPatch<T> {
    /// Changes of single lines of entries.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Ranked<FieldEdit<T>>>,
    /// Changes of whole entries.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<Ranked<ArrayEdit<T>>>,
}

/// Changes one line of an entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldEdit<T> {
    pub entry: usize,
    /// Its line in the entry.
    pub field: usize,
    /// Has the new value in that line.
    pub from: T,
}

impl<T> Default for ListPatch<T> {
    fn default() -> Self {
        Self { fields: Vec::new(), entries: Vec::new() }
    }
}

impl<T> ListPatch<T> {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.entries.is_empty()
    }

    pub fn merge(&mut self, mut other: Self) {
        self.fields.append(&mut other.fields);
        self.entries.append(&mut other.entries);
    }
}

impl<T> ListPatch<T> {
    /// Applies the changes of all mods. Returns what does not fit: all others are applied.
    #[expect(private_bounds, reason = "the entries of the files are all there are")]
    pub fn apply<'a>(self, list: &mut Vec<T>) -> Vec<OutOfRange>
    where
        T: Entry<'a>,
    {
        let Self { mut fields, mut entries } = self;
        let mut errors = Vec::new();
        fields.sort_by_key(|edit| edit.priority); // stable

        for Ranked { priority, value: FieldEdit { entry, field, from } } in fields {
            let Some(target) = list.get_mut(entry) else {
                errors.push(OutOfRange { range: entry..entry.saturating_add(1), len: list.len(), priority });
                continue;
            };
            target.take_field(field, from.clone());

            // A mod of a lower priority puts another entry there: this field is still to win.
            for edit in entries.iter_mut().filter(|edit| edit.priority < priority) {
                if let ArrayEdit::Replace { range, values } = &mut edit.value
                    && let Some(at) = entry.checked_sub(range.start)
                    && let Some(value) = values.get_mut(at)
                {
                    value.take_field(field, from.clone());
                }
            }
        }
        errors.extend(array_patch::apply(list, entries));
        errors
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim_set::Condition;

    fn condition(value_a: i32, value_b: i32) -> Condition<'static> {
        Condition { variable_name: "i".into(), value_a, value_b }
    }

    fn set_b(value_b: i32) -> FieldEdit<Condition<'static>> {
        FieldEdit { entry: 0, field: 2, from: condition(0, value_b) }
    }

    #[test]
    fn a_field_wins_over_an_entry_of_a_lower_priority_only() {
        let replace = ArrayEdit::Replace { range: 0..1, values: vec![condition(7, 7)] };
        let patch = |field, entry| ListPatch {
            fields: vec![Ranked::new(set_b(5), field)],
            entries: vec![Ranked::new(replace.clone(), entry)],
        };
        let merged = |patch: ListPatch<_>| {
            let mut list = vec![condition(1, 1)];
            assert!(patch.apply(&mut list).is_empty());
            list
        };
        assert_eq!(merged(patch(2, 1)), [condition(7, 5)]);
        assert_eq!(merged(patch(1, 2)), [condition(7, 7)]);
    }

    #[test]
    fn a_field_of_no_entry_is_an_error() {
        let patch = ListPatch { fields: vec![Ranked::new(set_b(5), 3)], entries: Vec::new() };
        let mut list: Vec<Condition<'_>> = Vec::new();
        assert_eq!(patch.apply(&mut list), [OutOfRange { range: 0..1, len: 0, priority: 3 }]);
    }

    #[test]
    fn the_number_of_a_list_may_be_wrong() {
        let lines = ["7", "a:0", "b:1"];
        let read = |counts| read_list::<Str<'_>>(&mut Lines::new("7\na:0\nb:1", &lines), "triggers", counts);
        assert_eq!(read(Counts::Ignored).unwrap(), ["a:0", "b:1"]);
        assert!(read(Counts::Exact).unwrap_err().message().contains("expected 7 triggers, but there are only 2"));
    }
}
