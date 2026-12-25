//! The lines of a list, and the words of a line.
//!
//! As in FNIS, a line ends at a comment (`'`), and has its words between spaces and tabs.
//!
//! ```text
//! ' My mod                                     no line: only a comment
//! b -a MyEvent my.hkx   ' waves                4 words: `b`, `-a`, `MyEvent`, `my.hkx`
//! ```
//!
//! All words are parts of the list itself. So an error knows its place by the word alone.
use core::str::FromStr;

use crate::error::{Problem, Wrong};

const BLANKS: [char; 3] = [' ', '\t', '\r'];

/// The lines that have words.
#[derive(Debug)]
pub(crate) struct Lines<'a> {
    /// Read ahead, as each kind of line is told by its first word.
    next: Option<Words<'a>>,
    /// The list after `next`
    rest: &'a str,
}

impl<'a> Lines<'a> {
    pub(crate) fn new(list: &'a str) -> Self {
        let mut lines = Self { next: None, rest: list };
        lines.next = lines.read_line();
        lines
    }

    fn read_line(&mut self) -> Option<Words<'a>> {
        while !self.rest.is_empty() {
            let (line, rest) = self.rest.split_once('\n').unwrap_or((self.rest, ""));
            self.rest = rest;

            let words = Words { rest: line.split_once('\'').map_or(line, |(line, _comment)| line) };
            if !words.is_at_end() {
                return Some(words);
            }
        }
        None
    }

    pub(crate) fn next_line(&mut self) -> Option<Words<'a>> {
        let after = self.read_line();
        core::mem::replace(&mut self.next, after)
    }

    /// The next line, if its first word is one that `is_wanted`.
    pub(crate) fn next_line_if(&mut self, is_wanted: impl FnOnce(&str) -> bool) -> Option<Words<'a>> {
        if self.first_word().is_some_and(is_wanted) { self.next_line() } else { None }
    }

    /// The first word of the next line, which stays.
    pub(crate) fn first_word(&self) -> Option<&'a str> {
        self.next.as_ref()?.first()
    }
}

/// The words of one line.
#[derive(Debug, Clone)]
pub(crate) struct Words<'a> {
    rest: &'a str,
}

impl<'a> Words<'a> {
    /// The words of a part of a line. e.g. `0 0 0 1`
    pub(crate) const fn new(line: &'a str) -> Self {
        Self { rest: line }
    }

    /// What is left of the line.
    pub(crate) fn rest(&self) -> &'a str {
        self.rest.trim_matches(BLANKS)
    }

    pub(crate) fn is_at_end(&self) -> bool {
        self.rest().is_empty()
    }

    /// The next word, which stays.
    pub(crate) fn first(&self) -> Option<&'a str> {
        self.clone().next_word()
    }

    pub(crate) fn next_word(&mut self) -> Option<&'a str> {
        let start = self.rest.trim_start_matches(BLANKS);
        let (word, rest) = start.split_at(start.find(BLANKS).unwrap_or(start.len()));
        self.rest = rest;
        (!word.is_empty()).then_some(word)
    }

    /// The next word. If there is none, `problem` is at the end of the line.
    pub(crate) fn expect(&mut self, problem: Problem) -> Result<&'a str, Wrong<'a>> {
        self.next_word().ok_or_else(|| problem.at(self.rest))
    }

    /// The next word, as a value that `is_right`. e.g. `42`
    pub(crate) fn expect_value<T: FromStr>(
        &mut self,
        problem: Problem,
        is_right: impl FnOnce(&T) -> bool,
    ) -> Result<T, Wrong<'a>> {
        let word = self.expect(problem)?;
        word.parse().ok().filter(is_right).ok_or_else(|| problem.at(word))
    }

    /// The next word, as a number. e.g. `1.5`
    pub(crate) fn expect_number(&mut self, problem: Problem) -> Result<f32, Wrong<'a>> {
        self.expect_value(problem, |number: &f32| number.is_finite())
    }

    /// The line must end here.
    pub(crate) fn expect_end(&mut self, problem: Problem) -> Result<(), Wrong<'a>> {
        self.next_word().map_or(Ok(()), |word| Err(problem.at(word)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_and_blank_lines_are_no_lines() {
        let mut lines = Lines::new("' My mod\r\n\r\n  b\tMyEvent my.hkx' waves\r\n\t\n+ 'x");
        let mut words = lines.next_line().unwrap();
        assert_eq!(core::array::from_fn(|_| words.next_word()), [Some("b"), Some("MyEvent"), Some("my.hkx"), None]);
        assert_eq!(lines.first_word(), Some("+"));
        assert!(lines.next_line_if(|word| word == "b").is_none());
        assert!(lines.next_line_if(|word| word == "+").is_some());
        assert!(lines.next_line().is_none());
    }

    #[test]
    fn a_number_is_finite() {
        assert_eq!(Words::new("1.5").expect_number(Problem::Motion), Ok(1.5));
        for text in ["inf", "NaN", "1,5", "x"] {
            assert_eq!(Words::new(text).expect_number(Problem::Motion), Err(Problem::Motion.at(text)));
        }
    }
}
