//! Checks the values of an object: each is one of its field's type.
//!
//! The parser checks them too, but it stops at the first mistake, and it takes an empty value for `0`
//! (flags) or `null` (a pointer): neither is what someone who emptied the field wanted.
//!
//! | value                                  | problem                               |
//! | -------------------------------------- | ------------------------------------- |
//! | `<hkparam name="flags"></hkparam>`     | `flags` is empty                      |
//! | `<hkparam name="enable">tru</hkparam>` | expected `true` or `false`, but got.. |
//! | `<hkparam name="name"></hkparam>`      | none: a string may be empty           |
//!
//! The pointers are [`crate::schema::check_pointers`]'s: they need the other objects.

use hkx::schema::{Field, Kind, Shape};
use hkx_patch::check_value;

use crate::{
    FieldProblem, open_kept_arrays,
    schema::{field_of, type_label, walk_line},
    tags::{Kind as TagKind, Split, tags},
};

/// Every value of `object` that is not one of its field's type. See the module docs.
pub fn check_values(object: &str) -> Vec<FieldProblem> {
    let split = Split::new(object);
    let object = open_kept_arrays(split.text());
    let mut found = Vec::new();
    let mut objects: Vec<Option<&str>> = Vec::new();
    let mut fields: Vec<Option<&'static str>> = Vec::new();

    let mut start = 0_usize; // of the line, in bytes
    for (line, text) in object.split_inclusive('\n').enumerate() {
        let of_line = field_at(text, objects.last().copied().flatten());
        if let Some((field, value_at)) = of_line
            && let Some(content) = content_of(&object[start.saturating_add(value_at)..])
            && let Some((at, message)) = problem_of(field, content)
        {
            let line = line.saturating_add(content[..at].matches('\n').count());
            found.push(FieldProblem { line: split.source_line(line), message });
        }
        walk_line(text, &mut objects, &mut fields);
        start = start.saturating_add(text.len());
    }
    found
}

/// The field of `class` that `line` opens, if its value is checked here, and the byte the value starts at.
fn field_at(line: &str, class: Option<&str>) -> Option<(&'static Field, usize)> {
    let tag = tags(line).next().filter(|tag| tag.kind == TagKind::OpenField)?;
    let field = field_of(class, crate::attribute(tag.text, "name")?)?;
    let is_checked = !field.ignored && !matches!(field.kind, Kind::Struct | Kind::Pointer | Kind::Variant | Kind::Void);
    is_checked.then(|| (field, tag.end()))
}

/// `rest` up to the `</hkparam>` that closes the field. `None`: something else comes first, e.g. the next field
/// while this one is being typed. The tags are what is wrong then, which the parser tells.
fn content_of(rest: &str) -> Option<&str> {
    let end = tags(rest).find(|tag| !matches!(tag.kind, TagKind::String) && !tag.text.starts_with("<!--"))?;
    (end.kind == TagKind::CloseField).then(|| &rest[..end.at])
}

/// What is wrong with `content` as the value of `field`, and the byte it is at.
fn problem_of(field: &'static Field, content: &str) -> Option<(usize, String)> {
    let may_be_empty = field.shape != Shape::One || matches!(field.kind, Kind::String | Kind::Char);
    if content.trim().is_empty() && !may_be_empty {
        return Some((0, format!("`{}` is empty: expected {}.", field.name, type_label(field))));
    }
    check_value(field, content).err()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `(line, message)` of each problem of a `hkbTwistModifier` with these lines.
    fn problems(fields: &[&str]) -> Vec<(usize, String)> {
        let object = format!("<hkobject name=\"#1\" class=\"hkbTwistModifier\">\n{}\n</hkobject>\n", fields.join("\n"));
        check_values(&object).into_iter().map(|problem| (problem.line, problem.message)).collect()
    }

    #[test]
    fn values_of_their_types_have_no_problem() {
        let fields = [
            "<hkparam name=\"variableBindingSet\">null</hkparam>",
            "<hkparam name=\"name\"></hkparam>",
            "<hkparam name=\"axisOfRotation\">\n0.0\n0.0\n1.0\n0.0\n</hkparam>",
            "<hkparam name=\"twistAngle\">0.5</hkparam>",
            "<hkparam name=\"startBoneIndex\">$variableID[a]$</hkparam>",
            "<hkparam name=\"setAngleMethod\">LINEAR</hkparam>",
        ];
        assert_eq!(problems(&fields), []);
    }

    /// Each on its line: not only the first, as the parser says.
    #[test]
    fn every_wrong_value_is_found() {
        let found = problems(&[
            "<hkparam name=\"enable\">tru</hkparam>",
            "<hkparam name=\"axisOfRotation\">\n0.0\nx\n1.0\n0.0\n</hkparam>",
            "<hkparam name=\"twistAngle\"></hkparam>",
            "<hkparam name=\"startBoneIndex\">1.5</hkparam>",
            "<hkparam name=\"setAngleMethod\">LINEA</hkparam> <hkparam name=\"isAdditive\"></hkparam>",
        ]);
        let lines: Vec<usize> = found.iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, [1, 4, 8, 9, 10, 10], "{found:#?}");
        assert!(found[2].1.starts_with("`twistAngle` is empty"), "{found:#?}");
    }

    /// The parser takes them for `0`.
    #[test]
    fn empty_flags_are_a_problem_in_the_innermost_object_too() {
        let object = "<hkobject name=\"#1\" class=\"hkbBehaviorGraphData\">\n\
                      <hkparam name=\"variableInfos\" numelements=\"1\">\n<hkobject>\n<hkparam name=\"role\">\n<hkobject>\n\
                      <hkparam name=\"role\">ROLE_DEFAULT</hkparam>\n<hkparam name=\"flags\"></hkparam>\n\
                      </hkobject>\n</hkparam>\n</hkobject>\n</hkparam>\n</hkobject>\n";
        let found = check_values(object);
        assert_eq!(found.iter().map(|problem| problem.line).collect::<Vec<_>>(), [6], "{found:?}");
        assert_eq!(check_values(&object.replace("\"flags\"><", "\"flags\">0<")), []);
    }
}
