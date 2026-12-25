//! What patches of behaviors are made of. It knows nothing of the lists of FNIS.
//!
//! - here: a patch, and where it goes
//! - [`classes`]: the Havok classes that are added again and again
//! - [`graph_data`]: the events and variables that a behavior declares
//! - [`transition`]: how a state machine gets into a state
pub(crate) mod classes;
pub(crate) mod graph_data;
pub(crate) mod transition;

use std::borrow::Cow;

use array_patch::{ArrayEdit, Ranked};
use hkx_patch::{Edit, Literal, Place};

/// What a mod does at one place, and the mod's priority.
pub(crate) type Patch<'a> = (Place<'a>, Ranked<Edit<'a>>);
pub(crate) type Patches<'a> = Vec<Patch<'a>>;

/// A patch that adds an object to a template.
///
/// e.g. `new_class_patch("#Mod$1", "hkbStateMachine", 7, hkx_value!({}))` is
/// `<hkobject name="#Mod$1" class="hkbStateMachine">` in the XML.
#[must_use]
#[track_caller]
pub(crate) fn new_class_patch<'a>(
    index: &'a str,
    class: &'static str,
    priority: usize,
    fields: Literal<'a>,
) -> Patch<'a> {
    let object = fields.into_object(class);
    (Place::object(Cow::Borrowed(index)), Ranked::new(Edit::Object(object), priority))
}

/// The place of an array that the template has. e.g. `array_of("#0724", "hkbStateMachine", "states")`
#[must_use]
#[track_caller]
pub(crate) fn array_of<'a>(index: &'a str, class: &'static str, field: &'static str) -> Place<'a> {
    match Place::field(index, class, field) {
        Ok(place) if place.is_array() => place,
        Ok(place) => panic!("{place} is not an array"),
        Err(reason) => panic!("{reason}"),
    }
}

/// A patch that appends to an array: `values` is a list of what is appended.
///
/// e.g. `new_seq_push(array_of("#0724", "hkbStateMachine", "states"), 7, hkx_value!(["#Mod$1"]))`
#[must_use]
#[track_caller]
pub(crate) fn new_seq_push<'a>(array: Place<'a>, priority: usize, values: Literal<'a>) -> Patch<'a> {
    let values = array.innermost_field().map(|field| values.into_elements(field)).unwrap_or_default();
    (array, Ranked::new(Edit::Array(ArrayEdit::Push { values }), priority))
}
