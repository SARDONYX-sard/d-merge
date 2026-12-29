//! Reads the patches of Nemesis: an object of the template, with changed blocks marked by comments.
//!
//! ```xml
//! <hkobject name="#0106" class="hkbStateMachine" signature="0x816c1dcb">
//! <!-- MOD_CODE ~mymod~ OPEN -->
//!     <hkparam name="startStateId">3</hkparam>        new
//! <!-- ORIGINAL -->
//!     <hkparam name="startStateId">0</hkparam>        old: only its elements are counted
//! <!-- CLOSE -->
//!     <hkparam name="states" numelements="1">
//!         #0107
//! <!-- MOD_CODE ~mymod~ OPEN -->
//!         #mymod$1
//! <!-- CLOSE -->
//!     </hkparam>
//! </hkobject>
//! ```
//! Without `ORIGINAL` the block only adds. With nothing before it, the block only removes.
//!
//! # `CONDITION` is an error
//! `<!-- CONDITION START ^o^ -->` ... `<!-- CONDITION -->` ... `<!-- CONDITION END -->` is of another syntax, which
//! looks the same: that of `Nemesis_Engine/behavior templates`, from which Nemesis makes the behaviors of an
//! animation list. `^o^` asks if a line of the list has the option `-o`. A patch in `Nemesis_Engine/mod` belongs to
//! no such line, and Nemesis does not evaluate it there. Skipping the comments would take the lines of all cases.
//!
//! # Kept from the real mods
//! - The elements of an array that is empty in the template can come after its line. See
//!   [`Reader::elements_after_empty_array`].
//! - `BSRagdollContactListenerModifier` has two fields that some mods write with other names.
//! - Integers can be written as their bits. See [`Limits::Bits`].
use core::ops::Range;
use std::borrow::Cow;

use array_patch::ArrayEdit;
use hkx::{
    Object, ReadError, Value, parse_names,
    schema::{Class, EnumRef, Field, HK2010, Kind, Shape},
    xml::{
        math_rows,
        values::{Dialect, Limits, ValueReader, parse_integer},
    },
};
use stdx::{
    failure::{Failure, Result, error_at},
    xml::{entity::decode, scan::Scanner},
};

use crate::{Edit, Place};

const NOT_WHOLE: &str =
    "a changed block must have whole fields, elements or numbers. This one starts or ends inside of a tag";
const CONDITION: &str = "`CONDITION` has no meaning in a patch: it tests the options of an animation list, in Nemesis' `behavior templates`. \
     Keep only the lines you want, and remove the `CONDITION` comments";
const NO_CLOSE: &str = "the changed block has no `<!-- CLOSE -->`";

/// What a Nemesis patch file does.
#[derive(Debug, Clone, PartialEq)]
pub struct NemesisPatch<'a> {
    /// The object of the file. e.g. `#0106`, `#mymod$1`
    pub object: Cow<'a, str>,
    pub class: &'static Class,
    /// In the order of the file. There can be several for one array.
    pub edits: Vec<(Place<'a>, Edit<'a>)>,
}

/// Reads one patch file, e.g. `Nemesis_Engine/mod/mymod/0_master/#0106.txt`.
///
/// # Errors
/// This is not a patch, or a value does not fit in its field. The error shows the line.
pub fn parse_nemesis(text: &str) -> std::result::Result<NemesisPatch<'_>, ReadError> {
    let mut reader = Reader {
        values: ValueReader { scanner: Scanner::new(text), dialect: Nemesis },
        text,
        block: None,
        place: Place::object(Cow::Borrowed("")),
        edits: Vec::new(),
    };
    match no_condition(text).and_then(|()| reader.object()) {
        Ok((object, class)) => Ok(NemesisPatch { object, class, edits: reader.edits }),
        Err(failure) => Err(ReadError::new(failure, text)),
    }
}

/// Is `content` (what is in the `<hkparam>` of `field`) a value of `field`?
///
/// [`parse_nemesis`] stops at the first mistake of a file. This tells about one value, so that a caller can go
/// on with the next.
///
/// # Errors
/// The byte in `content` the mistake is at, and what it is. e.g. `tru` of a `hkBool` -> `(0, expected `true` or ...)`
pub fn check_value(field: &'static Field, content: &str) -> std::result::Result<(), (usize, String)> {
    let text = [content, "</hkparam>"].concat();
    let mut values = ValueReader { scanner: Scanner::new(&text), dialect: Nemesis };
    values.field(field).map(drop).map_err(|failure| (failure.position.min(content.len()), failure.message))
}

struct Nemesis;

impl<'a> Dialect<'a> for Nemesis {
    fn pointer(&mut self, name: &'a str) -> Value<'a> {
        Value::Named(Cow::Borrowed(name))
    }

    fn field(&self, class: &'static Class, name: &str) -> std::result::Result<Option<(usize, &'static Field)>, String> {
        let found = class.field(name).or_else(|| match (class.name, name) {
            // e.g. `Elden Counter`
            ("BSRagdollContactListenerModifier", "event") => class.field("contactEvent"),
            ("BSRagdollContactListenerModifier", "anotherBoneIndex") => class.field("bones"),
            _ => None,
        });
        if found.is_some() {
            return Ok(found);
        }
        let expected: Vec<&str> = class.fields.iter().filter(|field| !field.ignored).map(|field| field.name).collect();
        Err(format!("`{}` has no field `{name}`. Expected one of `{}`", class.name, expected.join("`, `")))
    }

    fn integer(&self, kind: Kind, word: &str) -> std::result::Result<Value<'a>, String> {
        parse_integer(kind, word, Limits::Bits)
    }
}

/// A comment that starts or ends a block.
enum Mark<'a> {
    Open(Block<'a>),
    /// `ORIGINAL` or `CLOSE`. The scanner is after `CLOSE`: what the template has is skipped.
    End,
}

/// A changed block.
#[derive(Debug, Clone, Copy)]
struct Block<'a> {
    /// Of its `MOD_CODE` comment.
    start: usize,
    /// Where `ORIGINAL` or `CLOSE` starts.
    new_end: usize,
    /// What the template has here. `None`: there is no `ORIGINAL`.
    original: Option<&'a str>,
}

struct Reader<'a> {
    values: ValueReader<'a, Nemesis>,
    text: &'a str,
    /// The block that is open. Its new part is being read.
    block: Option<Block<'a>>,
    /// Where the scanner is.
    place: Place<'a>,
    edits: Vec<(Place<'a>, Edit<'a>)>,
}

impl<'a> Reader<'a> {
    fn object(&mut self) -> Result<(Cow<'a, str>, &'static Class)> {
        if self.values.scanner.rest().trim_start().starts_with("<?xml") {
            self.values.scanner.seek("?>");
            self.values.scanner.advance(2);
        }
        let tag = self.values.scanner.start("hkobject")?;
        let (name, _) = tag.required("name")?;
        let (class_name, position) = tag.required("class")?;
        let Some(class) = HK2010.find(&class_name) else {
            return error_at(position, format!("unknown class `{class_name}`"));
        };
        let name = match name {
            Cow::Borrowed(name) => Cow::Borrowed(name.trim()),
            Cow::Owned(name) => Cow::Owned(name.trim().to_owned()),
        };
        let is_in_template =
            name.strip_prefix('#').is_some_and(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()));

        let result = if tag.is_empty {
            Ok(())
        } else if is_in_template {
            self.place = Place::inside(name.clone(), class);
            self.fields(class)
        } else {
            self.new_object(name.clone(), class)
        };
        match result {
            Ok(()) => Ok((name, class)),
            Err(mut failure) => {
                let place = failure.place.get_or_insert_default();
                place.object = name.into_owned();
                place.class = class.name;
                Err(failure)
            }
        }
    }

    /// An object of the mod itself, e.g. `#mymod$1`. All of it is new, so it has no blocks.
    fn new_object(&mut self, name: Cow<'a, str>, class: &'static Class) -> Result<()> {
        let start = self.values.scanner.position();
        if let Some((mark, _)) = next_mark(self.text, start) {
            return error_at(mark.start, format!("`{name}` is not in the template, so there is nothing to change"));
        }
        let fields = self.values.fields(class)?;
        self.edits.push((Place::object(name), Edit::Object(Object { class, fields })));
        Ok(())
    }

    /// Reads up to `</hkobject>`.
    fn fields(&mut self, class: &'static Class) -> Result<()> {
        loop {
            self.marks()?;
            if self.values.scanner.is_end("hkobject") {
                return match self.block {
                    Some(block) => error_at(block.start, NOT_WHOLE),
                    None => self.values.scanner.end("hkobject"),
                };
            }
            if !self.values.scanner.is_start("hkparam") {
                return self.values.scanner.error("expected `<hkparam>` or `</hkobject>`");
            }
            self.field(class)?;
        }
    }

    fn field(&mut self, class: &'static Class) -> Result<()> {
        let tag = self.values.scanner.start("hkparam")?;
        let (name, position) = tag.required("name")?;
        let (index, field) = match self.values.dialect.field(class, &name) {
            Ok(Some(found)) => found,
            Ok(None) => return self.values.scanner.skip_content("hkparam"),
            Err(message) => return error_at(position, message),
        };
        if tag.is_empty {
            return Ok(());
        }
        if field.ignored {
            return self.values.scanner.skip_content("hkparam");
        }
        // Only the start tag was changed, because of its `numelements`.
        if let Some(block) = self.block
            && self.text.get(self.values.scanner.position()..block.new_end).is_some_and(|rest| rest.trim().is_empty())
        {
            self.marks()?;
        }

        self.place.enter_field(index);
        let result = match self.block {
            Some(block) => self.new_field(field, &name, block),
            None => self.known_field(field),
        };
        self.place.leave();
        result.map_err(|failure| failure.in_field(field.name))
    }

    /// A field that is new as a whole.
    fn new_field(&mut self, field: &'static Field, name: &str, block: Block<'a>) -> Result<()> {
        let value = self.values.field(field)?;
        self.check_inside(block)?;
        // Of an array that is empty in the template, all elements are added: several mods can do that.
        let was_empty = field.shape != Shape::One && block.original.is_some_and(|old| has_empty_field(old, name));
        self.push(match was_empty {
            true => pushed(field, value),
            false => Edit::Value(value),
        });
        Ok(())
    }

    /// A field that is in the template. Something in it can be new.
    fn known_field(&mut self, field: &'static Field) -> Result<()> {
        let count = match field.shape {
            Shape::One => {
                self.known_value(field)?;
                None
            }
            _ => Some(self.array(field)?),
        };
        self.values.scanner.end("hkparam")?;
        match count {
            Some(0) => self.elements_after_empty_array(field),
            _ => Ok(()),
        }
    }

    /// One value that is in the template: a field, or an element of an array.
    fn known_value(&mut self, field: &'static Field) -> Result<()> {
        if let (Kind::Struct, Some(class)) = (field.kind, field.class) {
            return match self.values.scanner.start("hkobject")?.is_empty {
                true => Ok(()),
                false => self.fields(class),
            };
        }
        if let Some(rows) = math_rows(field.kind) {
            return self.numbers(rows);
        }
        if let Some(Mark::Open(block)) = self.mark()? {
            let value = self.new_text(field, block)?;
            self.push(Edit::Value(value));
            return self.end_of(block);
        }
        if field.shape == Shape::One {
            // The value stays as it is, so only its end is needed.
            return match self.values.scanner.seek("</") {
                true => Ok(()),
                false => self.values.scanner.error("the text has no end tag"),
            };
        }
        self.values.array_element(field).map(drop)
    }

    /// The new part of a block that is only the text of a value.
    fn new_text(&mut self, field: &'static Field, block: Block<'a>) -> Result<Value<'a>> {
        let position = self.values.scanner.position();
        let text = self.text.get(position..block.new_end).unwrap_or_default().trim();
        let is_id = text.starts_with('$');
        let value = match (field.kind, field.names) {
            (Kind::String, _) => Ok(Value::String(Some(decode(text)))),
            (kind, Some(names)) if !is_id => names_to_value(kind, names, text, position),
            _ => self.values.array_element(field),
        };
        self.values.scanner.advance(block.new_end.saturating_sub(self.values.scanner.position()));
        value
    }

    /// The numbers of a math type. Each can be changed on its own.
    fn numbers(&mut self, rows: &[usize]) -> Result<()> {
        for (row, len) in rows.iter().enumerate() {
            self.marks()?;
            self.values.scanner.eat("(");
            for column in 0..*len {
                self.marks()?;
                if self.values.scanner.eat(",") {
                    self.marks()?;
                }
                let number = self.values.real()?;
                if let Some(block) = self.block {
                    self.check_inside(block)?;
                    self.place.enter_number(row.saturating_mul(4).saturating_add(column));
                    self.push(Edit::Value(Value::F32(number)));
                    self.place.leave();
                }
            }
            self.block_end()?;
            self.values.scanner.eat(")");
        }
        self.block_end()
    }

    /// Passes the end of the block that is open, if it is next. A block that starts here is not of the math
    /// type any more.
    fn block_end(&mut self) -> Result<()> {
        if self.block.is_some() {
            return self.marks();
        }
        self.values.scanner.skip_space_only();
        Ok(())
    }

    /// Reads up to `</hkparam>`. Returns how many elements the template has.
    fn array(&mut self, field: &'static Field) -> Result<usize> {
        // Indexes are those of the template: what a mod adds does not count.
        let mut index = 0_usize;
        loop {
            let position = self.values.scanner.position();
            match self.mark()? {
                Some(Mark::Open(block)) => {
                    index = self.elements(field, block, index)?;
                    continue;
                }
                Some(Mark::End) => continue,
                None => {}
            }
            if self.values.scanner.rest().starts_with("</") {
                return Ok(index);
            }
            self.place.enter_index(index);
            let result = self.known_value(field);
            self.place.leave();
            result.map_err(|failure| failure.in_index(index))?;
            if self.values.scanner.position() == position {
                return self.values.scanner.error(format!("expected {}", field.kind));
            }
            index = index.saturating_add(1);
        }
    }

    /// The elements of a block, which starts at `start` in the array of the template. Returns where the array
    /// goes on after it.
    fn elements(&mut self, field: &'static Field, block: Block<'a>, start: usize) -> Result<usize> {
        let mut values = Vec::new();
        while self.is_before_end(block) {
            let value = self.values.array_element(field).map_err(|failure| failure.in_index(values.len()))?;
            values.push(value);
            self.check_inside(block)?;
        }
        self.end_of(block)?;

        let count = block.original.map_or(0, |old| count_elements(old, field));
        let end = start.saturating_add(count);
        if count > 0 && values.is_empty() {
            self.push(Edit::Array(ArrayEdit::Remove { range: start..end }));
            return Ok(end);
        }
        let added = match values.len() > count {
            true => values.split_off(count),
            false => Vec::new(),
        };
        if count > 0 {
            self.push(Edit::Array(ArrayEdit::Replace { range: start..end, values }));
        }
        if !added.is_empty() {
            self.values.scanner.skip_space_only();
            // The array can be longer than the mod knew, so its end is not an index.
            let is_last = self.values.scanner.rest().starts_with("</");
            self.push(Edit::Array(match is_last {
                true => ArrayEdit::Push { values: added },
                false => ArrayEdit::Insert { at: end, values: added },
            }));
        }
        Ok(end)
    }

    /// Reads the elements that a mod adds after the line of an empty array, if it does. This is not XML, but
    /// Nemesis writes it, because an empty array is one line and its patches are made of whole lines.
    ///
    /// ```xml
    /// <hkparam name="boneWeights" numelements="0"></hkparam>
    /// <!-- MOD_CODE ~colisc~ OPEN -->
    ///     1.0 1.0
    /// </hkparam>
    /// <!-- CLOSE -->
    /// ```
    /// What tells is the `</hkparam>` that nothing opened. Usually the next block is just the next field.
    fn elements_after_empty_array(&mut self, field: &'static Field) -> Result<()> {
        let Some((Marker::Open, comment)) = marker_here(self.text, self.values.scanner.position()) else {
            return Ok(());
        };
        let block = self.block_after(&comment)?;
        let new = self.text.get(comment.end..block.new_end).unwrap_or_default();
        let ends_the_array = new.matches("</hkparam").count() > new.matches("<hkparam").count();
        if !ends_the_array {
            return Ok(());
        }
        self.values.scanner.advance(comment.end.saturating_sub(self.values.scanner.position()));
        let value = self.values.field(field)?;
        self.check_inside(block)?;
        self.push(pushed(field, value));
        self.end_of(block)
    }

    fn push(&mut self, edit: Edit<'a>) {
        self.edits.push((self.place.clone(), edit));
    }

    /// Skips spaces and other comments, and passes one mark if it is next.
    fn mark(&mut self) -> Result<Option<Mark<'a>>> {
        let scanner = &mut self.values.scanner;
        let Some((marker, comment)) = marker_here(self.text, scanner.position()) else {
            // Other comments are skipped.
            scanner.skip_space()?;
            return Ok(None);
        };
        scanner.advance(comment.end.saturating_sub(scanner.position()));
        match marker {
            Marker::Open => match self.block {
                Some(_) => error_at(comment.start, "a changed block starts inside another one"),
                None => Ok(Some(Mark::Open(self.block_after(&comment)?))),
            },
            Marker::Original => {
                self.skip_original(comment.start)?;
                Ok(Some(Mark::End))
            }
            Marker::Close => Ok(Some(Mark::End)),
        }
    }

    /// Passes all marks that are next, and keeps the block that is open then.
    fn marks(&mut self) -> Result<()> {
        while let Some(mark) = self.mark()? {
            self.block = match mark {
                Mark::Open(block) => Some(block),
                Mark::End => None,
            };
        }
        Ok(())
    }

    fn skip_original(&mut self, start: usize) -> Result<()> {
        let position = self.values.scanner.position();
        match next_mark(self.text, position) {
            Some((comment, Marker::Close)) => {
                self.values.scanner.advance(comment.end.saturating_sub(position));
                Ok(())
            }
            _ => error_at(start, NO_CLOSE),
        }
    }

    /// The block that the `MOD_CODE` comment at `open` starts.
    fn block_after(&self, open: &Range<usize>) -> Result<Block<'a>> {
        let Some((first, marker)) = next_mark(self.text, open.end) else {
            return error_at(open.start, NO_CLOSE);
        };
        let original = match marker {
            Marker::Open => return error_at(open.start, NO_CLOSE),
            Marker::Close => None,
            Marker::Original => match next_mark(self.text, first.end) {
                Some((close, Marker::Close)) => self.text.get(first.end..close.start),
                _ => return error_at(open.start, NO_CLOSE),
            },
        };
        Ok(Block { start: open.start, new_end: first.start, original })
    }

    /// Is there more in the new part of the block?
    fn is_before_end(&mut self, block: Block<'_>) -> bool {
        self.values.scanner.skip_space_only();
        self.values.scanner.position() < block.new_end
    }

    /// What was read must not go past the block.
    fn check_inside(&self, block: Block<'_>) -> Result<()> {
        match self.values.scanner.position() <= block.new_end {
            true => Ok(()),
            false => error_at(block.start, NOT_WHOLE),
        }
    }

    /// Passes the end of a block that has been read.
    fn end_of(&mut self, block: Block<'_>) -> Result<()> {
        match self.mark()? {
            Some(Mark::End) => Ok(()),
            _ => error_at(block.start, NOT_WHOLE),
        }
    }
}

/// The comments that make a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    /// `MOD_CODE ~id~ OPEN`
    Open,
    Original,
    Close,
}

impl Marker {
    /// `comment` is without `<!--` and `-->`. Other comments are not markers. e.g. `SERIALIZE_IGNORED`
    fn of(comment: &str) -> Option<Self> {
        let comment = comment.trim();
        if comment.eq_ignore_ascii_case("ORIGINAL") {
            return Some(Self::Original);
        }
        if comment.eq_ignore_ascii_case("CLOSE") {
            return Some(Self::Close);
        }
        let (keyword, rest) = comment.split_once('~')?;
        let (_, open) = rest.rsplit_once('~')?;
        let is_open = keyword.trim().eq_ignore_ascii_case("MOD_CODE") && open.trim().eq_ignore_ascii_case("OPEN");
        is_open.then_some(Self::Open)
    }
}

/// The next comment from `from` on: where it is, and what it is.
fn next_comment(text: &str, from: usize) -> Option<(Range<usize>, Option<Marker>)> {
    let start = from.saturating_add(text.get(from..)?.find("<!--")?);
    let body = start.saturating_add("<!--".len());
    let len = text.get(body..)?.find("-->")?;
    let end = body.saturating_add(len);
    Some((start..end.saturating_add("-->".len()), Marker::of(text.get(body..end)?)))
}

/// # Errors
/// There is a `CONDITION` comment, anywhere. See the docs of this module.
fn no_condition(text: &str) -> Result<()> {
    let mut from = 0;
    while let Some((comment, _)) = next_comment(text, from) {
        let inside = text.get(comment.clone()).unwrap_or_default().trim_start_matches("<!--");
        let first_word = inside.split_ascii_whitespace().next().unwrap_or_default();
        if first_word.eq_ignore_ascii_case("CONDITION") {
            return error_at(comment.start, CONDITION);
        }
        from = comment.end;
    }
    Ok(())
}

/// The next marker from `from` on.
fn next_mark(text: &str, mut from: usize) -> Option<(Range<usize>, Marker)> {
    loop {
        let (comment, marker) = next_comment(text, from)?;
        if let Some(marker) = marker {
            return Some((comment, marker));
        }
        from = comment.end;
    }
}

/// The marker that is next, after spaces and other comments.
fn marker_here(text: &str, from: usize) -> Option<(Marker, Range<usize>)> {
    let mut at = from;
    loop {
        let rest = text.get(at..)?;
        at = at.saturating_add(rest.len().saturating_sub(rest.trim_start().len()));
        if !text.get(at..)?.starts_with("<!--") {
            return None;
        }
        let (comment, marker) = next_comment(text, at)?;
        match marker {
            Some(marker) => return Some((marker, comment)),
            None => at = comment.end,
        }
    }
}

/// How many elements of the array the original part of a block has.
fn count_elements(original: &str, field: &Field) -> usize {
    match (field.kind, math_rows(field.kind)) {
        (Kind::Struct, _) => top_level(original, "hkobject").count(),
        (Kind::String, _) => top_level(original, "hkcstring").count(),
        (_, Some(rows)) => original.matches('(').count().checked_div(rows.len()).unwrap_or_default(),
        _ => original.split_ascii_whitespace().count(),
    }
}

/// Does the original part of a block have this field, without elements?
fn has_empty_field(original: &str, name: &str) -> bool {
    top_level(original, "hkparam").any(|(tag, content)| {
        let mut scanner = Scanner::new(tag);
        let is_named = |(found, _): (Cow<'_, str>, usize)| found == name;
        let is_same = scanner.start("hkparam").is_ok_and(|tag| tag.attribute("name").is_some_and(is_named));
        is_same && content.trim().is_empty()
    })
}

/// The elements `name` of `text` that are not in another one: each start tag, and what is in the element.
fn top_level<'t>(text: &'t str, name: &'static str) -> impl Iterator<Item = (&'t str, &'t str)> {
    let mut scanner = Scanner::new(text);
    std::iter::from_fn(move || {
        loop {
            if !scanner.seek("<") {
                return None;
            }
            if !scanner.is_start(name) {
                scanner.advance(1);
                continue;
            }
            let start = scanner.position();
            let is_empty = scanner.start(name).ok()?.is_empty;
            let content = scanner.position();
            if !is_empty {
                scanner.skip_content(name).ok()?;
            }
            let inside = text.get(content..scanner.position())?;
            return Some((text.get(start..content)?, inside.rsplit_once("</").map_or("", |(inside, _)| inside)));
        }
    })
}

fn pushed<'a>(field: &'static Field, mut value: Value<'a>) -> Edit<'a> {
    let values = value.elements(field.kind).map(std::mem::take).unwrap_or_default();
    Edit::Array(ArrayEdit::Push { values })
}

fn names_to_value<'a>(kind: Kind, names: EnumRef, text: &str, position: usize) -> Result<Value<'a>> {
    parse_names(kind, names, text).map_err(|message| Failure { message, position, place: None })
}

#[cfg(test)]
mod tests;
