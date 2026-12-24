//! Changing a text only where it has to change. Most texts here are already as they should be, and stay borrowed.

use std::{borrow::Cow, ops::Range};

/// `text` with ranges of it replaced, from the start to the end.
///
/// ```text
/// text      <a>1</a>\r\n<b>2</b>\n
/// replace           └─┘ "\n"
/// finish    <a>1</a>\n<b>2</b>\n       Without a `replace`: `text` itself, borrowed.
/// ```
pub(crate) struct Rewrite<'a> {
    text: &'a str,
    /// The new text up to `copied`. Empty: nothing was written yet.
    out: String,
    /// `text` is taken care of up to here.
    copied: usize,
}

impl<'a> Rewrite<'a> {
    pub(crate) const fn new(text: &'a str) -> Self {
        Self { text, out: String::new(), copied: 0 }
    }

    /// `range`: after the ones before it.
    pub(crate) fn replace(&mut self, range: Range<usize>, with: &str) {
        let before = &self.text[self.copied..range.start];
        self.copied = range.end;
        if before.is_empty() && with.is_empty() {
            return;
        }
        if self.out.is_empty() {
            self.out.reserve(self.text.len().saturating_add(with.len()));
        }
        self.out.push_str(before);
        self.out.push_str(with);
    }

    #[inline]
    pub(crate) fn remove(&mut self, range: Range<usize>) {
        self.replace(range, "");
    }

    #[inline]
    pub(crate) fn insert(&mut self, at: usize, new: &str) {
        self.replace(at..at, new);
    }

    pub(crate) fn finish(mut self) -> Cow<'a, str> {
        let rest = &self.text[self.copied..];
        if self.out.is_empty() {
            return Cow::Borrowed(rest);
        }
        self.out.push_str(rest);
        Cow::Owned(self.out)
    }
}

/// The lines of `text` with their `\n`, and the byte each starts at.
///
/// e.g. `a\nbc` -> `(0, "a\n")`, `(2, "bc")`
pub(crate) fn lines_at(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split_inclusive('\n').scan(0_usize, |next, line| {
        let start = *next;
        *next = next.saturating_add(line.len());
        Some((start, line))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_changed_text_is_copied() {
        let text = "ab\ncd\n";
        assert!(matches!(Rewrite::new(text).finish(), Cow::Borrowed("ab\ncd\n")));

        let mut first_line_gone = Rewrite::new(text);
        first_line_gone.remove(0..3);
        assert!(matches!(first_line_gone.finish(), Cow::Borrowed("cd\n")), "the rest is still a part of it");

        let mut changed = Rewrite::new(text);
        changed.replace(1..2, "X");
        changed.insert(3, "new\n");
        changed.remove(4..5);
        assert_eq!(changed.finish(), "aX\nnew\nc\n");
    }

    #[test]
    fn lines_know_where_they_start() {
        assert!(lines_at("a\nbc").eq([(0, "a\n"), (2, "bc")]));
        assert_eq!(lines_at("").count(), 0);
    }
}
