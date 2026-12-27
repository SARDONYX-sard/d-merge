//! Patches of Havok files: reads them, and applies them to a [`Document`].
//!
//! ```text
//! Nemesis patch (XML) ── parse_nemesis ─┐
//!                                       ├─ (Place, Edit) ── Patcher ── Document
//! FNIS generator ─────── hkx_value! ────┘
//! ```
//! A patch already has the values of the document ([`Value`]), borrowed from its text. Only pointers are
//! different: they are names ([`Value::Named`]) until the patch is applied, because an object can be used
//! before the patch that adds it.
#![deny(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::indexing_slicing)]
#![cfg_attr(test, allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used))]

mod error;
mod literal;
mod nemesis;
mod place;
#[cfg(test)]
mod tests;
mod text;

use std::borrow::Cow;

use array_patch::{ArrayEdit, Ranked};
use fast_hash::HashMap;
pub use hkx::Value;
use hkx::{
    Document, Name, ObjId, Object,
    schema::{Class, Field, Shape},
};

use self::{error::Result, place::Step};
pub use self::{
    error::{PatchError, Reason},
    literal::Literal,
    nemesis::{NemesisPatch, check_value, parse_nemesis},
    place::{End, Place},
    text::{element_text, field_text, object_text},
};

/// What a patch does at a [`Place`].
#[derive(Debug, Clone, PartialEq)]
pub enum Edit<'a> {
    /// Adds an object, or replaces it.
    Object(Object<'a>),
    /// Sets a field, an element or a number.
    Value(Value<'a>),
    Array(ArrayEdit<Value<'a>>),
}

/// A document with its objects by name.
#[derive(Debug)]
pub struct Patcher<'a> {
    document: Document<'a>,
    ids: Ids<'a>,
}

impl<'a> Patcher<'a> {
    #[must_use]
    pub fn new(document: Document<'a>) -> Self {
        let mut numbers = Vec::new();
        let mut names = HashMap::default();
        for (id, _) in document.objects() {
            match document.name(id) {
                Name::Number(number) => numbers.push((*number, id)),
                Name::Text(name) => {
                    names.insert(name.clone(), id);
                }
                Name::Unresolved(_) => {} // Not a name that a patch can have
            }
        }
        numbers.sort_unstable();
        Self { document, ids: Ids { numbers, names } }
    }

    #[must_use]
    pub fn into_document(self) -> Document<'a> {
        self.document
    }

    #[must_use]
    pub const fn document(&self) -> &Document<'a> {
        &self.document
    }

    /// An object by its name. e.g. `#0106`
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Object<'a>> {
        self.document.get(self.ids.get(name)?)
    }

    /// The same as [`Self::get`], for a change that no patch says.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Object<'a>> {
        self.document.get_mut(self.ids.get(name)?)
    }

    /// Adds an object, or replaces the one with this name.
    pub fn set_object(&mut self, name: Cow<'a, str>, mut object: Object<'a>) {
        for value in &mut object.fields {
            self.resolve(value);
        }
        let id = self.id(name);
        self.document.define(id, object);
    }

    /// Sets a field, an element or a number.
    ///
    /// # Errors
    /// The document has no such place. The document is unchanged then.
    pub fn set(&mut self, place: &Place<'a>, mut value: Value<'a>) -> Result<(), PatchError> {
        self.resolve(&mut value);
        let set = |patcher: &mut Self| {
            let (target, field) = patcher.find(place)?;
            let Some(Step::Number(index)) = place.steps().last() else {
                if let (End::Field, Shape::Fixed(expected), Some(new)) =
                    (place.end(), field.shape, value.elements(field.kind))
                {
                    check_length(expected, new.len())?;
                }
                *target = value;
                return Ok(());
            };
            let (Value::Pod(bytes), Value::F32(number)) = (target, value) else {
                return Err(Reason::WrongType);
            };
            let bytes = bytes.to_mut().as_chunks_mut::<4>().0.get_mut(*index).ok_or(Reason::WrongType)?;
            *bytes = number.to_le_bytes();
            Ok(())
        };
        set(self).map_err(|reason| error(place, reason))
    }

    /// Applies the edits of all mods to one array.
    ///
    /// Returns what could not be applied. See [`array_patch::apply`].
    pub fn edit_array(&mut self, place: &Place<'a>, mut edits: Vec<Ranked<ArrayEdit<Value<'a>>>>) -> Vec<PatchError> {
        for edit in &mut edits {
            let (ArrayEdit::Replace { values, .. } | ArrayEdit::Insert { values, .. } | ArrayEdit::Push { values }) =
                &mut edit.value
            else {
                continue;
            };
            for value in values {
                self.resolve(value);
            }
        }
        let apply = |patcher: &mut Self| {
            let (target, field) = patcher.find(place)?;
            if !place.is_array() {
                return Err(Reason::NotAnArray);
            }
            let elements = target.elements(field.kind).ok_or(Reason::NotAnArray)?;
            let Shape::Fixed(expected) = field.shape else {
                return Ok(array_patch::apply(elements, edits));
            };
            // The number of elements is a part of the class.
            let mut edited = elements.clone();
            let errors = array_patch::apply(&mut edited, edits);
            check_length(expected, edited.len())?;
            *elements = edited;
            Ok(errors)
        };
        match apply(self) {
            Ok(errors) => errors.into_iter().map(|source| error(place, source.into())).collect(),
            Err(reason) => vec![error(place, reason)],
        }
    }

    /// The value at a place, and the innermost field. For a number it is the value that the number is in.
    fn find(&mut self, place: &Place<'a>) -> Result<(&mut Value<'a>, &'static Field)> {
        let (Some(class), Some((Step::Field(index), steps))) = (place.class(), place.steps().split_first()) else {
            return Err(Reason::WrongType);
        };
        let id = self.ids.get(place.object_name()).ok_or(Reason::NoSuchObject)?;
        let object = self.document.get_mut(id).ok_or(Reason::NoSuchObject)?;
        if object.class != class {
            return Err(Reason::OtherClass { actual: object.class.name });
        }
        let (mut value, mut field) = enter(&mut object.fields, class, *index)?;
        for step in steps {
            match step {
                Step::Field(index) => {
                    let (Some(class), Value::Struct(fields)) = (field.class, value) else {
                        return Err(Reason::WrongType);
                    };
                    (value, field) = enter(fields, class, *index)?;
                }
                Step::Index(index) => {
                    let elements = value.elements(field.kind).ok_or(Reason::NotAnArray)?;
                    let len = elements.len();
                    value = elements.get_mut(*index).ok_or(Reason::NoSuchElement { index: *index, len })?;
                }
                Step::Number(_) => break, // always the last
            }
        }
        Ok((value, field))
    }

    /// Turns names of objects into pointers. A name that is not there yet gets its object later.
    fn resolve(&mut self, value: &mut Value<'a>) {
        match value {
            Value::Named(name) => *value = Value::Pointer(Some(self.id(std::mem::take(name)))),
            Value::Struct(fields) => fields.iter_mut().for_each(|field| self.resolve(field)),
            Value::Array(elements) => elements.iter_mut().for_each(|element| self.resolve(element)),
            _ => {}
        }
    }

    fn id(&mut self, name: Cow<'a, str>) -> ObjId {
        if let Some(id) = self.ids.get(&name) {
            return id;
        }
        let id = self.document.reserve(Name::Text(name.clone()));
        self.ids.names.insert(name, id);
        id
    }
}

fn enter<'v, 'a>(
    fields: &'v mut [Value<'a>],
    class: &'static Class,
    index: usize,
) -> Result<(&'v mut Value<'a>, &'static Field)> {
    fields.get_mut(index).zip(class.fields.get(index)).ok_or(Reason::WrongType)
}

fn check_length(expected: u32, actual: usize) -> Result<()> {
    match u32::try_from(actual) == Ok(expected) {
        true => Ok(()),
        false => Err(Reason::WrongLength { expected, actual }),
    }
}

#[cold]
fn error(place: &Place<'_>, reason: Reason) -> PatchError {
    PatchError { place: place.to_string(), reason }
}

/// Objects by name.
#[derive(Debug)]
struct Ids<'a> {
    /// The objects of an hkx template, sorted. They are thousands, so they get no text and no hash.
    numbers: Vec<(u32, ObjId)>,
    /// Also has the names that something points to, and that no patch has defined yet. e.g. `#mod$1`
    names: HashMap<Cow<'a, str>, ObjId>,
}

impl Ids<'_> {
    fn get(&self, name: &str) -> Option<ObjId> {
        // `parse` also takes `+1`, which is not a number here.
        if let Some(digits) = name.strip_prefix('#')
            && digits.starts_with(|first: char| first.is_ascii_digit())
            && let Ok(number) = digits.parse::<u32>()
            && let Ok(index) = self.numbers.binary_search_by_key(&number, |(number, _)| *number)
        {
            return self.numbers.get(index).map(|(_, id)| *id);
        }
        self.names.get(name).copied()
    }
}
