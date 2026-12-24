//! Behavior events and variables (what Nemesis' `$eventID[name]$` / `$variableID[name]$` refer to).
//!
//! An event or variable lives in several parallel arrays, one entry each at the same index:
//!
//! | object class                 | event          | variable                                     |
//! | ---------------------------- | -------------- | -------------------------------------------- |
//! | `hkbBehaviorGraphStringData` | `eventNames`   | `variableNames`                              |
//! | `hkbBehaviorGraphData`       | `eventInfos`   | `variableInfos`                              |
//! | `hkbVariableValueSet`        |                | `wordVariableValues` (the initial value)     |
//!
//! These functions edit one array of one object text; [`add_event`] / [`add_variable`] edit all
//! of them. A Nemesis mod appends (never inserts), so entries are always added at the end.
//! `numelements` is left as is: Nemesis / d-merge count the elements themselves, and leaving it
//! keeps patches of different mods from conflicting on that line.

use std::{borrow::Cow, ops::Range};

use crate::{
    kept_array::is_kept_line,
    offset_in,
    rewrite::{Rewrite, lines_at},
};

/// How patches refer to an event: `$eventID[name]$`.
pub const EVENT_ID_PREFIX: &str = "$eventID[";
/// How patches refer to a variable: `$variableID[name]$`.
pub const VARIABLE_ID_PREFIX: &str = "$variableID[";

/// Variable types that keep their initial value in `wordVariableValues`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableType {
    Bool,
    Int8,
    Int16,
    Int32,
    Real,
}

impl VariableType {
    pub const ALL: [Self; 5] = [Self::Bool, Self::Int8, Self::Int16, Self::Int32, Self::Real];

    /// e.g. `VARIABLE_TYPE_REAL`
    pub const fn havok_name(self) -> &'static str {
        match self {
            Self::Bool => "VARIABLE_TYPE_BOOL",
            Self::Int8 => "VARIABLE_TYPE_INT8",
            Self::Int16 => "VARIABLE_TYPE_INT16",
            Self::Int32 => "VARIABLE_TYPE_INT32",
            Self::Real => "VARIABLE_TYPE_REAL",
        }
    }

    /// The type as [`variable_types`] gives it. e.g. `REAL`
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bool => "BOOL",
            Self::Int8 => "INT8",
            Self::Int16 => "INT16",
            Self::Int32 => "INT32",
            Self::Real => "REAL",
        }
    }

    /// The type named so by [`variable_types`]. `None`: one without a word value (`POINTER`,
    /// `VECTOR4`, `QUATERNION`). e.g. `REAL` -> `Real`
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// The `wordVariableValues` value `word` as it is typed: the other way of [`Self::word_value`].
    ///
    /// e.g. `Real` + `1045220557` -> `0.2`, `Bool` + `1` -> `true`, `Int32` + `-3` -> `-3`
    pub fn show(self, word: i64) -> String {
        match self {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // the f32 bits, as written
            Self::Real => format!("{:?}", f32::from_bits(word as u32)),
            Self::Bool => (word != 0).to_string(),
            Self::Int8 | Self::Int16 | Self::Int32 => word.to_string(),
        }
    }

    /// The `wordVariableValues` value of `input` (a REAL is stored as its f32 bits).
    ///
    /// e.g. `Real` + `0.2` -> `1045220557`, `Bool` + `true` -> `1`
    pub fn word_value(self, input: &str) -> Option<i64> {
        let input = input.trim();
        match self {
            Self::Real if input.is_empty() => Some(0), // the bits of `0.0`
            Self::Real => input.parse::<f32>().ok().map(|f| i64::from(f.to_bits())),
            Self::Bool => match input.to_ascii_lowercase().as_str() {
                "" | "0" | "false" => Some(0),
                "1" | "true" => Some(1),
                _ => None,
            },
            Self::Int8 | Self::Int16 | Self::Int32 => {
                if input.is_empty() {
                    Some(0)
                } else {
                    input.parse::<i64>().ok()
                }
            }
        }
    }
}

/// The `<hkcstring>` names of an array, e.g. `eventNames` of a `hkbBehaviorGraphStringData`.
pub fn names<'a>(object: &'a str, param: &str) -> Vec<&'a str> {
    let Some(array) = Array::find(object, param) else { return Vec::new() };
    let name_of = |element: &'a str| {
        let line = element.lines().next()?;
        line.trim().strip_prefix("<hkcstring>")?.strip_suffix("</hkcstring>")
    };
    array.elements().filter_map(name_of).collect()
}

/// The 0-based line of `name` in array `param` of `object` (ignoring ASCII case, as Nemesis does),
/// to open the place an event or variable is defined at.
///
/// e.g., `eventNames` + `moveStop` -> the line of `<hkcstring>moveStop</hkcstring>`
pub fn name_line(object: &str, param: &str, name: &str) -> Option<usize> {
    let mut lines = object.lines().enumerate();
    lines.find(|(_, line)| after_name(line, param).is_some())?;
    let (line, _) = lines.take_while(|(_, line)| !line.trim_start().starts_with("</hkparam>")).find(|(_, line)| {
        let value = line.trim().strip_prefix("<hkcstring>").and_then(|v| v.strip_suffix("</hkcstring>"));
        value.is_some_and(|value| value.eq_ignore_ascii_case(name))
    })?;
    Some(line)
}

/// The type of each entry of `variableInfos` of a `hkbBehaviorGraphData`, by index, without the
/// `VARIABLE_TYPE_` prefix.
///
/// e.g., `<hkparam name="type">VARIABLE_TYPE_REAL</hkparam>` -> `REAL`
pub fn variable_types(graph_data: &str) -> Vec<&str> {
    const OPEN: &str = "<hkparam name=\"type\">";
    let mut lines = graph_data.lines();
    if !lines.any(|line| line.trim_start().starts_with("<hkparam name=\"variableInfos\"")) {
        return Vec::new();
    }
    // The array ends at a `</hkparam>` with its own indent, or a field on one line when it is empty.
    lines
        .take_while(|line| !line.trim_start().starts_with("<hkparam name=\"") || line.contains(OPEN) || is_nested(line))
        .filter_map(|line| line.trim().strip_prefix(OPEN)?.strip_suffix("</hkparam>"))
        .map(|kind| kind.strip_prefix("VARIABLE_TYPE_").unwrap_or(kind))
        .collect()
}

/// The `value` of each element of `wordVariableValues` of a `hkbVariableValueSet`, by index: the
/// initial value of each variable. See [`VariableType::show`].
///
/// e.g. `<hkobject><hkparam name="value">1045220557</hkparam></hkobject>` -> `1045220557`
pub fn word_values(value_set: &str) -> Vec<i64> {
    let Some(array) = Array::find(value_set, "wordVariableValues") else { return Vec::new() };
    let value_of = |element: &str| {
        element.lines().find_map(|line| {
            let value = line.trim().strip_prefix("<hkparam name=\"value\">")?.strip_suffix("</hkparam>")?;
            value.trim().parse::<i64>().ok()
        })
    };
    array.elements().map(|element| value_of(element).unwrap_or_default()).collect()
}

/// The 0-based line element `index` of the array `param` of `object` starts at.
///
/// e.g. `wordVariableValues`, 1 -> the line of the second `<hkobject>` of it
pub fn element_line(object: &str, param: &str, index: usize) -> Option<usize> {
    let element = Array::find(object, param)?.elements().nth(index)?;
    Some(object[..offset_in(object, element)].matches('\n').count())
}

/// `object` with the field `field` of element `index` of the array `param` set to `value`. `None`:
/// there is no such element or field.
///
/// e.g. `variableInfos`, 3, `type`, `VARIABLE_TYPE_REAL`;
/// `wordVariableValues`, 3, `value`, `1045220557`
pub fn set_element_field(object: &str, param: &str, index: usize, field: &str, value: &str) -> Option<String> {
    let array = Array::find(object, param)?;
    let mut lines = array.elements().nth(index)?.lines();
    let line = lines.find(|line| after_name(line, field).is_some_and(|rest| rest.starts_with('>')))?;

    Some(array.with_line(line, &format!("<hkparam name=\"{field}\">{value}</hkparam>")))
}

/// A field inside a `variableInfos` element, not the next field of the object.
fn is_nested(line: &str) -> bool {
    ["\"role\"", "\"flags\""].iter().any(|name| line.contains(name))
}

/// Element `index` of the name array `param` with a new name.
///
/// e.g., `eventNames`, 1, `run` turns `<hkcstring>moveStop</hkcstring>` into `<hkcstring>run</hkcstring>`
pub fn rename(object: &str, param: &str, index: usize, new_name: &str) -> Option<String> {
    let array = Array::find(object, param)?;
    let line = array.elements().nth(index)?.lines().next()?;
    Some(array.with_line(line, &format!("<hkcstring>{new_name}</hkcstring>")))
}

/// `text` with every use of a name changed, or `None` if it has none. Case is ignored, as Nemesis
/// and d-merge do.
///
/// e.g., `$eventID[`, `old`, `new`: `<hkparam name="id">$EVENTID[OLD]$</hkparam>` ->
/// `<hkparam name="id">$EVENTID[new]$</hkparam>`
pub fn rename_uses(text: &str, prefix: &str, old: &str, new: &str) -> Option<String> {
    let mut out = Rewrite::new(text);
    for (at, _) in text.match_indices('$') {
        let rest = &text[at..];
        let after_prefix = rest
            .get(prefix.len()..)
            .filter(|_| rest.get(..prefix.len()).is_some_and(|p| p.eq_ignore_ascii_case(prefix)));
        let name = after_prefix.and_then(|after| after.get(..old.len())).filter(|name| name.eq_ignore_ascii_case(old));
        let closed = after_prefix.and_then(|after| after.get(old.len()..)).is_some_and(|tail| tail.starts_with("]$"));
        if name.is_some() && closed {
            let name_start = at.saturating_add(prefix.len());
            out.replace(name_start..name_start.saturating_add(old.len()), new);
        }
    }
    match out.finish() {
        Cow::Borrowed(_) => None,
        Cow::Owned(renamed) => Some(renamed),
    }
}

/// Appends an element (lines relative to the element indent) to array `param` of `object`.
pub fn push(object: &str, param: &str, element: &[&str]) -> Option<String> {
    let array = Array::find(object, param)?;
    let mut out = array.edit();
    for line in element {
        for part in [array.indent, "\t", line, "\n"] {
            out.insert(array.elements.end, part);
        }
    }
    Some(array.finish(out))
}

/// Removes element `index` of array `param` of `object`.
#[inline]
pub fn remove(object: &str, param: &str, index: usize) -> Option<String> {
    let array = Array::find(object, param)?;
    let element = array.elements().nth(index)?;

    let mut out = array.edit();
    let start = offset_in(object, element);
    out.remove(start..start.saturating_add(element.len()));
    Some(array.finish(out))
}

/// `(string data, graph data)` with event `name` appended.
pub fn add_event(string_data: &str, graph_data: &str, name: &str) -> Option<(String, String)> {
    let string_data = push(string_data, "eventNames", &[&format!("<hkcstring>{name}</hkcstring>")])?;
    let graph_data =
        push(graph_data, "eventInfos", &["<hkobject>", "\t<hkparam name=\"flags\">0</hkparam>", "</hkobject>"])?;
    Some((string_data, graph_data))
}

/// `(string data, graph data, value set)` with variable `name` appended.
pub fn add_variable(
    string_data: &str,
    graph_data: &str,
    value_set: &str,
    name: &str,
    kind: VariableType,
    value: i64,
) -> Option<(String, String, String)> {
    let string_data = push(string_data, "variableNames", &[&format!("<hkcstring>{name}</hkcstring>")])?;
    let type_line = format!("\t<hkparam name=\"type\">{}</hkparam>", kind.havok_name());
    let graph_data = push(
        graph_data,
        "variableInfos",
        &[
            "<hkobject>",
            "\t<hkparam name=\"role\">",
            "\t\t<hkobject>",
            "\t\t\t<hkparam name=\"role\">ROLE_DEFAULT</hkparam>",
            "\t\t\t<hkparam name=\"flags\">0</hkparam>",
            "\t\t</hkobject>",
            "\t</hkparam>",
            &type_line,
            "</hkobject>",
        ],
    )?;
    let value_line = format!("\t<hkparam name=\"value\">{value}</hkparam>");
    let value_set = push(value_set, "wordVariableValues", &["<hkobject>", &value_line, "</hkobject>"])?;
    Some((string_data, graph_data, value_set))
}

/// The leading whitespace of `line`.
fn indent_of(line: &str) -> &str {
    &line[..line.len().saturating_sub(line.trim_start().len())]
}

/// What follows the name of the field `field`, if `line` opens it.
///
/// e.g., `\t<hkparam name="type">VARIABLE_TYPE_REAL</hkparam>`, `type` -> `>VARIABLE_TYPE_REAL</hkparam>`
fn after_name<'a>(line: &'a str, field: &str) -> Option<&'a str> {
    line.trim_start().strip_prefix("<hkparam name=\"")?.strip_prefix(field)?.strip_prefix('"')
}

/// Is `line` the closing tag `tag` of what was opened at `indent`?
fn closes(line: &str, tag: &str, indent: &str) -> bool {
    line.trim() == tag && indent_of(line) == indent
}

/// Where an array field and its elements are in an object.
struct Array<'a> {
    object: &'a str,
    /// The field's indent.
    indent: &'a str,
    /// From the `</hkparam>` on the opening line to the end of that line, if it has one: an edit takes it out.
    inline_close: Option<Range<usize>>,
    /// The lines of the elements: from the end of the opening line to the closing `</hkparam>` line.
    elements: Range<usize>,
    /// `<hkparam name="x" numelements="0"></hkparam>` without elements: an edit writes the closing line.
    is_empty_line: bool,
}

impl<'a> Array<'a> {
    fn find(object: &'a str, param: &str) -> Option<Self> {
        let (at, line) = lines_at(object).find(|(_, line)| after_name(line, param).is_some())?;
        let indent = indent_of(line);
        let start = at.saturating_add(line.len());
        let rest = &object[start..];

        let opening = line.trim_end_matches(['\n', '\r']).strip_suffix("</hkparam>");
        // A push that kept the line of the empty array has its elements after it.
        let is_empty_line = opening.is_some() && !is_kept_line(line, rest);
        let len = if is_empty_line {
            0
        } else {
            lines_at(rest).find(|(_, line)| closes(line, "</hkparam>", indent)).map(|(close, _)| close)?
        };
        Some(Self {
            object,
            indent,
            inline_close: opening.map(|opening| at.saturating_add(opening.len())..start),
            elements: start..start.saturating_add(len),
            is_empty_line,
        })
    }

    /// The lines of each element: one line (`<hkcstring>`, a pointer) or an `<hkobject>` block.
    fn elements(&self) -> impl Iterator<Item = &'a str> + use<'a> {
        let mut rest = &self.object[self.elements.clone()];
        std::iter::from_fn(move || {
            let element;
            (element, rest) = rest.split_at(first_element_len(rest)?);
            Some(element)
        })
    }

    /// The object with `line` of an element (without its line end) replaced by `new`, at the same indent.
    fn with_line(&self, line: &str, new: &str) -> String {
        let start = offset_in(self.object, line);
        let mut out = self.edit();
        out.replace(start.saturating_add(indent_of(line).len())..start.saturating_add(line.len()), new);
        self.finish(out)
    }

    /// Starts an edit of the elements. See [`Self::finish`].
    fn edit(&self) -> Rewrite<'a> {
        let mut out = Rewrite::new(self.object);
        if let Some(close) = &self.inline_close {
            out.replace(close.clone(), "\n");
        }
        out
    }

    /// The edited object, with the array closed and a `\n` at the end.
    fn finish(&self, mut out: Rewrite<'a>) -> String {
        if self.is_empty_line {
            for part in [self.indent, "</hkparam>\n"] {
                out.insert(self.elements.end, part);
            }
        }
        let mut out = out.finish().into_owned();
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out
    }
}

/// How long the first element of `elements` is. `None`: there are no more.
fn first_element_len(elements: &str) -> Option<usize> {
    let mut lines = lines_at(elements);
    let (_, first) = lines.next()?;
    if first.trim() != "<hkobject>" {
        return Some(first.len());
    }
    let close = lines.find(|(_, line)| closes(line, "</hkobject>", indent_of(first)));
    Some(close.map_or(elements.len(), |(start, line)| start.saturating_add(line.len())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_initial_value_is_zero_of_any_type() {
        for kind in VariableType::ALL {
            assert_eq!(kind.word_value(""), Some(0), "{kind:?}");
            assert_eq!(kind.word_value("  "), Some(0), "{kind:?}");
        }
        assert_eq!(VariableType::Real.word_value("0.2"), Some(1_045_220_557));
        assert_eq!(VariableType::Real.word_value("x"), None);
    }

    const STRING_DATA: &str =
        "\t\t<hkobject name=\"#0092\" class=\"hkbBehaviorGraphStringData\" signature=\"0xc713064e\">
\t\t\t<hkparam name=\"eventNames\" numelements=\"2\">
\t\t\t\t<hkcstring>moveStart</hkcstring>
\t\t\t\t<hkcstring>moveStop</hkcstring>
\t\t\t</hkparam>
\t\t\t<hkparam name=\"variableNames\" numelements=\"0\"></hkparam>
\t\t</hkobject>
";
    const GRAPH_DATA: &str = "\t\t<hkobject name=\"#0094\" class=\"hkbBehaviorGraphData\" signature=\"0x95aca5d\">
\t\t\t<hkparam name=\"eventInfos\" numelements=\"1\">
\t\t\t\t<hkobject>
\t\t\t\t\t<hkparam name=\"flags\">0</hkparam>
\t\t\t\t</hkobject>
\t\t\t</hkparam>
\t\t\t<hkparam name=\"variableInfos\" numelements=\"0\"></hkparam>
\t\t</hkobject>
";
    const VALUE_SET: &str = "\t\t<hkobject name=\"#0093\" class=\"hkbVariableValueSet\" signature=\"0x27812d8d\">
\t\t\t<hkparam name=\"wordVariableValues\" numelements=\"0\"></hkparam>
\t\t</hkobject>
";

    #[test]
    fn reads_variable_types() {
        let (_, graph_data, _) = add_variable(STRING_DATA, GRAPH_DATA, VALUE_SET, "a", VariableType::Real, 0).unwrap();
        let (string_data, graph_data, value_set) = (STRING_DATA, graph_data, VALUE_SET);
        let (_, graph_data, _) = add_variable(string_data, &graph_data, value_set, "b", VariableType::Bool, 0).unwrap();
        assert_eq!(variable_types(&graph_data), ["REAL", "BOOL"]);
        assert!(variable_types(GRAPH_DATA).is_empty());
    }

    #[test]
    fn renames_names_and_their_uses() {
        let renamed = rename(STRING_DATA, "eventNames", 1, "run").unwrap();
        assert_eq!(names(&renamed, "eventNames"), ["moveStart", "run"]);
        assert!(rename(STRING_DATA, "eventNames", 9, "run").is_none());

        let text = "a $eventID[moveStop]$ b $EVENTID[MOVESTOP]$ $eventID[moveStopped]$ $variableID[moveStop]$";
        let expected = "a $eventID[run]$ b $EVENTID[run]$ $eventID[moveStopped]$ $variableID[moveStop]$";
        assert_eq!(rename_uses(text, "$eventID[", "moveStop", "run").as_deref(), Some(expected));
        assert_eq!(rename_uses("nothing", "$eventID[", "moveStop", "run"), None);
    }

    #[test]
    fn add_and_remove() {
        assert_eq!(names(STRING_DATA, "eventNames"), ["moveStart", "moveStop"]);
        assert_eq!(name_line(STRING_DATA, "eventNames", "movestop"), Some(3));
        assert_eq!(name_line(STRING_DATA, "variableNames", "moveStop"), None);

        let (string_data, graph_data) = add_event(STRING_DATA, GRAPH_DATA, "MyEvent").unwrap();
        assert_eq!(names(&string_data, "eventNames"), ["moveStart", "moveStop", "MyEvent"]);
        assert_eq!(Array::find(&graph_data, "eventInfos").unwrap().elements().count(), 2);

        // The array is empty in the template, and the element follows its line.
        let kept = "\t\t\t<hkparam name=\"eventNames\" numelements=\"0\"></hkparam>\n\t\t\t\t<hkcstring>Hi</hkcstring>\n\t\t\t</hkparam>\n";
        let array = Array::find(kept, "eventNames").unwrap();
        assert!(array.elements().eq(["\t\t\t\t<hkcstring>Hi</hkcstring>\n"]));

        let (string_data, graph_data, value_set) =
            add_variable(&string_data, &graph_data, VALUE_SET, "myVar", VariableType::Real, 1_045_220_557).unwrap();
        assert_eq!(names(&string_data, "variableNames"), ["myVar"]);
        assert!(graph_data.contains("VARIABLE_TYPE_REAL"));
        assert!(
            value_set.contains(
                "\t\t\t\t\t<hkparam name=\"value\">1045220557</hkparam>\n\t\t\t\t</hkobject>\n\t\t\t</hkparam>"
            )
        );

        let removed = remove(&string_data, "eventNames", 2).unwrap();
        assert_eq!(names(&removed, "eventNames"), ["moveStart", "moveStop"]);
        assert_eq!(VariableType::Real.word_value("0.2"), Some(1_045_220_557));
    }

    #[test]
    fn a_variable_s_type_and_initial_value_are_read_and_set() {
        let (_, graph_data, value_set) =
            add_variable(STRING_DATA, GRAPH_DATA, VALUE_SET, "a", VariableType::Real, 1_045_220_557).unwrap();
        assert_eq!(word_values(&value_set), [1_045_220_557]);
        assert_eq!(VariableType::from_name(variable_types(&graph_data)[0]), Some(VariableType::Real));
        assert_eq!(VariableType::Real.show(1_045_220_557), "0.2");
        assert_eq!((VariableType::Bool.show(1), VariableType::Int8.show(-3)), ("true".to_owned(), "-3".to_owned()));
        assert_eq!(VariableType::from_name("POINTER"), None, "no word value");

        let graph_data = set_element_field(&graph_data, "variableInfos", 0, "type", "VARIABLE_TYPE_INT8").unwrap();
        assert_eq!(variable_types(&graph_data), ["INT8"]);
        assert!(graph_data.contains("ROLE_DEFAULT"), "the rest kept");
        assert_eq!(element_line(&value_set, "wordVariableValues", 0), Some(2), "after the object's and the field's");
        assert_eq!(element_line(STRING_DATA, "eventNames", 1), Some(3));
        assert_eq!(element_line(STRING_DATA, "eventNames", 2), None);
        let value_set = set_element_field(&value_set, "wordVariableValues", 0, "value", "7").unwrap();
        assert_eq!(word_values(&value_set), [7]);
        assert!(set_element_field(&value_set, "wordVariableValues", 1, "value", "7").is_none(), "no element 1");
    }
}
