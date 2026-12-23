//! Taking the changes of a patch apart along the sequence of the file. See the docs of [`super`].

use std::ops::Range;

use array_patch::Ranked;

use super::{Entry, FieldEdit, ListPatch, marked::Marked, push_edits};
use crate::{Counts, Result, lines::Lines};

/// The lines of the template's file that a list has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct List {
    /// The line with the number of entries.
    number: Option<usize>,
    /// The first line of each entry, and the line after the last one.
    starts: Vec<usize>,
}

impl List {
    /// Every line of the range is an entry.
    pub(crate) fn of_lines(range: Range<usize>, has_number: bool) -> Self {
        let number = if has_number { range.start.checked_sub(1) } else { None };
        Self { number, starts: (range.start..=range.end.max(range.start)).collect() }
    }

    const fn len(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    fn bounds(&self) -> (usize, usize) {
        (self.starts.first().copied().unwrap_or_default(), self.starts.last().copied().unwrap_or_default())
    }

    /// The lines of some entries.
    pub(crate) fn lines_of(&self, entries: Range<usize>) -> Range<usize> {
        let start_of = |entry: usize| self.starts.get(entry).copied().unwrap_or_else(|| self.bounds().1);
        start_of(entries.start)..start_of(entries.end)
    }

    /// The entries that a change of `from..to` is in. None: it is between two, before the one at the start.
    pub(crate) fn entries_at(&self, from: usize, to: usize) -> Range<usize> {
        let first = self.starts.partition_point(|start| *start <= from).saturating_sub(1);
        let is_between = from == to && self.starts.get(first) == Some(&from);
        let end = if is_between {
            first
        } else {
            self.starts.partition_point(|start| *start < to.max(from.saturating_add(1)))
        };
        first..end.max(first).min(self.len())
    }

    /// The entry that a change is a part of, if it is in one and not all of it.
    pub(crate) fn entry_with_part(&self, range: &Range<usize>) -> Option<usize> {
        let entries = self.entries_at(range.start, range.end);
        let lines = self.lines_of(entries.clone());
        let is_part = lines.start <= range.start && range.end <= lines.end && lines != *range;
        (entries.len() == 1 && is_part && !range.is_empty()).then_some(entries.start)
    }

    /// The entry with the line before the change, if a new line there can be of that entry: nothing goes,
    /// or what goes starts after the entry.
    pub(crate) fn entry_before(&self, range: &Range<usize>) -> Option<usize> {
        let (start, end) = self.bounds();
        let is_after = range.start > start && range.start <= end;
        let is_free = range.is_empty() || self.starts.contains(&range.start);
        (is_after && is_free).then(|| self.entries_at(range.start.saturating_sub(1), range.start).start)
    }
}

/// Reads the template's lines, to know which is which.
pub(crate) struct Section<'m, 'a> {
    lines: Lines<'m, 'a>,
}

impl<'m, 'a> Section<'m, 'a> {
    /// Checks the next line, and tells its index.
    pub(crate) fn line<T>(&mut self, read: impl FnOnce(&mut Lines<'m, 'a>) -> Result<T>) -> Result<usize> {
        let at = self.lines.position();
        read(&mut self.lines).map(|_| at)
    }

    pub(crate) fn list<T: Entry<'a>>(&mut self, name: &'static str) -> Result<List> {
        self.list_with(name, |lines| T::read(lines, Counts::Exact).map(|_| ()))
    }

    /// `read`: passes an entry.
    pub(crate) fn list_with(
        &mut self,
        name: &'static str,
        mut read: impl FnMut(&mut Lines<'m, 'a>) -> Result<()>,
    ) -> Result<List> {
        let number = self.lines.position();
        let count: usize = self.lines.number(format_args!("{name}_len: usize"))?;
        let mut starts = Vec::new();
        for found in 0..count {
            if self.lines.is_empty() {
                let message = format_args!("expected {count} {name} of the template, but there are only {found}");
                return Err(self.lines.error(message));
            }
            starts.push(self.lines.position());
            read(&mut self.lines)?;
        }
        starts.push(self.lines.position());
        Ok(List { number: Some(number), starts })
    }

    pub(crate) fn finish(mut self) -> Result<()> {
        self.lines.finish("this line is not a part of the file")
    }
}

/// A patch whose changes are to be taken apart.
pub(crate) struct MarkedFile<'a> {
    marked: Marked<'a>,
    priority: usize,
}

impl<'a> MarkedFile<'a> {
    pub(crate) fn parse(patch: &'a str, priority: usize) -> Result<Self> {
        Ok(Self { marked: Marked::parse(patch)?, priority })
    }

    pub(crate) fn sections(&self) -> Section<'_, 'a> {
        Section { lines: Lines::new(self.marked.text, &self.marked.original) }
    }

    pub(crate) const fn original_len(&self) -> usize {
        self.marked.original.len()
    }

    pub(crate) fn first_line(&self) -> Option<&'a str> {
        self.marked.original.first().copied()
    }

    /// `take_apart`: gives the change to each line and list of the file, in their order.
    pub(crate) fn for_each_change(
        &self,
        mut take_apart: impl FnMut(&mut ChangeReader<'_, 'a>) -> Result<()>,
    ) -> Result<()> {
        for change in &self.marked.changes {
            let mut reader = ChangeReader::new(&self.marked, change.range.clone(), &change.lines, self.priority);
            take_apart(&mut reader)?;
            reader.finish()?;
        }
        Ok(())
    }
}

/// One change. Each line and list of the file takes its part of the new lines.
pub(crate) struct ChangeReader<'m, 'a> {
    marked: &'m Marked<'a>,
    /// The lines that go.
    range: Range<usize>,
    new: Lines<'m, 'a>,
    priority: usize,
}

impl<'m, 'a> ChangeReader<'m, 'a> {
    const fn new(marked: &'m Marked<'a>, range: Range<usize>, lines: &'m [&'a str], priority: usize) -> Self {
        Self { marked, range, new: Lines::new(marked.text, lines), priority }
    }

    pub(crate) const fn range(&self) -> &Range<usize> {
        &self.range
    }

    /// The new lines that are not taken yet.
    pub(crate) fn new_lines(&self) -> &'m [&'a str] {
        self.new.rest()
    }

    /// The next `count` new lines as a change that only adds them.
    pub(crate) fn split_off(&mut self, count: usize) -> Self {
        let taken = self.new.rest().get(..count).unwrap_or_default();
        self.new.skip(taken.len());
        Self::new(self.marked, self.range.start..self.range.start, taken, self.priority)
    }

    /// The new line at `at`, if the change has that.
    pub(crate) fn line<T>(
        &mut self,
        at: usize,
        read: impl FnOnce(&mut Lines<'m, 'a>) -> Result<T>,
    ) -> Result<Option<Ranked<T>>> {
        if !self.range.contains(&at) {
            return Ok(None);
        }
        read(&mut self.new).map(|value| Some(Ranked::new(value, self.priority)))
    }

    /// What changes of `list`.
    pub(crate) fn list<T: Entry<'a>>(&mut self, list: &List, patch: &mut ListPatch<T>) -> Result<()> {
        if list.number.is_some_and(|number| self.range.contains(&number)) {
            // How many there are is known from the entries.
            self.new.number::<usize>("the number of entries: usize")?;
        }

        let (start, end) = list.bounds();
        let is_near = self.range.start <= end && self.range.end >= start;
        let goes = self.range.start < end && self.range.end > start;
        if !(goes || is_near && !self.new.is_empty()) {
            return Ok(());
        }

        let (from, to) = (self.range.start.clamp(start, end), self.range.end.clamp(start, end));
        let entries = list.entries_at(from, to);
        let touched = list.lines_of(entries.clone());
        let original = |range: Range<usize>| self.marked.original.get(range).unwrap_or_default();
        let (head, tail) = (original(touched.start..from), original(to..touched.end));

        // The entries as they are with the change in them. If the change goes on after the list, so do
        // the new lines.
        let is_last = self.range.end <= end;
        let lines = [head, self.new.rest(), if is_last { tail } else { &[] }].concat();
        let mut lines = Lines::new(self.marked.text, &lines);
        let mut values = Vec::new();
        while if is_last { !lines.is_empty() } else { lines.peek().is_some_and(T::starts_with) } {
            values.push(T::read(&mut lines, Counts::Ignored)?);
        }
        let new_len = self.new.rest().len();
        let taken = if is_last { new_len } else { lines.position().saturating_sub(head.len()) };
        self.new.skip(taken);

        // Some lines of one entry, as many as before, which all have a name.
        let is_part = !(head.is_empty() && tail.is_empty());
        let fields = from.saturating_sub(touched.start)..to.saturating_sub(touched.start);
        let has_same_lines = entries.len() == 1 && taken == fields.len() && fields.end <= T::FIELDS.len();
        if let ([value], true) = (values.as_slice(), is_part && has_same_lines) {
            for field in fields {
                let edit = FieldEdit { entry: entries.start, field, from: value.clone() };
                patch.fields.push(Ranked::new(edit, self.priority));
            }
            return Ok(());
        }

        let (range, values) =
            if is_part { self.without_unchanged(entries, touched, values)? } else { (entries, values) };
        push_edits(&mut patch.entries, range, values, list.len(), self.priority);
        Ok(())
    }

    /// Without the entries at both ends that are as they were: they only share lines with the change.
    fn without_unchanged<T: Entry<'a>>(
        &self,
        mut entries: Range<usize>,
        lines: Range<usize>,
        mut values: Vec<T>,
    ) -> Result<(Range<usize>, Vec<T>)> {
        let mut lines = Lines::new(self.marked.text, self.marked.original.get(lines).unwrap_or_default());
        let mut old = Vec::new();
        while !lines.is_empty() {
            old.push(T::read(&mut lines, Counts::Ignored)?);
        }
        while !old.is_empty() && old.last() == values.last() {
            old.pop();
            values.pop();
            entries.end = entries.end.saturating_sub(1);
        }
        let same = old.iter().zip(&values).take_while(|(old, new)| old == new).count();
        entries.start = entries.start.saturating_add(same).min(entries.end);
        Ok((entries, values.split_off(same)))
    }

    /// All new lines must be taken.
    pub(crate) fn finish(&mut self) -> Result<()> {
        self.new.finish("this line cannot be here: it does not fit to the lines of the template around it")
    }
}
