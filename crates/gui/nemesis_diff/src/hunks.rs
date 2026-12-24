//! What differs between two objects: blocks of whole fields, elements or values.
//!
//! A diff of lines does not know the tags. In the many alike lines of an array, it takes blocks that
//! start in one element and end in another, which nothing can read as a change of that array:
//!
//! ```text
//!   <hkobject>
//! -   <hkparam name="flags">1</hkparam>
//! +   <hkparam name="flags">0</hkparam>
//! + </hkobject>
//! + <hkobject>
//! +   <hkparam name="flags">1</hkparam>
//!   </hkobject>
//! ```
//!
//! So this compares elements with elements, and goes into the pairs that are alike: above, `flags` of
//! the first is changed, and the second is new.

use std::ops::Range;

use imara_diff::{Algorithm, Diff, InternedInput};

use crate::rewrite::lines_at;

/// One changed block: lines of the template (`old`) replaced by lines of the edit (`new`).
/// Line indices are of the [`crate::normalize`]d texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// The lines of the two [`crate::normalize`]d sides of a patch.
pub(crate) struct Lines<'a> {
    pub before: Side<'a>,
    pub after: Side<'a>,
}

/// A text by its lines, which have their `\n`.
pub(crate) struct Side<'a> {
    pub text: &'a str,
    /// Where each line starts in `text`, and its end.
    starts: Vec<usize>,
}

impl<'a> Side<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        let ends = lines_at(text).map(|(start, line)| start.saturating_add(line.len()));
        Self { text, starts: std::iter::once(0).chain(ends).collect() }
    }

    /// How many lines there are.
    pub(crate) const fn len(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    /// The text of these lines.
    #[inline]
    pub(crate) fn lines(&self, range: Range<usize>) -> &'a str {
        &self.text[self.starts[range.start]..self.starts[range.end]]
    }

    fn line(&self, at: usize) -> Option<&'a str> {
        (at < self.len()).then(|| self.lines(at..at.saturating_add(1)))
    }
}

impl<'a> Lines<'a> {
    pub(crate) fn new(before: &'a str, after: &'a str) -> Self {
        Self { before: Side::new(before), after: Side::new(after) }
    }

    /// The changed blocks, in order.
    ///
    /// While a text is being typed, its tags do not fit together: then it is a diff of lines.
    pub(crate) fn hunks(&self) -> Vec<Hunk> {
        let (Some(old), Some(new)) = (nodes(&self.before), nodes(&self.after)) else {
            return line_hunks(self.before.text, self.after.text);
        };
        let ends = (self.before.len(), self.after.len());
        let mut found = Vec::new();
        self.compare(&old, &new, ends, &mut found);
        found
    }

    /// `ends`: the lines after the last node of each side.
    fn compare(&self, old: &[Node], new: &[Node], ends: (usize, usize), found: &mut Vec<Hunk>) {
        let mut input = InternedInput::default();
        input.update_before(old.iter().map(|node| self.before.lines(node.lines.clone())));
        input.update_after(new.iter().map(|node| self.after.lines(node.lines.clone())));
        let mut diff = Diff::compute(Algorithm::Histogram, &input);
        diff.postprocess_no_heuristic(&input);

        for hunk in diff.hunks() {
            let (olds, news) = (range(&hunk.before), range(&hunk.after));
            let mut done = (olds.start, news.start);
            for (a, b) in self.pairs(&old[olds.clone()], &new[news.clone()]) {
                let (a, b) = (olds.start.saturating_add(a), news.start.saturating_add(b));
                push_block((old, done.0..a), (new, done.1..b), ends, found);
                // Their first and last lines are the same.
                let inner_ends = (old[a].lines.end.saturating_sub(1), new[b].lines.end.saturating_sub(1));
                self.compare(&old[a].children, &new[b].children, inner_ends, found);
                done = (a.saturating_add(1), b.saturating_add(1));
            }
            push_block((old, done.0..olds.end), (new, done.1..news.end), ends, found);
        }
    }

    /// Which of the changed nodes are one another's, in order: those that have the most lines in common.
    fn pairs(&self, old: &[Node], new: &[Node]) -> Vec<(usize, usize)> {
        /// More is too slow while typing.
        const MAX_COMPARED: usize = 10_000;
        let likeness = |a: usize, b: usize| self.likeness(&old[a], &new[b]);
        if old.len() == new.len() || old.len().saturating_mul(new.len()) > MAX_COMPARED {
            return (0..old.len().min(new.len())).filter(|at| likeness(*at, *at) > 0).map(|at| (at, at)).collect();
        }

        // `best[a][b]`: of the nodes from `a` and `b` on.
        let mut best = vec![vec![0; new.len().saturating_add(1)]; old.len().saturating_add(1)];
        let mut alike = vec![vec![0; new.len()]; old.len()];
        for a in (0..old.len()).rev() {
            for b in (0..new.len()).rev() {
                alike[a][b] = likeness(a, b);
                let paired = if alike[a][b] > 0 {
                    alike[a][b].saturating_add(best[a.saturating_add(1)][b.saturating_add(1)])
                } else {
                    0
                };
                best[a][b] = paired.max(best[a.saturating_add(1)][b]).max(best[a][b.saturating_add(1)]);
            }
        }
        let (mut a, mut b) = (0, 0);
        let mut pairs = Vec::new();
        while a < old.len() && b < new.len() {
            if alike[a][b] > 0
                && best[a][b] == alike[a][b].saturating_add(best[a.saturating_add(1)][b.saturating_add(1)])
            {
                pairs.push((a, b));
                (a, b) = (a.saturating_add(1), b.saturating_add(1));
            } else if best[a][b] == best[a][b.saturating_add(1)] {
                b = b.saturating_add(1);
            } else {
                a = a.saturating_add(1);
            }
        }
        pairs
    }

    /// How many lines are the same. 0: they are not the same element, or have nothing inside.
    fn likeness(&self, old: &Node, new: &Node) -> usize {
        if !(old.is_open && new.is_open) {
            return 0;
        }
        let before = self.before.lines(old.lines.clone()).split_inclusive('\n');
        let after = self.after.lines(new.lines.clone()).split_inclusive('\n');
        if before.clone().next() != after.clone().next() || before.clone().next_back() != after.clone().next_back() {
            return 0;
        }
        before.zip(after).filter(|(a, b)| a == b).count()
    }
}

/// The nodes `old` go, and the nodes `new` come.
fn push_block(
    (old, olds): (&[Node], Range<usize>),
    (new, news): (&[Node], Range<usize>),
    ends: (usize, usize),
    found: &mut Vec<Hunk>,
) {
    if olds.is_empty() && news.is_empty() {
        return;
    }
    let line_of = |nodes: &[Node], at: usize, end: usize| nodes.get(at).map_or(end, |node| node.lines.start);
    let (old, mut new) = (
        line_of(old, olds.start, ends.0)..line_of(old, olds.end, ends.0),
        (line_of(new, news.start, ends.1)..line_of(new, news.end, ends.1), &new[news]),
    );
    // The elements of an array that is empty in the template are a block of their own: see `kept_array`.
    if let Some(close) = new.1.iter().rposition(|node| node.is_stray_close)
        && !(old.is_empty() && close.saturating_add(1) == new.1.len())
    {
        let split = new.1[close].lines.end;
        found.push(Hunk { old: old.start..old.start, new: new.0.start..split });
        new.0.start = split;
    }
    found.push(Hunk { old, new: new.0 });
}

const fn range(range: &Range<u32>) -> Range<usize> {
    range.start as usize..range.end as usize
}

/// A line, or an element of several lines.
#[derive(Debug, PartialEq, Eq)]
struct Node {
    lines: Range<usize>,
    /// Is it `<tag>`, `children` and `</tag>`, each on lines of their own?
    is_open: bool,
    /// The `</hkparam>` of an array whose line in the template is `<hkparam ... numelements="0"></hkparam>`.
    is_stray_close: bool,
    children: Vec<Self>,
}

/// `None`: the tags do not fit together.
fn nodes(lines: &Side<'_>) -> Option<Vec<Node>> {
    let mut at = 0;
    read_nodes(lines, &mut at, None)
}

/// Reads up to the line `</tag>`.
fn read_nodes(lines: &Side<'_>, at: &mut usize, tag: Option<&str>) -> Option<Vec<Node>> {
    let mut nodes = Vec::new();
    while let Some(line) = lines.line(*at) {
        let line = line.trim();
        let start = *at;
        *at = at.saturating_add(1);
        let (mut children, mut is_open, mut is_stray_close) = (Vec::new(), false, false);
        if let Some(closed) = line.strip_prefix("</") {
            let closed = closed.trim_end_matches('>');
            if Some(closed) == tag {
                return Some(nodes);
            }
            is_stray_close = closed == "hkparam" && tag == Some("hkobject");
            if !is_stray_close {
                return None;
            }
        } else if let Some(opened) = opened_tag(line) {
            children = read_nodes(lines, at, Some(opened))?;
            is_open = true;
        }
        nodes.push(Node { lines: start..*at, is_open, is_stray_close, children });
    }
    tag.is_none().then_some(nodes)
}

/// `<hkparam name="a" numelements="1">` -> `hkparam`. None if it is closed on the same line.
fn opened_tag(line: &str) -> Option<&str> {
    let tag = line.strip_prefix('<').filter(|tag| !tag.starts_with('!') && !tag.starts_with('?'))?;
    if line.ends_with("/>") || line.contains("</") {
        return None;
    }
    tag.split(|c: char| c == '>' || c.is_whitespace()).next()
}

/// The changed lines between two texts as they are written (not [`crate::normalize`]d), for showing the
/// changes on the text being edited: the line numbers are those of `new`.
///
/// e.g., `a\nb\n` -> `a\nc\nd\n`: one hunk, `old` = `1..2` (`b`), `new` = `1..3` (`c`, `d`).
#[inline]
pub fn line_changes(old: &str, new: &str) -> Vec<Hunk> {
    line_hunks(old, new)
}

fn line_hunks(before: &str, after: &str) -> Vec<Hunk> {
    let input = InternedInput::new(before, after);
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);
    diff.hunks().map(|hunk| Hunk { old: range(&hunk.before), new: range(&hunk.after) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `(what goes, what comes)` of each block.
    fn changes(before: &str, after: &str) -> Vec<(String, String)> {
        let lines = Lines::new(before, after);
        let text = |side: &Side<'_>, range: Range<usize>| side.lines(range).replace('\n', " ").trim_end().to_owned();
        lines.hunks().into_iter().map(|hunk| (text(&lines.before, hunk.old), text(&lines.after, hunk.new))).collect()
    }

    fn change(old: &str, new: &str) -> (String, String) {
        (old.to_owned(), new.to_owned())
    }

    /// `a` and `b` of each element.
    fn array(elements: &[(&str, &str)]) -> String {
        let element = |(a, b): &(&str, &str)| format!("<hkobject>\n<a>{a}</a>\n<b>{b}</b>\n</hkobject>\n");
        let elements: String = elements.iter().map(element).collect();
        format!(
            "<hkobject name=\"#1\">\n<hkparam name=\"x\" numelements=\"1\">\n{elements}</hkparam>\n<y>1</y>\n</hkobject>\n"
        )
    }

    /// As in the module docs: `Precision Creatures`, `#1167`.
    #[test]
    fn an_element_is_added_next_to_a_changed_one() {
        let before = array(&[("1", "FLAG")]);
        let new = "<hkobject> <a>1</a> <b>FLAG</b> </hkobject>";
        assert_eq!(
            changes(&before, &array(&[("1", "0"), ("1", "FLAG")])),
            [change("", new.replace("FLAG", "0").as_str())]
        );
        let new = "<hkobject> <a>2</a> <b>0</b> </hkobject>";
        let expected = [change("<b>FLAG</b>", "<b>0</b>"), change("", new)];
        assert_eq!(changes(&before, &array(&[("1", "0"), ("2", "0")])), expected);
    }

    #[test]
    fn a_changed_element_is_paired_with_the_one_most_alike() {
        let before = array(&[("1", "1"), ("5", "5")]);
        let after = array(&[("9", "9"), ("1", "1"), ("7", "7"), ("5", "6")]);
        let new = |n: u8| format!("<hkobject> <a>{n}</a> <b>{n}</b> </hkobject>");
        assert_eq!(
            changes(&before, &after),
            [change("", &new(9)), change("", &new(7)), change("<b>5</b>", "<b>6</b>")]
        );
        assert_eq!(changes(&before, &array(&[("5", "5")])), [change(&new(1), "")]);
    }

    #[test]
    fn fields_next_to_each_other_are_one_block() {
        let before = "<a>1</a>\n<b>1</b>\n<c>1</c>\n";
        assert_eq!(
            changes(before, "<a>2</a>\n<b>2</b>\n<c>1</c>\n"),
            [change("<a>1</a> <b>1</b>", "<a>2</a> <b>2</b>")]
        );
        assert_eq!(changes(before, before), []);
    }

    #[test]
    fn the_elements_of_an_empty_array_are_a_block_of_their_own() {
        let empty = "<hkparam name=\"x\" numelements=\"0\"></hkparam>\n";
        let before = format!("<hkobject>\n{empty}<y>1</y>\n</hkobject>\n");
        let after = format!("<hkobject>\n{empty}<hkobject>\n</hkobject>\n</hkparam>\n<y>2</y>\n</hkobject>\n");
        let expected = [change("", "<hkobject> </hkobject> </hkparam>"), change("<y>1</y>", "<y>2</y>")];
        assert_eq!(changes(&before, &after), expected);
    }

    #[test]
    fn tags_that_do_not_fit_together_are_compared_as_lines() {
        assert_eq!(changes("<a>\n1\n</a>\n", "<a>\n2\n</b\n"), [change("1 </a>", "2 </b")]);
        for text in ["<a>\n", "</a>\n", "<a>\n</b>\n"] {
            assert_eq!(nodes(&Side::new(text)), None, "{text}");
        }
    }
}
