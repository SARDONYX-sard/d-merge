//! Editor help from the table of Havok classes ([`HK2010`]): the class around a line, field snippets,
//! new object skeletons, pointer target checks.

use std::fmt::Write as _;

use hkx::schema::HK2010;
pub use hkx::schema::{Class, EnumRef, Field, Kind, Shape};

use crate::{attribute, tags::Split};

/// Every class name (alphabetical).
pub fn class_names() -> Vec<&'static str> {
    HK2010.classes().iter().map(|class| class.name).collect()
}

/// A class by its name.
#[inline]
pub fn find_class(name: &str) -> Option<&'static Class> {
    HK2010.find(name)
}

/// Is `field` a list, written with `numelements`?
#[inline]
pub const fn is_list(field: &Field) -> bool {
    matches!(field.shape, Shape::Array | Shape::SimpleArray | Shape::RelArray)
}

/// The names of an enum or of flags, e.g. `MODE_SINGLE_PLAY`. Empty for other fields.
pub fn value_names(field: &Field) -> Vec<&'static str> {
    let Some(EnumRef::Enum(names) | EnumRef::Flags(names)) = field.names else { return Vec::new() };
    names.items.iter().map(|(name, _)| *name).collect()
}

/// The class of the objects written inside of `field`, if it holds any: these do not name their class.
pub(crate) fn nested_class(field: &Field) -> Option<&'static Class> {
    field.class.filter(|_| field.kind == Kind::Struct)
}

/// The class of an `<hkobject .. class="x" ..>` line.
#[inline]
pub fn class_of_line(line: &str) -> Option<&str> {
    attribute(line, "class")
}

/// A field's type for people. e.g. `hkReal`, `Array<pointer>`, `Enum(hkInt8)`
pub fn type_label(field: &Field) -> String {
    let element = element_label(field);
    match field.shape {
        Shape::One => element,
        Shape::Fixed(count) => format!("{element}[{count}]"),
        shape @ (Shape::Array | Shape::SimpleArray | Shape::RelArray) => format!("{shape:?}<{element}>"),
    }
}

/// The type of an element of a list, or of the field itself if it is none. e.g. `pointer`
pub fn element_label(field: &Field) -> String {
    match field.names {
        Some(EnumRef::Enum(_)) => format!("Enum({})", field.kind),
        Some(EnumRef::Flags(_)) => format!("Flags({})", field.kind),
        None => field.kind.to_string(),
    }
}

/// The type at a JSON path of a patch, following nested objects by the types of their fields.
///
/// e.g. `#0106/hkbModifierList/enable` -> `hkBool`;
/// `#0106/hkbModifierList/modifiers/[1:3]` -> `Array<pointer> -> hkbModifier`.
/// `None`: it is a whole object, or not a path of the class table.
pub fn type_of_path(path: &str) -> Option<String> {
    let mut parts = path.split('/');
    parts.next()?; // the object's id
    let mut class = HK2010.find(parts.next()?);
    let mut last = None;
    for part in parts.filter(|part| !part.starts_with('[')) {
        let (_, field) = class?.field(part)?;
        class = field.class;
        last = Some(field);
    }
    let field = last?;
    Some(match field.class {
        Some(target) => format!("{} -> {}", type_label(field), target.name),
        None => type_label(field),
    })
}

/// The fields written in XML (not `SERIALIZE_IGNORED`), in order.
#[inline]
pub fn xml_fields(class: &str) -> impl Iterator<Item = &'static Field> {
    find_class(class).into_iter().flat_map(|class| class.fields).filter(|field| !field.ignored)
}

/// The array element at a position of an object's text, for "which index is this?" hovers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArrayElement<'a> {
    /// The array field, e.g. `eventNames`.
    pub field: &'a str,
    pub index: usize,
    /// The element count it declares (`numelements`).
    pub len: Option<usize>,
}

/// Which element of which array is at 0-based `line` / `column` (chars) of an object.
///
/// Havok XML writes an array as `<hkparam name=".." numelements="N">` and its elements as one of:
/// ```text
/// <hkparam name="children" numelements="3">
///     #0105 #0106         <- whitespace separated values, any number per line
///     #0107
/// </hkparam>
/// <hkparam name="eventNames" numelements="2">
///     <hkcstring>moveStart</hkcstring>       <- one per line
///     <hkcstring>moveStop</hkcstring>
/// </hkparam>
/// <hkparam name="eventInfos" numelements="1">
///     <hkobject>                             <- a block; any line inside it counts as this element
///         <hkparam name="flags">0</hkparam>
///     </hkobject>
/// </hkparam>
/// <hkparam name="translations" numelements="1">(0.0 0.0 0.0 0.0)</hkparam>   <- on one line
/// ```
/// e.g., on `#0106` above: `children`, index 1.
pub fn array_element(object: &str, line: usize, column: usize) -> Option<ArrayElement<'_>> {
    let split = Split::new(object);
    let (line, column) = split.place_of(line, column);
    let ArrayElement { field, index, len } = element_of_lines(split.text(), line, column)?;
    Some(ArrayElement { field: split.source_of(field), index, len })
}

/// [`array_element`] of a text with one tag on a line.
fn element_of_lines(object: &str, line: usize, column: usize) -> Option<ArrayElement<'_>> {
    /// An open tag around the current line. `count`: the elements seen so far (arrays only).
    enum Open<'a> {
        Object,
        Field { name: &'a str, len: Option<usize>, count: Option<usize> },
    }
    let mut stack: Vec<Open<'_>> = Vec::new();
    let token_at = |tokens: &[std::ops::Range<usize>]| tokens.iter().position(|t| t.start <= column && column <= t.end);

    // Only for the structure: the names come from `object`, which they borrow.
    let balanced = crate::open_kept_arrays(object);
    for (line_no, (text, balanced)) in object.lines().zip(balanced.lines()).enumerate().take(line.saturating_add(1)) {
        let here = line_no == line;
        let trimmed = balanced.trim();
        if trimmed.starts_with("<hkobject") {
            if let Some(Open::Field { count: Some(count), .. }) = stack.last_mut() {
                *count = count.saturating_add(1);
            }
            if !trimmed.ends_with("/>") {
                stack.push(Open::Object);
            }
        } else if trimmed.starts_with("</hkobject>") || trimmed.starts_with("</hkparam>") {
            stack.pop();
        } else if let Some(rest) = text.trim().strip_prefix("<hkparam") {
            let name = attribute(rest, "name").unwrap_or_default();
            let numelements = attribute(rest, "numelements");
            let len = numelements.and_then(|n| n.parse().ok());
            if let Some(start) = text.find('>').filter(|_| trimmed.contains("</hkparam>")) {
                // Everything on one line: `<hkparam name="x" numelements="2">#01 #02</hkparam>`.
                if here && numelements.is_some() {
                    let end = text.find("</hkparam>").unwrap_or(text.len());
                    let offset = text[..=start].chars().count();
                    let tokens = array_tokens(&text[start.saturating_add(1)..end]);
                    let tokens: Vec<_> = tokens
                        .into_iter()
                        .map(|t| t.start.saturating_add(offset)..t.end.saturating_add(offset))
                        .collect();
                    if let Some(index) = token_at(&tokens) {
                        return Some(ArrayElement { field: name, index, len });
                    }
                }
            } else if !trimmed.ends_with("/>") {
                stack.push(Open::Field { name, len, count: numelements.map(|_| 0) });
            }
        } else if !trimmed.starts_with("<!--")
            && let Some(Open::Field { name, len, count: Some(count) }) = stack.last_mut()
        {
            let tokens = array_tokens(text);
            if here {
                let index = count.saturating_add(token_at(&tokens)?);
                return Some(ArrayElement { field: name, index, len: *len });
            }
            *count = count.saturating_add(tokens.len());
        }

        if here {
            // Inside an `<hkobject>` element: the innermost array around it.
            let object_above = stack.iter().rposition(|open| matches!(open, Open::Object))?;
            return stack[..object_above].iter().rev().find_map(|open| match open {
                Open::Field { name, len, count: Some(count) } => {
                    Some(ArrayElement { field: name, index: count.saturating_sub(1), len: *len })
                }
                _ => None,
            });
        }
    }
    None
}

/// The elements in the text of an array line, as char ranges.
///
/// e.g., `  #01 #02` -> `2..5, 6..9`; `(1 2 3 4) (5 6 7 8)` -> two vectors;
/// a tag such as `<hkcstring>a b</hkcstring>` is one element.
fn array_tokens(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut tokens = Vec::new();
    let is_tag = text.trim_start().starts_with('<');
    let mut start = None;
    let mut in_parens = false;
    let mut chars = 0;
    for (i, c) in text.chars().enumerate() {
        chars = i.saturating_add(1);
        if c == '(' {
            in_parens = true;
        } else if c == ')' {
            in_parens = false;
        }
        if c.is_whitespace() && !in_parens && !(is_tag && start.is_some()) {
            if let Some(from) = start.take() {
                tokens.push(from..i);
            }
        } else if start.is_none() && !c.is_whitespace() {
            start = Some(i);
        }
    }
    if let Some(from) = start {
        tokens.push(from..chars);
    }
    tokens
}

/// The fields a new object has to write but does not (its own level only, not nested objects).
///
/// e.g., a `hkbEventProperty`-like class without `id` -> `["id"]`.
/// Havok's XML reader needs every field of a class, unlike Nemesis patches that only change some.
pub fn missing_fields(object: &str) -> Vec<&'static str> {
    let object = crate::tags::one_tag_per_line(object);
    let Some(class) = object.lines().next().and_then(|line| attribute(line, "class")) else { return Vec::new() };
    // `depth` = open tags below the top `<hkobject>`: only 0 is the object's own level.
    let mut depth = 0_usize;
    let mut written: Vec<&str> = Vec::new();
    for line in object.lines().skip(1) {
        let trimmed = line.trim();
        if trimmed.starts_with("</hkobject>") || trimmed.starts_with("</hkparam>") {
            depth = depth.saturating_sub(1);
        } else if trimmed.starts_with("<hkobject") {
            depth = depth.saturating_add(usize::from(!trimmed.ends_with("/>")));
        } else if let Some(rest) = trimmed.strip_prefix("<hkparam") {
            if depth == 0 {
                written.extend(attribute(rest, "name"));
            }
            depth = depth.saturating_add(usize::from(!trimmed.contains("</hkparam>") && !trimmed.ends_with("/>")));
        }
    }
    xml_fields(class).map(|field| field.name).filter(|name| !written.contains(name)).collect()
}

/// `<signature of the class>`, e.g. `hkbModifierList` -> `0xa4180ca1`.
#[inline]
pub fn class_signature(class: &str) -> Option<String> {
    find_class(class).map(signature_text)
}

pub(crate) fn signature_text(class: &Class) -> String {
    format!("{:#x}", class.signature)
}

/// The parents of `class`, nearest first. e.g., `hkbModifierList` -> `hkbModifier`, ...
pub fn class_parents(class: &str) -> Vec<&'static str> {
    let parent = |class: &&'static Class| class.parent;
    std::iter::successors(find_class(class).as_ref().and_then(parent), parent).map(|class| class.name).collect()
}

/// `line` (an `<hkobject .. class="x" ..>` tag) with the signature its class has. `None`: it has it
/// already, or the line has no known class.
///
/// e.g., `<hkobject name="#a" class="hkbModifierList" signature="0x0">`
/// -> `<hkobject name="#a" class="hkbModifierList" signature="0xa4180ca1">`
pub fn line_with_signature(line: &str) -> Option<String> {
    let class = class_to_sign(line)?;
    if let Some(current) = attribute(line, "signature") {
        let at = crate::offset_in(line, current);
        return Some(format!("{}{:#x}{}", &line[..at], class.signature, &line[at.saturating_add(current.len())..]));
    }
    let before = line[..line.rfind('>')?].trim_end_matches('/').trim_end();
    Some(format!("{before} signature=\"{:#x}\"{}", class.signature, &line[before.len()..]))
}

/// The class of an `<hkobject .. class="x" ..>` line that does not have its signature.
pub(crate) fn class_to_sign(line: &str) -> Option<&'static Class> {
    let rest = line.trim_start().strip_prefix("<hkobject")?;
    let class = find_class(attribute(rest, "class")?)?;
    // A number, not text: `0x95aca5d` is `0x095ACA5D`.
    let is_right = |signature: &str| u32::from_str_radix(signature.trim_start_matches("0x"), 16) == Ok(class.signature);
    let needs_it = attribute(rest, "signature").map_or_else(|| line.contains('>'), |current| !is_right(current));
    needs_it.then_some(class)
}

/// Is `class` `base` or one of its subclasses?
pub fn is_subclass(class: &str, base: &str) -> bool {
    find_class(class).zip(find_class(base)).is_some_and(|(class, base)| class.is_a(base))
}

/// The class (and its XML fields) of the innermost `<hkobject>` open at 0-based `line` of an
/// object text. A classless nested `<hkobject>` gets the class from its field's type.
pub fn field_context(object: &str, line: usize) -> Option<(&'static str, Vec<&'static Field>)> {
    let split = Split::new(object);
    let (line, _) = split.place_of(line, 0);
    let object = crate::open_kept_arrays(split.text());
    let mut objects: Vec<Option<&str>> = Vec::new();
    let mut fields: Vec<Option<&'static str>> = Vec::new();
    for text in object.lines().take(line) {
        walk_line(text, &mut objects, &mut fields);
    }
    let class = objects.last().copied().flatten()?;
    let class = find_class(class)?.name;
    Some((class, xml_fields(class).collect()))
}

/// The array of pointers that 0-based `line` of an object text is an element of, if any. A line of it
/// only has the pointers, so the line alone does not tell what they should be.
///
/// e.g. the line of `#0107` in `<hkparam name="modifiers" numelements="2">\n#0107\n#0108\n</hkparam>`
#[inline]
pub fn open_pointer_field(object: &str, line: usize) -> Option<&'static Field> {
    open_field(object, line).filter(|field| holds_pointers(field))
}

/// Does `field` hold pointers: itself, or as an array of them?
#[inline]
pub fn holds_pointers(field: &Field) -> bool {
    field.kind == Kind::Pointer
}

/// Is `field` an array of strings, whose elements are `<hkcstring>a</hkcstring>`?
#[inline]
pub const fn holds_strings(field: &Field) -> bool {
    is_list(field) && matches!(field.kind, Kind::String)
}

/// The field whose opening line is above 0-based `line`, and whose closing line is not, if any.
pub fn open_field(object: &str, line: usize) -> Option<&'static Field> {
    let split = Split::new(object);
    let (line, _) = split.place_of(line, 0);
    let object = crate::open_kept_arrays(split.text());
    let mut objects: Vec<Option<&str>> = Vec::new();
    let mut fields: Vec<Option<&'static str>> = Vec::new();
    let mut open: Vec<Option<&'static Field>> = Vec::new();
    for text in object.lines().take(line) {
        let trimmed = text.trim();
        if let Some(rest) = trimmed.strip_prefix("<hkparam") {
            if !trimmed.contains("</hkparam>") && !trimmed.ends_with("/>") {
                let name = attribute(rest, "name").unwrap_or_default();
                open.push(field_of(objects.last().copied().flatten(), name));
            }
        } else if trimmed.starts_with("</hkparam>") {
            open.pop();
        }
        walk_line(text, &mut objects, &mut fields);
    }
    open.last().copied().flatten()
}

/// Can a pointer of `field` point to an object of `class`? Any object, if it does not say.
#[inline]
pub fn pointer_accepts(field: &Field, class: &str) -> bool {
    field.class.is_none_or(|expected| find_class(class).is_some_and(|class| class.is_a(expected)))
}

/// Tracks the open objects (their classes) and fields (the class their nested objects have).
pub(crate) fn walk_line<'a>(text: &'a str, objects: &mut Vec<Option<&'a str>>, fields: &mut Vec<Option<&'static str>>) {
    let trimmed = text.trim();
    if let Some(rest) = trimmed.strip_prefix("<hkobject") {
        let class = attribute(rest, "class").or_else(|| fields.last().copied().flatten());
        objects.push(class);
        if trimmed.ends_with("/>") {
            objects.pop();
        }
    } else if trimmed.starts_with("</hkobject>") {
        objects.pop();
    } else if let Some(rest) = trimmed.strip_prefix("<hkparam") {
        if !trimmed.contains("</hkparam>") && !trimmed.ends_with("/>") {
            let field = field_of(objects.last().copied().flatten(), attribute(rest, "name").unwrap_or_default());
            // Only structs (inline objects) give their class to a nested `<hkobject>`.
            fields.push(field.and_then(nested_class).map(|class| class.name));
        }
    } else if trimmed.starts_with("</hkparam>") {
        fields.pop();
    }
}

pub(crate) fn field_of(class: Option<&str>, name: &str) -> Option<&'static Field> {
    HK2010.find(class?)?.field(name).map(|(_, field)| field)
}

/// `<hkparam name="..">default</hkparam>` for `field`; nested lines are indented for a field at
/// `depth` tabs. No leading indent, no trailing newline.
pub fn field_snippet(field: &Field, depth: usize) -> String {
    let mut out = String::new();
    field_skeleton(&mut out, depth, field, 0);
    out.trim_start_matches('\t').trim_end().to_string()
}

/// A new object `id` of `class`: every XML field at its default (`null`, `0`, `false`, the first
/// enum value, empty arrays, nested structs filled the same way), with the class signature.
pub fn skeleton(class: &str, id: &str) -> Option<String> {
    let signature = class_signature(class)?;
    let mut out = format!("\t\t<hkobject name=\"{id}\" class=\"{class}\" signature=\"{signature}\">\n");
    for field in xml_fields(class) {
        field_skeleton(&mut out, 3, field, 0);
    }
    out.push_str("\t\t</hkobject>\n");
    Some(out)
}

fn field_skeleton(out: &mut String, depth: usize, field: &Field, nesting: usize) {
    let (indent, name) = ("\t".repeat(depth), field.name);
    if is_list(field) {
        let _ = writeln!(out, "{indent}<hkparam name=\"{name}\" numelements=\"0\"></hkparam>");
        return;
    }
    // An inline struct (e.g. `hkbEventProperty`): its fields, a few levels deep at most.
    if let Some(class) = nested_class(field).filter(|_| nesting < 4) {
        let _ = writeln!(out, "{indent}<hkparam name=\"{name}\">");
        let _ = writeln!(out, "{indent}\t<hkobject>");
        for nested in xml_fields(class.name) {
            field_skeleton(out, depth.saturating_add(2), nested, nesting.saturating_add(1));
        }
        let _ = writeln!(out, "{indent}\t</hkobject>");
        let _ = writeln!(out, "{indent}</hkparam>");
        return;
    }
    let value = default_value(field);
    let _ = writeln!(out, "{indent}<hkparam name=\"{name}\">{value}</hkparam>");
}

/// XML default of a scalar field.
fn default_value(field: &Field) -> &'static str {
    const ZERO4: &str = "(0.000000 0.000000 0.000000 0.000000)";
    if let Some(EnumRef::Enum(names)) = field.names {
        return names.items.first().map_or("0", |(name, _)| name);
    }
    match field.kind {
        Kind::Pointer => "null",
        Kind::Bool => "false",
        Kind::F32 | Kind::Half => "0.000000",
        Kind::Vector4 | Kind::Quaternion => ZERO4,
        Kind::Matrix3 | Kind::Rotation | Kind::QsTransform => {
            "(0.000000 0.000000 0.000000 0.000000)(0.000000 0.000000 0.000000 0.000000)(0.000000 0.000000 0.000000 0.000000)"
        }
        Kind::Matrix4 | Kind::Transform => {
            "(0.000000 0.000000 0.000000 0.000000)(0.000000 0.000000 0.000000 0.000000)(0.000000 0.000000 0.000000 0.000000)(0.000000 0.000000 0.000000 0.000000)"
        }
        Kind::String | Kind::Variant => "",
        // integers, flags (`0` = none), char
        _ => "0",
    }
}

/// A pointer to an object of the wrong class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerProblem {
    /// 0-based line in the checked text.
    pub line: usize,
    pub message: String,
}

/// The mod a pointer's object is from, if it is a new object of a mod and not `own_code`'s.
///
/// e.g. `#amco$17` with `upatch` -> `amco`; `#upatch$0` with `upatch`, or `#0106` -> `None`.
pub(crate) fn other_mod_of_pointer<'a>(pointer: &'a str, own_code: &str) -> Option<&'a str> {
    let (code, _) = pointer.strip_prefix('#')?.split_once('$')?;
    (!code.eq_ignore_ascii_case(own_code)).then_some(code)
}

/// Checks every pointer of an object: it is one, the target exists and has the field's class.
///
/// `class_of` returns a target's class; it must be the field's pointer class or a subclass, e.g.
/// `variableBindingSet` -> `hkbVariableBindingSet`. Nemesis variables (`$...$`) are not checked.
///
/// A pointer is `null` or an object. The parser reads any text as one, so what is neither has to be found
/// here: `<hkparam name="generator"></hkparam>`, `<hkparam name="generator">000</hkparam>`.
///
/// A new object of another mod (`#amco$17`) must be known too, by referencing that mod: `class_of`
/// answers for those. If it is not, the message says so. `own_code`: this mod's.
pub fn check_pointers<'c>(
    object: &str,
    own_code: &str,
    class_of: &dyn Fn(&str) -> Option<&'c str>,
) -> Vec<PointerProblem> {
    let split = Split::new(object);
    let object = crate::open_kept_arrays(split.text());
    let mut problems = Vec::new();
    let mut objects: Vec<Option<&str>> = Vec::new();
    let mut fields: Vec<Option<&'static str>> = Vec::new();
    // The pointer class of the open array field (pointers on their own lines).
    let mut open_pointer_field: Vec<Option<&'static Field>> = Vec::new();

    for (line_no, text) in object.lines().enumerate() {
        let trimmed = text.trim();
        let mut check = |pointers: &str, field: &Field| {
            let found = pointers.split_whitespace().filter_map(|p| pointer_problem(p, field, own_code, class_of));
            problems.extend(found.map(|message| PointerProblem { line: split.source_line(line_no), message }));
        };

        if let Some(rest) = trimmed.strip_prefix("<hkparam") {
            let field = field_of(objects.last().copied().flatten(), attribute(rest, "name").unwrap_or_default())
                .filter(|field| holds_pointers(field));
            let is_closed = trimmed.contains("</hkparam>");
            // `<hkparam name="x">#0001</hkparam>`
            if let Some(field) = field
                && let Some((_, value)) = rest.split_once('>')
            {
                let value = value.split("</hkparam>").next().unwrap_or_default().trim();
                // An empty array has no pointers. An empty field lacks its one.
                if value.is_empty() && is_closed && !is_list(field) {
                    let message = not_a_pointer(value, field);
                    problems.push(PointerProblem { line: split.source_line(line_no), message });
                } else if !value.starts_with('<') {
                    check(value, field);
                }
            }
            if !is_closed && !trimmed.ends_with("/>") {
                open_pointer_field.push(field);
            }
        } else if trimmed.starts_with("</hkparam>") {
            open_pointer_field.pop();
        } else if !trimmed.starts_with('<')
            && let Some(Some(field)) = open_pointer_field.last()
        {
            check(trimmed, field);
        }
        walk_line(text, &mut objects, &mut fields);
    }
    problems
}

/// What is wrong with one pointer of `field`, if anything. See [`check_pointers`].
fn pointer_problem<'c>(
    pointer: &str,
    field: &Field,
    own_code: &str,
    class_of: &dyn Fn(&str) -> Option<&'c str>,
) -> Option<String> {
    if pointer == "null" || pointer.starts_with('$') {
        return None;
    }
    if !pointer.starts_with('#') {
        return Some(not_a_pointer(pointer, field));
    }
    let expected = field.class?;
    let Some(actual) = class_of(pointer) else {
        return Some(match other_mod_of_pointer(pointer, own_code) {
            Some(code) => format!("`{pointer}` is an object of the mod `{code}`, which is not referenced."),
            None => format!("`{pointer}` does not exist."),
        });
    };
    (!pointer_accepts(field, actual))
        .then(|| format!("`{}` expects `{}`, but `{pointer}` is `{actual}`.", field.name, expected.name))
}

fn not_a_pointer(value: &str, field: &Field) -> String {
    let name = field.name;
    if value.is_empty() {
        format!("`{name}` is empty: expected an object (`#0106`) or `null`.")
    } else {
        format!("`{value}` is not a pointer: `{name}` expects an object (`#0106`) or `null`.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The completion of a line of an array has to know the array.
    #[test]
    fn an_array_of_strings_is_known_by_its_open_field() {
        let object = "\t\t<hkobject name=\"#0106\" class=\"hkbCharacterStringData\" signature=\"0x655b42bc\">\n\t\t\t<hkparam name=\"characterPropertyNames\" numelements=\"0\">\n\t\t\t\t\n\t\t\t</hkparam>\n\t\t\t<hkparam name=\"name\">a</hkparam>\n\t\t</hkobject>\n";
        let field = open_field(object, 2).unwrap();
        assert_eq!(field.name, "characterPropertyNames");
        assert!(holds_strings(field));
        assert!(open_field(object, 4).is_none(), "closed");
    }

    /// The line of the template stays, and the elements follow it.
    #[test]
    fn a_kept_line_is_open_for_its_elements() {
        let object = "\t\t<hkobject name=\"#0106\" class=\"hkbCharacterStringData\" signature=\"0x655b42bc\">\n\t\t\t<hkparam name=\"characterPropertyNames\" numelements=\"0\"></hkparam>\n\t\t\t\t<hkcstring>Hi</hkcstring>\n\t\t\t\t<\n\t\t\t</hkparam>\n\t\t\t<hkparam name=\"name\">a</hkparam>\n\t\t</hkobject>\n";
        assert!(holds_strings(open_field(object, 3).unwrap()), "where the next one goes");
        assert!(open_field(object, 5).is_none(), "closed");
        assert_eq!(field_context(object, 5).unwrap().0, "hkbCharacterStringData");

        let element = array_element(object, 2, 8).unwrap();
        assert_eq!((element.field, element.index), ("characterPropertyNames", 0));
    }

    #[test]
    fn a_line_of_an_array_of_pointers_knows_what_it_points_to() {
        let object = "\t\t<hkobject name=\"#0106\" class=\"hkbModifierList\" signature=\"0xa4180ca1\">\n\t\t\t<hkparam name=\"variableBindingSet\">null</hkparam>\n\t\t\t<hkparam name=\"modifiers\" numelements=\"2\">\n\t\t\t\t#0107\n\t\t\t\t#0108\n\t\t\t</hkparam>\n\t\t\t<hkparam name=\"enable\">true</hkparam>\n\t\t</hkobject>\n";
        let at = |line| open_pointer_field(object, line).map(|field| field.name);
        assert_eq!(at(1), None, "no field is open");
        assert_eq!(at(2), None, "a field on one line");
        assert_eq!(at(3), Some("modifiers"));
        assert_eq!(at(4), Some("modifiers"));
        assert_eq!(at(5), Some("modifiers"), "the line that closes it");
        assert_eq!(at(6), None);

        let field = open_pointer_field(object, 3).unwrap();
        assert!(pointer_accepts(field, "hkbModifierList"), "a modifier itself");
        assert!(pointer_accepts(field, "hkbModifier"));
        assert!(!pointer_accepts(field, "hkbClipGenerator"), "out of the inheritance");
    }

    #[test]
    fn a_new_object_of_another_mod_needs_a_reference() {
        assert_eq!(other_mod_of_pointer("#amco$17", "upatch"), Some("amco"));
        assert_eq!(other_mod_of_pointer("#upatch$0", "UPatch"), None);
        assert_eq!(other_mod_of_pointer("#0106", "upatch"), None);

        let object = "<hkobject name=\"#1\" class=\"hkbStateMachineStateInfo\" signature=\"0xed7f9d0\">\n<hkparam name=\"generator\">{}</hkparam>\n</hkobject>\n";
        let nothing = |_: &str| None;
        let message =
            |pointer: &str| check_pointers(&object.replace("{}", pointer), "upatch", &nothing)[0].message.clone();
        assert!(message("#amco$17").contains("not referenced"), "says what to do");
        assert!(message("#upatch$0").contains("does not exist"));
        assert!(message("#0106").contains("does not exist"));

        // Referenced: it is known, and its class is checked like any other's.
        let referenced = |_: &str| Some("hkbClipGenerator");
        assert!(check_pointers(&object.replace("{}", "#amco$17"), "upatch", &referenced).is_empty());
        let wrong = |_: &str| Some("hkbVariableBindingSet");
        assert_eq!(check_pointers(&object.replace("{}", "#amco$17"), "upatch", &wrong).len(), 1);
    }

    #[test]
    fn the_type_of_a_path_follows_the_class_table() {
        assert_eq!(type_of_path("#0106/hkbModifierList/enable").as_deref(), Some("hkBool"));
        assert_eq!(
            type_of_path("#0106/hkbModifierList/modifiers/[1:3]").as_deref(),
            Some("Array<pointer> -> hkbModifier")
        );
        assert_eq!(type_of_path("#m$0"), None, "a whole object");
        assert_eq!(type_of_path("#0106/hkbModifierList/nothing"), None);
        // Animation data has no classes.
        assert_eq!(type_of_path("DefaultMale~1/Idle~348/play_back_speed"), None);
    }

    #[test]
    fn finds_array_elements() {
        let object = "<hkobject name=\"#1\" class=\"x\">\n<hkparam name=\"a\" numelements=\"3\">\n\t#01 #02\n\t#03\n</hkparam>\n<hkparam name=\"b\" numelements=\"2\">\n<hkobject>\n<hkparam name=\"flags\">0</hkparam>\n</hkobject>\n<hkobject>\n<hkparam name=\"flags\">1</hkparam>\n</hkobject>\n</hkparam>\n<hkparam name=\"c\" numelements=\"2\">(1 2) (3 4)</hkparam>\n<hkparam name=\"d\">1</hkparam>\n</hkobject>\n";
        let element = |line, column| array_element(object, line, column).map(|e| (e.field, e.index));
        assert_eq!(element(2, 1), Some(("a", 0)));
        assert_eq!(element(2, 5), Some(("a", 1)));
        assert_eq!(element(3, 2), Some(("a", 2)));
        assert_eq!(element(7, 3), Some(("b", 0)));
        assert_eq!(element(10, 3), Some(("b", 1)));
        // `<hkparam name="c" numelements="2">` is 34 chars.
        assert_eq!(element(13, 36), Some(("c", 0)));
        assert_eq!(element(13, 40), Some(("c", 1)));
        assert_eq!(element(14, 2), None);
    }

    #[test]
    fn skeleton_has_no_missing_fields_and_passes_the_parser() {
        let text = skeleton("hkbClipGenerator", "#mymod$0").unwrap();
        assert_eq!(missing_fields(&text), Vec::<&str>::new());
        crate::validate(&text).unwrap();

        let without = text.lines().filter(|l| !l.contains("\"mode\"")).collect::<Vec<_>>().join("\n");
        assert_eq!(missing_fields(&without), ["mode"]);
    }

    const OBJECT: &str = "\t\t<hkobject name=\"#0106\" class=\"hkbModifierList\" signature=\"0xa4180ca1\">
\t\t\t<hkparam name=\"variableBindingSet\">#0001</hkparam>
\t\t\t<hkparam name=\"modifiers\" numelements=\"2\">
\t\t\t\t#0105 #0002
\t\t\t</hkparam>
\t\t</hkobject>
";

    #[test]
    fn context_and_skeleton() {
        let (class, fields) = field_context(OBJECT, 1).unwrap();
        assert_eq!(class, "hkbModifierList");
        assert!(fields.iter().all(|f| !f.ignored));
        let enable = fields.iter().find(|f| f.name == "enable").unwrap();
        assert_eq!(field_snippet(enable, 3), "<hkparam name=\"enable\">false</hkparam>");

        let new = skeleton("hkbModifierList", "#mymod$0").unwrap();
        assert!(new.contains("signature=\"0xa4180ca1\""));
        assert!(!new.contains("referenceCount"));
        crate::validate(&new).unwrap();
        assert!(crate::check_fields(&new).is_empty(), "{new}");
    }

    #[test]
    fn pointer_classes() {
        assert!(is_subclass("hkbClipGenerator", "hkbGenerator"));
        let class_of = |id: &str| match id {
            "#0001" => Some("hkbClipGenerator"), // not a binding set
            "#0105" => Some("hkbEvaluateExpressionModifier"),
            _ => None,
        };
        let problems = check_pointers(OBJECT, "m", &class_of);
        let lines: Vec<_> = problems.iter().map(|p| p.line).collect();
        assert_eq!(lines, [1, 3], "{problems:?}"); // wrong class, `#0002` missing
    }

    /// Its numbers are on lines of their own. The fields after it are still the object's.
    #[test]
    fn a_value_of_several_lines_is_no_missing_field() {
        let object = skeleton("hkbTwistModifier", "#m$0").unwrap();
        let lines = object.replace("(0.000000 0.000000 0.000000 0.000000)", "\n0.0\n0.0\n1.0\n0.0\n");
        assert_ne!(object, lines);
        assert_eq!(missing_fields(&lines), <[&str; 0]>::default());
        assert_eq!(missing_fields(&lines.replace("isAdditive", "x")), ["isAdditive"]);
    }

    /// The parser takes any text for a pointer.
    #[test]
    fn what_is_no_pointer_is_a_problem() {
        let object = |single: &str, element: &str| {
            format!(
                "\t\t<hkobject name=\"#1\" class=\"hkbModifierList\" signature=\"0xa4180ca1\">\n\
                 \t\t\t<hkparam name=\"variableBindingSet\">{single}</hkparam>\n\
                 \t\t\t<hkparam name=\"modifiers\" numelements=\"1\">\n\t\t\t\t{element}\n\t\t\t</hkparam>\n\
                 \t\t</hkobject>\n"
            )
        };
        let class_of = |id: &str| (id == "#0105").then_some("hkbEvaluateExpressionModifier");
        let lines = |text: &str| check_pointers(text, "m", &class_of).iter().map(|p| p.line).collect::<Vec<_>>();

        assert_eq!(lines(&object("null", "#0105")), []);
        assert_eq!(lines(&object("null", "")), [], "an empty array");
        assert_eq!(lines(&object("null", "<!-- a -->")), []);
        assert_eq!(lines(&object("", "#0105")), [1]);
        assert_eq!(lines(&object("000", "#0105")), [1]);
        assert_eq!(lines(&object("0105", "#0105")), [1], "without its `#`");
        assert_eq!(lines(&object("null", "000")), [3]);
        assert_eq!(lines(&object("null", "#0105 000")), [3]);

        let joined = object("null", "000").replace('\n', " ");
        assert_eq!(lines(&joined), [0]);
    }

    /// The help of the editor for what is typed on one line.
    #[test]
    fn joined_tags_are_read_as_if_on_their_lines() {
        let joined = "<hkobject name=\"#1\" class=\"hkbBehaviorGraphData\">\n\
                      <hkparam name=\"variableInfos\" numelements=\"3\"><hkobject>\n\
                      </hkobject> <hkobject>\n\n</hkobject> </hkparam>\n</hkobject>\n";
        assert_eq!(field_context(joined, 3).map(|(class, _)| class), Some("hkbVariableInfo"));
        assert_eq!(open_field(joined, 3).map(|field| field.name), Some("variableInfos"));
        assert_eq!(array_element(joined, 1, 46), Some(ArrayElement { field: "variableInfos", index: 0, len: Some(3) }));
        assert_eq!(array_element(joined, 2, 14), Some(ArrayElement { field: "variableInfos", index: 1, len: Some(3) }));
    }
}
