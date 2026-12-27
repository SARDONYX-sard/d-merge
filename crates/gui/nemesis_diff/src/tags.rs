//! The tags of an object's text, wherever they are written.
//!
//! What reads an object here goes line by line, as the templates have one tag on a line. A text being
//! edited may not: XML does not mind where its lines break. [`Split`] puts such a text into the lines of the
//! templates, and knows where each of them came from.
//!
//! ```text
//! typed                                              split
//! <hkobject> <hkparam name="flags">0</hkparam>       <hkobject>
//! </hkobject> <hkobject>                                 <hkparam name="flags">0</hkparam>
//!                                                    </hkobject>
//!                                                    <hkobject>
//! ```

use std::{borrow::Cow, ops::Range};

use crate::{
    NUMELEMENTS, offset_in,
    rewrite::{Rewrite, lines_at},
};

/// A tag, and what of it matters for the lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// `<hkobject ...>`
    OpenObject,
    /// `<hkparam ...>`
    OpenField,
    /// `<hkobject .../>`, `<hkparam .../>`
    Empty,
    CloseObject,
    CloseField,
    /// `<hkcstring>a</hkcstring>`, with what is in it.
    String,
    /// `<!-- a -->`, or a tag being typed.
    Other,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Tag<'a> {
    pub(crate) kind: Kind,
    /// The byte it starts at.
    pub(crate) at: usize,
    /// e.g. `<hkparam name="flags">`
    pub(crate) text: &'a str,
}

impl Tag<'_> {
    pub(crate) const fn end(&self) -> usize {
        self.at.saturating_add(self.text.len())
    }
}

/// The tags of `text`, in order.
pub(crate) fn tags(text: &str) -> impl Iterator<Item = Tag<'_>> {
    let mut from = 0_usize;
    std::iter::from_fn(move || {
        let at = from.saturating_add(text[from..].find('<')?);
        let (kind, len) = read_tag(&text[at..]);
        from = at.saturating_add(len);
        Some(Tag { kind, at, text: &text[at..from] })
    })
}

/// The kind and the length of the tag `rest` starts with.
fn read_tag(rest: &str) -> (Kind, usize) {
    const STRING_CLOSE: &str = "</hkcstring>";

    if rest.starts_with("<!--") {
        // Not closed: it is being typed, and what follows its line is not a part of it.
        let end = rest.find("-->").map(|at| at.saturating_add(3)).or_else(|| rest.find('\n'));
        return (Kind::Other, end.unwrap_or(rest.len()));
    }

    let next = rest[1..].find(['<', '>']).map_or(rest.len(), |at| at.saturating_add(1));
    if !rest[next..].starts_with('>') {
        return (Kind::Other, rest[..next].trim_end().len());
    }
    let len = next.saturating_add(1);
    let tag = &rest[..len];
    let name = tag[1..next].split(|c: char| c.is_whitespace()).next().unwrap_or_default();
    let kind = match name.trim_end_matches('/') {
        "hkobject" | "hkparam" if tag.ends_with("/>") => Kind::Empty,
        "hkobject" => Kind::OpenObject,
        "hkparam" => Kind::OpenField,
        _ => match name {
            "/hkobject" => Kind::CloseObject,
            "/hkparam" => Kind::CloseField,
            "hkcstring" => Kind::String,
            _ => Kind::Other,
        },
    };
    if kind == Kind::String
        && let Some(close) = rest[len..].find('<').map(|at| len.saturating_add(at))
        && rest[close..].starts_with(STRING_CLOSE)
    {
        return (kind, close.saturating_add(STRING_CLOSE.len()));
    }
    (kind, len)
}

/// White space of a text that has to be another for one tag on a line.
struct Edit<'a> {
    range: Range<usize>,
    with: With<'a>,
}

enum With<'a> {
    /// A new line, `depth` deeper than the line it was on, whose indent is `indent`.
    Line {
        indent: &'a str,
        depth: isize,
    },
    Space,
    Nothing,
}

impl With<'_> {
    fn text(&self) -> Cow<'static, str> {
        match self {
            Self::Line { indent, depth } => {
                let kept = indent.len().saturating_sub(depth.min(&0).unsigned_abs());
                let more = depth.max(&0).unsigned_abs();
                // Not on a char boundary: an indent of other white space, which has no depth.
                let kept = indent.get(..kept).unwrap_or(indent);
                Cow::Owned(["\n", kept, &"\t".repeat(more)].concat())
            }
            Self::Space => Cow::Borrowed(" "),
            Self::Nothing => Cow::Borrowed(""),
        }
    }
}

/// `text` with one tag on a line, and a value on the line of its field. Most texts already are so, and
/// stay borrowed.
#[inline]
pub(crate) fn one_tag_per_line(text: &str) -> Cow<'_, str> {
    let mut out = Rewrite::new(text);
    for edit in edits(text) {
        out.replace(edit.range, &edit.with.text());
    }
    out.finish()
}

/// What has to change for one tag on a line, from the start to the end.
fn edits(text: &str) -> Vec<Edit<'_>> {
    let mut found = Vec::new();
    // Of the line of the text the tag is on: its indent, and how many tags are open since.
    let (mut indent, mut depth) = ("", 0_isize);
    let mut above: Option<Tag<'_>> = None;

    // A comment is a part of what is around it: `FLAG_A|<!-- UNKNOWN BITS -->0x1680` is one value.
    for tag in tags(text).filter(|tag| !tag.text.starts_with("<!--")) {
        let gap_start = above.map_or(0, |tag| tag.end());
        let gap = &text[gap_start..tag.at];
        let line = gap.rfind('\n').map(|at| at.saturating_add(1)).or_else(|| above.is_none().then_some(0));
        if let Some(line) = line {
            let line = &gap[line..];
            (indent, depth) = (&line[..line.len().saturating_sub(line.trim_start().len())], 0);
        }
        let is_first = line.is_some_and(|line| gap[line..].trim().is_empty());

        // An own line starts before the tag: where the closing one belongs to is a level up.
        if matches!(tag.kind, Kind::CloseObject | Kind::CloseField) && !is_first {
            depth = depth.saturating_sub(1);
        }
        let field = above.filter(|above| above.kind == Kind::OpenField && tag.kind == Kind::CloseField);
        if let Some(field) = field {
            value_edits(&mut found, &field, gap, is_first, (indent, depth));
        } else if tag.kind != Kind::Other && !is_first {
            let start = gap_start.saturating_add(gap.trim_end().len());
            found.push(Edit { range: start..tag.at, with: With::Line { indent, depth } });
        }
        if matches!(tag.kind, Kind::OpenObject | Kind::OpenField) {
            depth = depth.saturating_add(1);
        }
        if tag.kind != Kind::Other {
            tag_edits(&mut found, &tag);
        }
        above = Some(tag);
    }
    found
}

/// The white space around the value `gap` of `field`, which its closing tag follows. The tag is the first
/// of its line, or not; `line`: the indent and the depth it closes at.
///
/// - an array, or a value of several lines (`axisOfRotation`: one number on each): on lines of their own
/// - another value: on the line of its field. Only new lines around it go: spaces may be of a string.
fn value_edits<'a>(
    found: &mut Vec<Edit<'a>>,
    field: &Tag<'a>,
    gap: &'a str,
    is_close_first: bool,
    (indent, depth): (&'a str, isize),
) {
    let value = gap.trim();
    if value.is_empty() {
        return;
    }
    let value_start = field.end().saturating_add(offset_in(gap, value));
    let value_end = value_start.saturating_add(value.len());
    let before = field.end()..value_start;
    let after = value_end..field.end().saturating_add(gap.len());
    let has_line = |range: &Range<usize>| {
        gap[range.start.saturating_sub(field.end())..range.end.saturating_sub(field.end())].contains('\n')
    };

    if field.text.contains(NUMELEMENTS) || value.contains('\n') {
        if !has_line(&before) {
            found.push(Edit { range: before, with: With::Line { indent, depth: depth.saturating_add(1) } });
        }
        if !is_close_first {
            found.push(Edit { range: after, with: With::Line { indent, depth } });
        }
    } else {
        found.extend([before, after].into_iter().filter(has_line).map(|range| Edit { range, with: With::Nothing }));
    }
}

/// The new lines inside of a tag. e.g. `<hkparam\n name="a">` -> `<hkparam name="a">`
fn tag_edits<'a>(found: &mut Vec<Edit<'a>>, tag: &Tag<'a>) {
    let inside = if tag.kind == Kind::String { "" } else { tag.text };
    let mut from = 0_usize;
    while let Some(line) = inside[from..].find('\n').map(|at| from.saturating_add(at)) {
        let start = inside[..line].trim_end().len();
        let end = inside.len().saturating_sub(inside[line..].trim_start().len());
        found.push(Edit { range: tag.at.saturating_add(start)..tag.at.saturating_add(end), with: With::Space });
        from = end;
    }
}

/// A text with one tag on a line, and where its places are in the text as it was written.
///
/// Lines are 0-based, and columns are chars.
#[derive(Debug)]
pub struct Split<'a> {
    source: &'a str,
    text: Cow<'a, str>,
    /// `None`: `text` is `source`.
    places: Option<Places>,
}

#[derive(Debug)]
struct Places {
    /// The byte after each edit, in the text and in the source.
    marks: Vec<(usize, usize)>,
    /// The byte each line of the text starts at.
    lines: Vec<usize>,
    /// The byte each line of the source starts at.
    source_lines: Vec<usize>,
}

impl<'a> Split<'a> {
    /// `source`: the text as it was written.
    pub fn new(source: &'a str) -> Self {
        let edits = edits(source);
        if edits.is_empty() {
            return Self { source, text: Cow::Borrowed(source), places: None };
        }

        let (mut text, mut copied) = (String::with_capacity(source.len().saturating_mul(2)), 0);
        let mut marks = vec![(0, 0)];
        for Edit { range, with } in edits {
            text.push_str(&source[copied..range.start]);
            text.push_str(&with.text());
            copied = range.end;
            marks.push((text.len(), copied));
        }
        text.push_str(&source[copied..]);

        let starts = |text: &str| lines_at(text).map(|(start, _)| start).collect();
        let places = Places { marks, lines: starts(&text), source_lines: starts(source) };
        Self { source, text: Cow::Owned(text), places: Some(places) }
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// Its lines, and the line of the source each is on.
    ///
    /// e.g. `<hkobject> <hkparam name="a">1</hkparam>` -> `(0, <hkobject>)`, `(0, \t<hkparam name="a">1</hkparam>)`
    pub fn lines(&self) -> impl Iterator<Item = (usize, &str)> {
        self.text.lines().enumerate().map(|(line, text)| (self.source_line(line), text))
    }

    /// The part of the source that `part`, a slice of [`Self::text`] inside of a line, is.
    pub(crate) fn source_of(&self, part: &str) -> &'a str {
        let at = offset_in(&self.text, part);
        let start = self.places.as_ref().map_or(at, |places| places.source_byte(at));
        self.source.get(start..start.saturating_add(part.len())).unwrap_or_default()
    }

    /// The line of the source that what is on `line` of the text is on.
    pub(crate) fn source_line(&self, line: usize) -> usize {
        self.places.as_ref().map_or(line, |places| {
            let start = places.lines.get(line).copied().unwrap_or(self.text.len());
            let rest = &self.text[start..];
            let indent = rest.len().saturating_sub(rest.trim_start().len());
            line_at(&places.source_lines, places.source_byte(start.saturating_add(indent)))
        })
    }

    /// The place in the source of `(line, column)` of the text.
    pub(crate) fn source_place(&self, line: usize, column: usize) -> (usize, usize) {
        let Some(places) = &self.places else { return (line, column) };
        let at = places.source_byte(byte_at(&self.text, &places.lines, line, column));
        place_at(self.source, &places.source_lines, at)
    }

    /// The place in the text of `(line, column)` of the source.
    pub(crate) fn place_of(&self, line: usize, column: usize) -> (usize, usize) {
        let Some(places) = &self.places else { return (line, column) };
        let at = places.byte_of(byte_at(self.source, &places.source_lines, line, column));
        place_at(&self.text, &places.lines, at)
    }
}

impl Places {
    fn source_byte(&self, byte: usize) -> usize {
        let after = self.marks.partition_point(|(at, _)| *at <= byte);
        let (at, source) = self.marks[after.saturating_sub(1)];
        source.saturating_add(byte.saturating_sub(at))
    }

    fn byte_of(&self, source_byte: usize) -> usize {
        let after = self.marks.partition_point(|(_, source)| *source <= source_byte);
        let (at, source) = self.marks[after.saturating_sub(1)];
        // White space that went is where the next part starts.
        let next = self.marks.get(after).map_or(usize::MAX, |(at, _)| *at);
        at.saturating_add(source_byte.saturating_sub(source)).min(next)
    }
}

/// The line `byte` is on. `starts`: the byte each line starts at.
fn line_at(starts: &[usize], byte: usize) -> usize {
    starts.partition_point(|start| *start <= byte).saturating_sub(1)
}

fn place_at(text: &str, starts: &[usize], byte: usize) -> (usize, usize) {
    let line = line_at(starts, byte);
    let start = starts.get(line).copied().unwrap_or_default();
    (line, text.get(start..byte).map_or(0, |before| before.chars().count()))
}

/// Past the end of the line: its end. Past the last line: the end of the text.
fn byte_at(text: &str, starts: &[usize], line: usize, column: usize) -> usize {
    let Some(start) = starts.get(line).copied() else { return text.len() };
    let line = text[start..].split('\n').next().unwrap_or_default();
    start.saturating_add(line.char_indices().nth(column).map_or(line.len(), |(at, _)| at))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: &str = "<hkobject name=\"#1\" class=\"a\">\n\
                         \t<hkparam name=\"a\">1</hkparam>\n\
                         \t<hkparam name=\"b\" numelements=\"2\">\n\
                         \t\t<hkobject>\n\
                         \t\t\t<hkparam name=\"c\"></hkparam>\n\
                         \t\t</hkobject>\n\
                         \t\t<hkobject>\n\
                         \t\t</hkobject>\n\
                         \t</hkparam>\n\
                         \t<hkparam name=\"d\" numelements=\"2\">\n\
                         \t\t<hkcstring>x y</hkcstring>\n\
                         \t\t<hkcstring></hkcstring>\n\
                         \t</hkparam>\n\
                         \t<hkparam name=\"e\"/>\n\
                         \t<hkparam name=\"f\" numelements=\"0\"></hkparam>\n\
                         </hkobject>\n";

    #[test]
    fn a_text_of_one_tag_per_line_is_not_copied() {
        assert!(matches!(one_tag_per_line(LINES), Cow::Borrowed(_)));
        for typing in
            ["<hkparam name=\"a\"\n<hkparam name=\"b\">1</hkparam>\n", "\t<", "<!-- a\n\t<hkobject>\n", "\t#1 #2\n"]
        {
            assert!(matches!(one_tag_per_line(typing), Cow::Borrowed(_)), "{typing}");
        }
    }

    #[test]
    fn joined_tags_get_the_lines_and_the_indents_of_the_templates() {
        let on_one_line: String = LINES.lines().map(str::trim).chain(["\n"]).collect();
        assert_eq!(one_tag_per_line(&on_one_line), LINES);

        let some = LINES.replace("<hkobject>\n\t\t\t<", "<hkobject>  <").replace("</hkobject>\n\t\t<", "</hkobject> <");
        assert_eq!(one_tag_per_line(&some), LINES);
    }

    #[test]
    fn a_value_is_on_the_line_of_its_field_and_elements_are_not() {
        let value = LINES.replace(">1<", ">\n\t\t1\n\t<");
        assert_eq!(one_tag_per_line(&value), LINES);
        assert_eq!(
            one_tag_per_line("\t<hkparam name=\"a\" numelements=\"2\">#1 #2</hkparam>\n"),
            "\t<hkparam name=\"a\" numelements=\"2\">\n\t\t#1 #2\n\t</hkparam>\n"
        );
        assert_eq!(
            one_tag_per_line("\t<hkparam name=\"a\" numelements=\"2\">#1\n\t\t#2</hkparam>\n"),
            "\t<hkparam name=\"a\" numelements=\"2\">\n\t\t#1\n\t\t#2\n\t</hkparam>\n"
        );
        // e.g. `axisOfRotation`. Its first number alone on the field's line would leave the field open.
        let numbers = "\t<hkparam name=\"a\">\n\t\t0.0\n\t\t1.0\n\t</hkparam>\n";
        assert_eq!(one_tag_per_line(numbers), numbers);
        assert_eq!(one_tag_per_line("\t<hkparam name=\"a\">0.0\n\t\t1.0</hkparam>\n"), numbers);
        let comment = "<hkparam name=\"a\">A|<!-- UNKNOWN BITS -->0x1</hkparam>\n";
        assert_eq!(one_tag_per_line(comment), comment);
        let string = "<hkparam name=\"a\"> x </hkparam>\n";
        assert_eq!(one_tag_per_line(string), string, "the spaces may be of the string");
    }

    #[test]
    fn a_tag_is_on_one_line() {
        let broken = LINES.replace("<hkparam name=\"b\" num", "<hkparam\n\t\tname=\"b\"\n\t\tnum");
        assert_eq!(one_tag_per_line(&broken), LINES);
    }

    #[test]
    fn a_split_knows_where_its_lines_are_from() {
        let source = "<hkobject> <hkparam name=\"é\">1</hkparam></hkobject>\n<hkobject>\n";
        let split = Split::new(source);
        let lines: Vec<_> = split.text().lines().map(str::trim).collect();
        assert_eq!(lines, ["<hkobject>", "<hkparam name=\"é\">1</hkparam>", "</hkobject>", "<hkobject>"]);
        assert_eq!([0, 1, 2, 3, 4].map(|line| split.source_line(line)), [0, 0, 0, 1, 1]);

        // The `1`: behind a tab in the text, and behind `<hkobject> ` in the source.
        assert_eq!(split.source_place(1, 19), (0, 29));
        assert_eq!(split.place_of(0, 29), (1, 19));
        assert_eq!(split.place_of(1, 0), (3, 0));

        let name = &split.text()[split.text().find('é').unwrap()..][..2];
        assert_eq!(split.source_of(name).as_ptr(), source[source.find('é').unwrap()..].as_ptr());
    }
}
