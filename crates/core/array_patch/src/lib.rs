//! Edits of one array by several mods.
//!
//! Every index is one of the **template's** array, whatever the other edits do to it. So the edits of two
//! mods never shift each other, and two mods disagree about single elements:
//!
//! ```text
//! template        [0, 1, 2, 3]
//! mod a (1)       Replace 1..2 with [A]      Push [P]
//! mod b (2)       Remove 0..1                Insert at 2 [B]
//!              -> [A, B, 2, 3, P]
//! ```
#![deny(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::indexing_slicing)]
#![cfg_attr(test, allow(clippy::indexing_slicing, clippy::unwrap_used))]

use std::ops::Range;

/// One edit of an array.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArrayEdit<T> {
    /// Each value replaces one element of the range. With fewer values, the rest of the range is removed.
    Replace {
        range: Range<usize>,
        values: Vec<T>,
    },
    Remove {
        range: Range<usize>,
    },
    /// Puts the values before the element at this index.
    Insert {
        at: usize,
        values: Vec<T>,
    },
    /// Puts the values at the end.
    Push {
        values: Vec<T>,
    },
}

/// Something of a mod, and the priority of the mod. The higher one wins.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Ranked<T> {
    pub priority: usize,
    #[serde(flatten)]
    pub value: T,
}

impl<T> Ranked<T> {
    pub const fn new(value: T, priority: usize) -> Self {
        Self { priority, value }
    }
}

/// An edit that could not be applied: the template is not the one it was made for.
#[derive(Debug, Clone, PartialEq, Eq, snafu::Snafu)]
#[snafu(display("elements {}..{} cannot be removed: the array has {len}", range.start, range.end))]
pub struct OutOfRange {
    pub range: Range<usize>,
    pub len: usize,
    /// Of the mod whose edit this is.
    pub priority: usize,
}

impl<T> ArrayEdit<T> {
    /// What this writes to the elements that the template has: the index, and `None` for a removed one.
    ///
    /// `None`: it only adds, so it can be in conflict with nothing.
    #[must_use]
    pub fn written(&self) -> Option<impl Iterator<Item = (usize, Option<&T>)>> {
        let (range, values) = match self {
            Self::Replace { range, values } => (range, values.as_slice()),
            Self::Remove { range } => (range, [].as_slice()),
            Self::Insert { .. } | Self::Push { .. } => return None,
        };
        let values = values.iter().map(Some).chain(std::iter::repeat(None));
        Some(range.clone().zip(values))
    }

    /// This edit without what it writes to the elements in `hidden`.
    ///
    /// e.g. a replace of `0..3` with `[a, b, c]`, without `1..2`: a replace of `0..1` with `[a]`, and one of
    /// `2..3` with `[c]`.
    #[must_use]
    pub fn without(self, hidden: &[Range<usize>]) -> Vec<Self> {
        let is_shown = |index: &usize| !hidden.iter().any(|range| range.contains(index));
        match self {
            Self::Replace { range, values } => {
                let mut values = values.into_iter();
                let mut pieces: Vec<Self> = Vec::new();
                for index in range {
                    let value = values.next();
                    if !is_shown(&index) {
                        continue;
                    }
                    let next = index.saturating_add(1);
                    match pieces.last_mut() {
                        Some(Self::Replace { range, values }) if range.end == index => {
                            range.end = next;
                            values.extend(value);
                        }
                        _ => pieces.push(Self::Replace { range: index..next, values: value.into_iter().collect() }),
                    }
                }
                pieces
            }
            Self::Remove { range } => {
                let mut pieces: Vec<Self> = Vec::new();
                for index in range.filter(is_shown) {
                    let next = index.saturating_add(1);
                    match pieces.last_mut() {
                        Some(Self::Remove { range }) if range.end == index => range.end = next,
                        _ => pieces.push(Self::Remove { range: index..next }),
                    }
                }
                pieces
            }
            edit => vec![edit],
        }
    }

    /// The same edit of other values.
    ///
    /// # Errors
    /// The first error of `convert`.
    pub fn try_map<U, E>(self, convert: impl FnMut(T) -> Result<U, E>) -> Result<ArrayEdit<U>, E> {
        let map = |values: Vec<T>| values.into_iter().map(convert).collect::<Result<Vec<U>, E>>();
        Ok(match self {
            Self::Replace { range, values } => ArrayEdit::Replace { range, values: map(values)? },
            Self::Remove { range } => ArrayEdit::Remove { range },
            Self::Insert { at, values } => ArrayEdit::Insert { at, values: map(values)? },
            Self::Push { values } => ArrayEdit::Push { values: map(values)? },
        })
    }

    /// The order of edits with the same priority.
    const fn rank(&self) -> u8 {
        match self {
            Self::Replace { .. } => 0,
            Self::Remove { .. } => 1,
            Self::Insert { .. } => 2,
            Self::Push { .. } => 3,
        }
    }
}

/// Applies the edits of all mods to one array.
///
/// - A higher priority overwrites what a lower one did to an element.
/// - What is added is kept from all mods, in the order of their priorities. With equal ones, in input order.
/// - Values for elements that the template does not have are appended last, so that nothing is lost.
///
/// Returns the edits that do not fit. All others are applied.
pub fn apply<T>(array: &mut Vec<T>, mut edits: Vec<Ranked<ArrayEdit<T>>>) -> Vec<OutOfRange> {
    let len = array.len();
    edits.sort_by_key(|edit| (edit.priority, edit.value.rank())); // stable

    // `None`: removed. It keeps its place until the end, because all indexes are of the template.
    let mut slots: Vec<Option<T>> = std::mem::take(array).into_iter().map(Some).collect();
    let mut inserts: Vec<(usize, Vec<T>)> = Vec::new();
    let mut tail: Vec<T> = Vec::new();
    let mut surplus: Vec<T> = Vec::new();
    let mut errors = Vec::new();

    for Ranked { priority, value } in edits {
        match value {
            ArrayEdit::Replace { range, values } => {
                let mut values = values.into_iter();
                let slots = slots.iter_mut().skip(range.start).take(range.len());
                for slot in slots {
                    *slot = values.next();
                }
                surplus.extend(values);
            }
            ArrayEdit::Remove { range } => match slots.get_mut(range.clone()) {
                Some(slots) => slots.fill_with(|| None),
                None => errors.push(OutOfRange { range, len, priority }),
            },
            ArrayEdit::Insert { at, values } if at < len => inserts.push((at, values)),
            ArrayEdit::Insert { values, .. } | ArrayEdit::Push { values } => tail.extend(values),
        }
    }

    inserts.sort_by_key(|(at, _)| *at); // stable
    let mut inserts = inserts.into_iter().peekable();
    for (index, slot) in slots.into_iter().enumerate() {
        while let Some((_, values)) = inserts.next_if(|(at, _)| *at == index) {
            array.extend(values);
        }
        array.extend(slot);
    }
    array.append(&mut tail);
    array.append(&mut surplus);
    errors
}

#[cfg(test)]
#[expect(clippy::single_range_in_vec_init, reason = "a list of ranges, which here has one")]
mod tests {
    use super::*;

    type Edit = ArrayEdit<&'static str>;

    fn replace(range: Range<usize>, values: &[&'static str]) -> Edit {
        Edit::Replace { range, values: values.to_vec() }
    }

    fn push(values: &[&'static str]) -> Edit {
        Edit::Push { values: values.to_vec() }
    }

    fn insert(at: usize, values: &[&'static str]) -> Edit {
        Edit::Insert { at, values: values.to_vec() }
    }

    fn remove(range: Range<usize>) -> Edit {
        Edit::Remove { range }
    }

    #[track_caller]
    fn check(edits: Vec<(usize, Edit)>, expected: &[&str]) {
        let mut array = vec!["0", "1", "2", "3"];
        let edits = edits.into_iter().map(|(priority, edit)| Ranked::new(edit, priority)).collect();
        assert_eq!(apply(&mut array, edits), []);
        assert_eq!(array, expected);
    }

    #[test]
    fn indexes_are_those_of_the_template() {
        check(
            vec![(2, remove(0..1)), (2, insert(2, &["B"])), (1, replace(1..2, &["A"])), (1, push(&["P"]))],
            &["A", "B", "2", "3", "P"],
        );
    }

    #[test]
    fn the_higher_priority_wins_each_element() {
        check(vec![(9, replace(1..3, &["x", "y"])), (1, replace(0..2, &["a", "b"]))], &["a", "x", "y", "3"]);
        check(vec![(9, replace(0..1, &["back"])), (1, remove(0..2))], &["back", "2", "3"]);
    }

    #[test]
    fn a_replace_can_shrink_or_go_past_the_end() {
        check(vec![(0, replace(1..4, &["x"]))], &["0", "x"]);
        check(vec![(0, replace(3..5, &["x", "y"])), (0, push(&["p"]))], &["0", "1", "2", "x", "p", "y"]);
        check(vec![(0, insert(9, &["x"]))], &["0", "1", "2", "3", "x"]);
    }

    #[test]
    fn what_is_added_is_kept_in_the_order_of_the_priorities() {
        check(
            vec![
                (2, insert(0, &["b"])),
                (1, insert(0, &["a"])),
                (3, push(&["z"])),
                (1, push(&["x"])),
                (1, push(&["y"])),
            ],
            &["a", "b", "0", "1", "2", "3", "x", "y", "z"],
        );
    }

    #[test]
    fn an_edit_out_of_range_does_not_stop_the_others() {
        let mut array = vec!["0"];
        let errors = apply(&mut array, vec![Ranked::new(remove(0..2), 5), Ranked::new(push(&["1"]), 6)]);
        assert_eq!(errors, [OutOfRange { range: 0..2, len: 1, priority: 5 }]);
        assert_eq!(array, ["0", "1"]);
    }

    #[test]
    fn a_hidden_range_leaves_the_rest() {
        assert_eq!(replace(0..3, &["a", "b", "c"]).without(&[1..2]), [replace(0..1, &["a"]), replace(2..3, &["c"])]);
        assert_eq!(replace(0..3, &["a", "b", "c"]).without(&[0..3]), []);
        assert_eq!(replace(1..3, &["b", "c"]).without(&[0..1, 3..9]), [replace(1..3, &["b", "c"])]);
        // Too few values remove the rest, also in a piece.
        assert_eq!(replace(0..4, &["a", "b"]).without(&[0..1]), [replace(1..4, &["b"])]);
        assert_eq!(remove(0..3).without(&[1..2]), [remove(0..1), remove(2..3)]);
        assert_eq!(push(&["a"]).without(&[0..9]), [push(&["a"])]);
    }

    #[test]
    fn written_elements() {
        let written = |edit: Edit| edit.written().map(|elements| elements.map(|(i, v)| (i, v.copied())).collect());
        assert_eq!(written(replace(1..3, &["x"])), Some(vec![(1, Some("x")), (2, None)]));
        assert_eq!(written(remove(0..1)), Some(vec![(0, None)]));
        assert_eq!(written(push(&["x"])), None);
    }
}
