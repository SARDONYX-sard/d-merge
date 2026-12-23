//! Reading line by line, and writing.

use std::{fmt::Display, str::FromStr};

use crate::{Error, Result};

/// What the number before a list is worth, e.g. the `2` of `2`, `clipStart:0`, `clipEnd:1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counts {
    /// The list must have so many entries.
    Exact,
    /// The list ends where its entries do. Many mods do not keep the number up to date.
    Ignored,
}

/// The lines of `text`, all of them or some. All must be slices of `text`: that is how an error finds
/// its place.
#[derive(Debug, Clone)]
pub(crate) struct Lines<'l, 'a> {
    text: &'a str,
    lines: &'l [&'a str],
    at: usize,
}

impl<'l, 'a> Lines<'l, 'a> {
    pub(crate) const fn new(text: &'a str, lines: &'l [&'a str]) -> Self {
        Self { text, lines, at: 0 }
    }

    /// How many lines were read, which is the index of the next one.
    pub(crate) const fn position(&self) -> usize {
        self.at
    }

    pub(crate) fn rest(&self) -> &'l [&'a str] {
        self.lines.get(self.at..).unwrap_or_default()
    }

    pub(crate) fn peek(&self) -> Option<&'a str> {
        self.lines.get(self.at).copied()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rest().is_empty()
    }

    pub(crate) const fn skip(&mut self, count: usize) {
        self.at = self.at.saturating_add(count);
    }

    /// The next line. `what`: what it is to be, e.g. `name: str`.
    pub(crate) fn next(&mut self, what: impl Display) -> Result<&'a str> {
        let Some(line) = self.peek() else {
            return Err(self.error(format_args!("expected {what}, but there are no more lines")));
        };
        self.skip(1);
        Ok(line)
    }

    /// The next line, if `is_right`.
    pub(crate) fn next_if(&mut self, what: impl Display, is_right: impl FnOnce(&str) -> bool) -> Result<&'a str> {
        match self.peek() {
            Some(line) if !is_right(line) => Err(self.error(format_args!("expected {what}"))),
            _ => self.next(what),
        }
    }

    pub(crate) fn number<T: FromStr>(&mut self, what: impl Display) -> Result<T> {
        match self.peek().map(|line| line.trim().parse()) {
            Some(Ok(number)) => {
                self.skip(1);
                Ok(number)
            }
            Some(Err(_)) => Err(self.error(format_args!("expected {what}"))),
            None => Err(self.error(format_args!("expected {what}, but there are no more lines"))),
        }
    }

    /// A number that stays as it is written: `0.5000` must not become `0.5`.
    pub(crate) fn f32_text(&mut self, what: impl Display) -> Result<&'a str> {
        self.next_if(what, |line| line.trim().parse::<f32>().is_ok()).map(str::trim)
    }

    /// `0` or `1`
    pub(crate) fn flag(&mut self, what: impl Display) -> Result<bool> {
        self.next_if(what, is_flag).map(|line| line.trim() == "1")
    }

    /// Only blank lines may be left.
    pub(crate) fn finish(&mut self, message: impl Display) -> Result<()> {
        while self.peek().is_some_and(|line| line.trim().is_empty()) {
            self.skip(1);
        }
        if self.is_empty() { Ok(()) } else { Err(self.error(message)) }
    }

    /// An error at the next line, or after the last one.
    #[cold]
    pub(crate) fn error(&self, message: impl Display) -> Error {
        let place = match (self.peek(), self.lines.last()) {
            (Some(line), _) => offset_of(self.text, line),
            (None, Some(last)) => offset_of(self.text, last).saturating_add(last.len()),
            (None, None) => self.text.len(),
        };
        Error::from_display(message, self.text, place)
    }
}

/// An error at `line`, a slice of `text`.
#[cold]
pub(crate) fn error_at(text: &str, line: &str, message: impl Display) -> Error {
    Error::from_display(message, text, offset_of(text, line))
}

fn offset_of(text: &str, line: &str) -> usize {
    line.as_ptr().addr().saturating_sub(text.as_ptr().addr()).min(text.len())
}

/// Is this line the number before a list?
pub(crate) fn is_count(line: &str) -> bool {
    line.trim().parse::<usize>().is_ok()
}

pub(crate) fn is_flag(line: &str) -> bool {
    matches!(line.trim(), "0" | "1")
}

/// Appends lines as the game writes them, with `\r\n`.
pub(crate) trait WriteLine {
    fn line(&mut self, line: impl Display);
}

impl WriteLine for String {
    fn line(&mut self, line: impl Display) {
        use std::fmt::Write as _;
        // Writing to a `String` does not fail.
        let _ = write!(self, "{line}\r\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_is_at_its_line() {
        let text = "a\nb\nc";
        let all: Vec<&str> = text.lines().collect();
        let mut lines = Lines::new(text, &all);
        lines.next("x").unwrap();
        let error = lines.number::<usize>("len: usize").unwrap_err();
        assert_eq!((error.line_column(), error.message()), ((1, 0), "expected len: usize"));

        lines.skip(2);
        let error = lines.next("name: str").unwrap_err();
        assert_eq!((error.line_column(), error.message()), ((2, 1), "expected name: str, but there are no more lines"));
    }

    #[test]
    fn a_number_keeps_its_text() {
        let mut lines = Lines::new("0.5000 ", &["0.5000 "]);
        assert_eq!(lines.f32_text("x").unwrap(), "0.5000");
        assert!(is_count(" 12"));
        assert!(!is_count("1.0") && !is_count("-1") && !is_count("a"));
    }
}
