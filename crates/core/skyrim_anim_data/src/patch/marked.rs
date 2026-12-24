//! A patch as it is written: the file of the template, with the changed lines marked.
//!
//! ```text
//! 200
//! <!-- MOD_CODE ~mymod~ OPEN -->
//! 0.5                                 the lines of the mod
//! <!-- ORIGINAL -->
//! 2                                   the lines of the template, which these replace
//! <!-- CLOSE -->
//! 1
//! <!-- MOD_CODE ~mymod~ OPEN -->
//! 0.1 0 0 0                           without `ORIGINAL`, they are added here
//! <!-- CLOSE -->
//! 0.5 0 0 0
//!
//! original:  200, 2, 1, "0.5 0 0 0"
//! changes:   1..2 -> 0.5    3..3 -> "0.1 0 0 0"
//! ```
//! `<!-- CONDITION START ^o^ -->` is an error, as it has no meaning in a patch. See `hkx_patch::nemesis`.

use std::ops::Range;

use crate::{Result, lines::error_at};

const CONDITION: &str = "`CONDITION` has no meaning in a patch: it tests the options of an animation list, in Nemesis' `behavior templates`. \
     Keep only the lines you want, and remove the `CONDITION` comments";

/// See the module docs. Blank lines mean nothing in a patch, and are not in it.
#[derive(Debug)]
pub(super) struct Marked<'a> {
    pub(super) text: &'a str,
    /// The lines of the template's file.
    pub(super) original: Vec<&'a str>,
    /// In the order of the file. None of them overlap.
    pub(super) changes: Vec<Change<'a>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Change<'a> {
    /// The lines of [`Marked::original`] that go. Empty: the new lines come before the one at its start.
    pub(super) range: Range<usize>,
    pub(super) lines: Vec<&'a str>,
}

/// Is anything marked in this patch? If not, it is a whole new entry of the file.
#[must_use]
pub fn has_changes(patch: &str) -> bool {
    comments(patch).any(|(_, marker)| matches!(marker, Marker::Open | Marker::Condition))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    Open,
    Original,
    Close,
    /// Only for the `behavior templates` of Nemesis.
    Condition,
}

impl Marker {
    /// `comment`: what is between `<!--` and `-->`. e.g. ` MOD_CODE ~mymod~ OPEN `
    fn of(comment: &str) -> Option<Self> {
        let comment = comment.trim();
        if comment.eq_ignore_ascii_case("ORIGINAL") {
            return Some(Self::Original);
        }
        if comment.eq_ignore_ascii_case("CLOSE") {
            return Some(Self::Close);
        }
        if comment.split_ascii_whitespace().next().is_some_and(|word| word.eq_ignore_ascii_case("CONDITION")) {
            return Some(Self::Condition);
        }
        let (id_start, id_end) = (comment.find('~')?, comment.rfind('~')?);
        let is_open = comment.get(..id_start)?.trim().eq_ignore_ascii_case("MOD_CODE")
            && comment.get(id_end..)?.trim_start_matches('~').trim().eq_ignore_ascii_case("OPEN");
        is_open.then_some(Self::Open)
    }
}

/// The markers in `text`, with all of the comment each is.
fn comments(text: &str) -> impl Iterator<Item = (&str, Marker)> {
    let mut rest = text;
    std::iter::from_fn(move || {
        loop {
            let (_, comment) = rest.split_at_checked(rest.find("<!--")?)?;
            let end = comment.find("-->")?.saturating_add("-->".len());
            let (comment, after) = comment.split_at_checked(end)?;
            rest = after;
            let inner = comment.trim_start_matches("<!--").trim_end_matches("-->");
            if let Some(marker) = Marker::of(inner) {
                return Some((comment, marker));
            }
        }
    })
}

impl<'a> Marked<'a> {
    pub(super) fn parse(text: &'a str) -> Result<Self> {
        let mut marked = Self { text, original: Vec::new(), changes: Vec::new() };
        // The change that is open, its `OPEN`, and whether its `ORIGINAL` came.
        let mut open: Option<(Change<'a>, &'a str, bool)> = None;

        let mut rest = text;
        for (comment, marker) in comments(text) {
            let (before, after) = split_around(rest, comment);
            rest = after;
            marked.add_lines(before, open.as_mut());

            open = match (marker, open) {
                (Marker::Condition, _) => return Err(error_at(text, comment, CONDITION)),
                (Marker::Open, None) => {
                    let at = marked.original.len();
                    Some((Change { range: at..at, lines: Vec::new() }, comment, false))
                }
                (Marker::Original, Some((change, opened, false))) => Some((change, opened, true)),
                (Marker::Close, Some((mut change, ..))) => {
                    change.range.end = marked.original.len();
                    if !(change.range.is_empty() && change.lines.is_empty()) {
                        marked.changes.push(change);
                    }
                    None
                }
                (Marker::Open, Some(_)) => {
                    return Err(error_at(text, comment, "expected <!-- CLOSE --> of the block before this one"));
                }
                (Marker::Original, Some(_)) => {
                    return Err(error_at(text, comment, "a second <!-- ORIGINAL --> in one block"));
                }
                (Marker::Original | Marker::Close, None) => {
                    return Err(error_at(text, comment, "expected <!-- MOD_CODE ~id~ OPEN --> before this"));
                }
            };
        }
        if let Some((_, opened, _)) = open {
            return Err(error_at(text, opened, "this block has no <!-- CLOSE -->"));
        }
        marked.add_lines(rest, None);
        Ok(marked)
    }

    fn add_lines(&mut self, text: &'a str, open: Option<&mut (Change<'a>, &'a str, bool)>) {
        let lines = text.lines().filter(|line| !line.trim().is_empty());
        match open {
            Some((change, _, false)) => change.lines.extend(lines.filter(|line| !is_deleted_line(line))),
            Some(_) | None => self.original.extend(lines),
        }
    }
}

/// `rest` before and after `comment`, which is a part of it.
fn split_around<'a>(rest: &'a str, comment: &str) -> (&'a str, &'a str) {
    let start = comment.as_ptr().addr().saturating_sub(rest.as_ptr().addr());
    let (before, after) = rest.split_at_checked(start).unwrap_or((rest, ""));
    (before, after.get(comment.len()..).unwrap_or_default())
}

/// `//* delete this line *//` stands where a line of the template has no new one, so that both sides of
/// a block have as many lines. How many lines go is known from the template's.
fn is_deleted_line(line: &str) -> bool {
    let inner = line.trim().strip_prefix("//*").and_then(|rest| rest.strip_suffix("*//"));
    inner.is_some_and(|inner| {
        let words = inner.chars().filter(|c| !c.is_whitespace());
        words.map(|c| c.to_ascii_lowercase()).eq("deletethisline".chars())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_replaces_adds_or_removes() {
        let patch = "\
a
<!-- MOD_CODE ~m~ OPEN -->
B
//* delete this line *//
<!-- ORIGINAL -->
b1

b2
<!-- CLOSE -->
c
<!-- mod_code ~m~ open -->
new
<!-- close -->
<!-- MOD_CODE ~m~ OPEN --><!-- ORIGINAL -->
d
<!-- CLOSE -->
<!-- MOD_CODE ~m~ OPEN -->
<!-- CLOSE -->
<!-- a comment -->
";
        let marked = Marked::parse(patch).unwrap();
        assert_eq!(marked.original, ["a", "b1", "b2", "c", "d", "<!-- a comment -->"]);
        let change = |range, lines: &[&'static str]| Change { range, lines: lines.to_vec() };
        assert_eq!(marked.changes, [change(1..3, &["B"]), change(4..4, &["new"]), change(4..5, &[])]);
    }

    #[test]
    fn a_marker_may_share_its_line() {
        let marked = Marked::parse("<!-- MOD_CODE ~m~ OPEN -->x<!-- ORIGINAL -->y<!-- CLOSE -->\r\nz").unwrap();
        assert_eq!(marked.original, ["y", "z"]);
        assert_eq!(marked.changes, [Change { range: 0..1, lines: vec!["x"] }]);
    }

    #[test]
    fn a_wrong_marker_is_shown() {
        let line_of = |patch: &str| Marked::parse(patch).unwrap_err().line_column().0;
        assert_eq!(line_of("a\n<!-- MOD_CODE ~m~ OPEN -->\nb"), 1);
        assert_eq!(line_of("<!-- MOD_CODE ~m~ OPEN -->\nb\n<!-- MOD_CODE ~n~ OPEN -->\n<!-- CLOSE -->"), 2);
        assert_eq!(line_of("a\n\n<!-- CLOSE -->"), 2);
        assert_eq!(line_of("a\n<!-- CONDITION START ^o^ -->\nb\n<!-- CONDITION END -->"), 1);
    }

    #[test]
    fn a_whole_entry_has_no_changes() {
        assert!(!has_changes("Idle\n348\n<!-- x -->"));
        assert!(has_changes("Idle\n<!-- CONDITION START ^o^ -->"), "so that its error is shown");
        assert!(has_changes("Idle\n<!-- MOD_CODE ~m~ OPEN -->\n<!-- CLOSE -->"));
    }
}
