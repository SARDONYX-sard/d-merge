//! Checks how an object is put together: every tag is closed where it has to be, and every object has each of
//! its fields once.
//!
//! The parser reads a patch, which is only what changed: a tag or a field that was taken out is a block that
//! takes something out, and it has nothing to say about that. But the object is broken:
//!
//! | what was done                  | [`Structure`]                                             |
//! | ------------------------------ | --------------------------------------------------------- |
//! | a `</hkparam>` is gone         | `tags`: `<hkparam name="role">` is not closed             |
//! | a `</hkobject>` too many       | `tags`: closes nothing                                    |
//! | the line of a field is gone    | `fields`: Missing field                                   |
//! | the line of a field is doubled | `fields`: written twice (only the first is read)          |

use hkx::schema::{Class, HK2010};

use crate::{
    FieldProblem, attribute, open_kept_arrays,
    schema::{nested_class, xml_fields},
    tags::{Kind, Split, tags},
};

/// What is wrong with how an object is put together. See the module docs.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Structure {
    /// Tags that do not fit together.
    pub tags: Vec<FieldProblem>,
    /// Fields an object lacks, or has twice. Empty while there are `tags`: a field may belong to anything then.
    pub fields: Vec<FieldProblem>,
}

/// A tag that is not closed yet, and the line it is on.
enum Open<'a> {
    Object { line: usize, class: Option<&'static Class>, written: Vec<&'a str> },
    Field { line: usize, name: &'a str, nested: Option<&'static Class> },
}

/// Reads all of `object`. See [`Structure`].
pub fn check_structure(object: &str) -> Structure {
    let split = Split::new(object);
    let object = open_kept_arrays(split.text());
    let mut walk = Walk::default();
    for (line, text) in object.lines().enumerate() {
        walk.line(line, text);
    }
    let mut found = walk.finish();
    for problem in found.tags.iter_mut().chain(&mut found.fields) {
        problem.line = split.source_line(problem.line);
    }
    found
}

#[derive(Default)]
struct Walk<'a> {
    open: Vec<Open<'a>>,
    /// The `</hkobject>` of the whole object was passed.
    is_done: bool,
    /// There is something after it, which was told of.
    is_past_end: bool,
    found: Structure,
}

impl<'a> Walk<'a> {
    fn line(&mut self, line: usize, text: &'a str) {
        let mut tags = tags(text).filter(|tag| !tag.text.starts_with("<!--"));
        let Some(tag) = tags.next() else { return };
        if self.is_done {
            // Once: a `</hkobject>` too many puts all that follows here.
            if !std::mem::replace(&mut self.is_past_end, true) {
                self.tag_problem(line, "This is after the end of the object.".to_owned());
            }
            return;
        }
        let is_closed = tags.any(|tag| tag.kind == Kind::CloseField);
        match tag.kind {
            Kind::OpenObject => self.object(line, tag.text),
            Kind::OpenField if is_closed => {
                self.field(line, tag.text);
                self.open.pop();
            }
            Kind::OpenField => self.field(line, tag.text),
            Kind::Empty if tag.text.starts_with("<hkparam") => {
                self.field(line, tag.text);
                self.open.pop();
            }
            Kind::CloseObject => self.close_object(line),
            Kind::CloseField => self.close_field(line),
            Kind::Empty | Kind::String | Kind::Other => {}
        }
    }

    fn object(&mut self, line: usize, tag: &'a str) {
        let class = match self.open.last() {
            None => {
                if attribute(tag, "name").is_none() {
                    self.tag_problem(line, NO_START.to_owned());
                }
                attribute(tag, "class").and_then(|class| HK2010.find(class))
            }
            Some(Open::Field { nested, .. }) => *nested,
            Some(Open::Object { .. }) => {
                self.tag_problem(line, "An `<hkobject>` has to be in an `<hkparam>`.".to_owned());
                None
            }
        };
        self.open.push(Open::Object { line, class, written: Vec::new() });
    }

    /// Opens a field, and closes the one above that was not: it cannot have a field in it.
    fn field(&mut self, line: usize, tag: &'a str) {
        self.unclosed_field();
        let name = attribute(tag, "name").unwrap_or_default();
        let mut nested = None;
        if let Some(Open::Object { class, written, .. }) = self.open.last_mut() {
            nested = class.and_then(|class| class.field(name)).and_then(|(_, field)| nested_class(field));
            if written.contains(&name) {
                let message = format!("`{name}` is written twice in this object: only the first is read.");
                self.found.fields.push(FieldProblem { line, message });
            } else {
                written.push(name);
            }
        } else {
            self.tag_problem(line, NO_START.to_owned());
        }
        self.open.push(Open::Field { line, name, nested });
    }

    fn close_field(&mut self, line: usize) {
        // Of `<hkparam>`, `<hkobject>`, `</hkparam>`: the object is what was not closed.
        let is_in_object = matches!(self.open.last(), Some(Open::Object { .. }));
        if is_in_object && self.open.len() > 1 && self.closes_outer_field() {
            self.unclosed_object();
        }
        match self.open.last() {
            Some(Open::Field { .. }) => {
                self.open.pop();
            }
            _ => self.tag_problem(line, "This `</hkparam>` closes nothing.".to_owned()),
        }
    }

    /// Is the open object in a field? Then `</hkparam>` is that field's.
    fn closes_outer_field(&self) -> bool {
        self.open.iter().nth_back(1).is_some_and(|open| matches!(open, Open::Field { .. }))
    }

    fn close_object(&mut self, line: usize) {
        self.unclosed_field();
        let Some(Open::Object { line, class, written }) = self.open.pop() else {
            return self.tag_problem(line, "This `</hkobject>` closes nothing.".to_owned());
        };
        self.is_done |= self.open.is_empty();
        let fields = class.into_iter().flat_map(|class| xml_fields(class.name)).map(|field| field.name);
        let missing = fields.filter(|name| !written.contains(name));
        let missing = missing.map(|name| FieldProblem { line, message: format!("Missing field `{name}`.") });
        self.found.fields.extend(missing);
    }

    fn unclosed_field(&mut self) {
        if let Some(&Open::Field { line, name, .. }) = self.open.last() {
            self.open.pop();
            self.tag_problem(line, format!("`<hkparam name=\"{name}\">` is not closed."));
        }
    }

    fn unclosed_object(&mut self) {
        if let Some(&Open::Object { line, .. }) = self.open.last() {
            self.open.pop();
            self.tag_problem(line, "This `<hkobject>` is not closed.".to_owned());
        }
    }

    fn tag_problem(&mut self, line: usize, message: String) {
        self.found.tags.push(FieldProblem { line, message });
    }

    fn finish(mut self) -> Structure {
        if self.open.is_empty() && !self.is_done && self.found.tags.is_empty() {
            self.tag_problem(0, NO_START.to_owned());
        }
        while !self.open.is_empty() {
            self.unclosed_field();
            self.unclosed_object();
        }
        if !self.found.tags.is_empty() {
            self.found.fields.clear();
        }
        self.found
    }
}

const NO_START: &str = "The object has to start with `<hkobject name=\"#0106\" class=\"...\">`.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::skeleton;

    /// A whole object with an object in it.
    fn object() -> String {
        let object = skeleton("hkbBehaviorGraphData", "#1").unwrap();
        let empty = "<hkparam name=\"variableInfos\" numelements=\"0\"></hkparam>\n";
        let infos = "<hkparam name=\"variableInfos\" numelements=\"1\">\n<hkobject>\n<hkparam name=\"role\">\n<hkobject>\n\
                     <hkparam name=\"role\">ROLE_DEFAULT</hkparam>\n<hkparam name=\"flags\">0</hkparam>\n</hkobject>\n</hkparam>\n\
                     <hkparam name=\"type\">VARIABLE_TYPE_REAL</hkparam>\n</hkobject>\n</hkparam>\n";
        assert!(object.contains(empty), "{object}");
        object.replace(empty, infos)
    }

    fn line_of(object: &str, part: &str) -> usize {
        object.lines().position(|line| line.contains(part)).unwrap()
    }

    fn lines(problems: &[FieldProblem]) -> Vec<usize> {
        problems.iter().map(|problem| problem.line).collect()
    }

    #[test]
    fn a_whole_object_has_no_problem_however_it_is_written() {
        assert_eq!(check_structure(&object()), Structure::default());
        assert_eq!(check_structure(&object().replace('\n', " ")), Structure::default());
        let kept = object().replace(
            "<hkparam name=\"eventInfos\" numelements=\"0\"></hkparam>\n",
            "<hkparam name=\"eventInfos\" numelements=\"0\"></hkparam>\n<hkobject>\n<hkparam name=\"flags\">0</hkparam>\n</hkobject>\n</hkparam>\n",
        );
        assert_ne!(kept, object());
        assert_eq!(check_structure(&kept), Structure::default(), "a push to an empty array");
    }

    #[test]
    fn a_tag_without_its_other_one_is_found() {
        let object = object();
        let role = line_of(&object, "\"role\">\n".trim_end());
        let broken = |from: &str, to: &str| check_structure(&object.replacen(from, to, 1));

        assert_eq!(
            lines(
                &broken("</hkobject>\n</hkparam>\n<hkparam name=\"type\"", "</hkobject>\n<hkparam name=\"type\"").tags
            ),
            [role]
        );
        assert_eq!(lines(&broken("0</hkparam>\n</hkobject>\n", "0</hkparam>\n").tags), [role + 1]);
        assert_eq!(broken("0</hkparam>\n</hkobject>\n", "0</hkparam>\n</hkobject>\n</hkobject>\n").tags.len(), 2);
        assert_eq!(lines(&broken("0</hkparam>", "0").tags), [role + 3]);

        let (_, headless) = object.split_once('\n').unwrap();
        assert_eq!(check_structure(headless).tags[0], FieldProblem { line: 0, message: NO_START.to_owned() });
        assert_eq!(lines(&check_structure(&[&object, "</hkobject>\n"].concat()).tags), [object.lines().count()]);
        assert_eq!(check_structure("").tags.len(), 1);
    }

    #[test]
    fn a_field_is_there_once() {
        let object = object();
        let without = object.replace("<hkparam name=\"flags\">0</hkparam>\n", "");
        let missing =
            FieldProblem { line: line_of(&object, "ROLE_DEFAULT") - 1, message: "Missing field `flags`.".to_owned() };
        assert_eq!(check_structure(&without), Structure { tags: Vec::new(), fields: vec![missing] });

        let line = "<hkparam name=\"flags\">0</hkparam>\n";
        let twice = check_structure(&object.replace(line, &line.repeat(2)));
        assert_eq!((lines(&twice.fields), twice.tags.len()), (vec![line_of(&object, "flags") + 1], 0));
    }
}
