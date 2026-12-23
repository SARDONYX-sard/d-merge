//! `<template>.patch.json`: the patches of one template, as the merge collected them.
//!
//! The merge writes it when asked (`DebugOptions::output_patch_json`), for a person to look at: nothing
//! reads it back. So the values are text, as in XML, and the places are sorted.
//!
//! ```json
//! {
//!   "one": { "#0106/hkbModifierList/enable": { "priority": 7, "value": "false" } },
//!   "seq": { "#0106/hkbModifierList/modifiers": [ { "priority": 7, "push": { "values": ["#mod$1"] } } ] },
//!   "overridden": { "#0106/hkbModifierList/enable": [ { "priority": 3, "value": "true" } ] }
//! }
//! ```
use std::{borrow::Cow, collections::BTreeMap, convert::Infallible};

use array_patch::{ArrayEdit, Ranked};
use hkx_patch::{Edit, Place, Value, element_text, field_text, object_text};

use super::HkxPatchMaps;

/// See the module docs.
#[derive(Debug, serde::Serialize)]
pub struct PatchJson {
    one: BTreeMap<String, One>,
    /// Arrays: what every mod does to them.
    seq: BTreeMap<String, Vec<Ranked<ArrayEdit<String>>>>,
    /// What lost at each place of `one`: not applied.
    overridden: BTreeMap<String, Vec<One>>,
}

#[derive(Debug, serde::Serialize)]
struct One {
    priority: usize,
    value: String,
}

impl PatchJson {
    #[must_use]
    pub fn new(patches: &HkxPatchMaps<'_>) -> Self {
        let mut json = Self { one: BTreeMap::new(), seq: BTreeMap::new(), overridden: BTreeMap::new() };
        for entry in patches.one.entries() {
            let place = entry.key.to_string();
            let one = |edit: &Ranked<Edit<'_>>| One {
                priority: edit.priority,
                value: edit_text(entry.key, &edit.value).into_owned(),
            };
            if !entry.losers.is_empty() {
                json.overridden.insert(place.clone(), entry.losers.iter().map(|loser| one(loser)).collect());
            }
            json.one.insert(place, one(entry.winner));
        }
        for (place, edits) in patches.seq.groups() {
            let to_text =
                |edit: &Ranked<ArrayEdit<Value<'_>>>| Ranked::new(array_edit_text(place, &edit.value), edit.priority);
            json.seq.insert(place.to_string(), edits.into_iter().map(to_text).collect());
        }
        json
    }
}

/// What an edit puts at its place, as text. Empty for an edit of an array: see [`array_edit_text`].
#[must_use]
pub fn edit_text(place: &Place<'_>, edit: &Edit<'_>) -> Cow<'static, str> {
    match (edit, place.innermost_field()) {
        (Edit::Object(object), _) => object_text(object).into(),
        (Edit::Value(Value::F32(number)), _) => format!("{number:.6}").into(),
        (Edit::Value(value), Some(field)) => field_text(field, value).into(),
        _ => "".into(),
    }
}

/// The same edit, with its values as text.
#[must_use]
pub fn array_edit_text(place: &Place<'_>, edit: &ArrayEdit<Value<'_>>) -> ArrayEdit<String> {
    let field = place.innermost_field();
    let to_text =
        |value: Value<'_>| Ok::<_, Infallible>(field.map(|field| element_text(field, &value)).unwrap_or_default());
    let Ok(edit) = edit.clone().try_map(to_text);
    edit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_can_be_read_by_a_person() {
        let states = Place::field("#1", "hkbStateMachine", "states").unwrap();
        let name = Place::field("#1", "hkbStateMachine", "name").unwrap();
        let text = |text: &'static str| Edit::Value(Value::String(Some(text.into())));
        let mut patches = HkxPatchMaps::default();
        patches.insert(name.clone(), text("a"), 1);
        patches.insert(name, text("b"), 2);
        patches.insert(states, Edit::Array(ArrayEdit::Push { values: vec![Value::Named("#mod$1".into())] }), 3);

        let json = PatchJson::new(&patches);
        assert_eq!(json.one["#1/hkbStateMachine/name"].value, "b");
        assert_eq!(json.overridden["#1/hkbStateMachine/name"][0].value, "a");
        let pushed = &json.seq["#1/hkbStateMachine/states"][0];
        assert_eq!(pushed, &Ranked::new(ArrayEdit::Push { values: vec!["#mod$1".to_owned()] }, 3));
    }
}
