//! What is counted in one hkx file.
use hkx::{Document, ObjId, Object, Value};

use crate::game_path::normalize;

/// Paths in it are normalized, and relative to the directory of the project. e.g. `behaviors/mt_behavior.hkx`
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HkxFile {
    Behavior(Behavior),
    Character(Character),
    /// A project or a skeleton: nothing to count.
    Other,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Behavior {
    /// The nodes below its root, without those of [`Self::references`].
    pub(crate) nodes: usize,
    /// The behaviors that its nodes refer to: the game makes one graph of all of them.
    pub(crate) references: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Character {
    /// e.g. `behaviors/0_master.hkx`
    pub(crate) behavior: String,
    /// e.g. `animations/male/mt_idle.hkx`
    pub(crate) animations: Vec<String>,
    /// Its skeleton and its ragdoll, mostly one file. e.g. `character assets/skeleton.hkx`
    pub(crate) skeletons: Vec<String>,
}

impl HkxFile {
    pub(crate) fn of(document: &Document<'_>) -> Self {
        for (_, object) in document.objects() {
            match object.class.name {
                "hkbBehaviorGraph" => return Self::Behavior(behavior(document, object)),
                "hkbCharacterStringData" => return Self::Character(character(object)),
                _ => {}
            }
        }
        Self::Other
    }
}

fn character(string_data: &Object<'_>) -> Character {
    let animations = match string_data.get("animationNames") {
        Some(Value::Array(names)) => names.iter().filter_map(text).map(normalize).collect(),
        _ => Vec::new(),
    };
    let name = |field| string_data.get(field).and_then(text).filter(|name| !name.is_empty()).map(normalize);
    let skeletons = ["rigName", "ragdollName"].into_iter().filter_map(name).collect();
    Character { behavior: name("behaviorFilename").unwrap_or_default(), animations, skeletons }
}

/// Counts from the root down, as the game does: a patch can leave objects behind that nothing points to anymore.
fn behavior(document: &Document<'_>, graph: &Object<'_>) -> Behavior {
    let mut found = Behavior::default();
    let Some(node_class) = document.schema.find("hkbNode") else { return found };

    let mut seen = vec![false; document.slot_count()];
    let mut stack = Vec::new();
    if let Some(root) = graph.get("rootGenerator") {
        push_pointers(root, &mut stack);
    }

    while let Some(id) = stack.pop() {
        if seen.get_mut(id.index()).is_none_or(|seen| std::mem::replace(seen, true)) {
            continue;
        }
        let Some(object) = document.get(id) else { continue };

        if object.class.is_a(node_class) {
            found.nodes = found.nodes.saturating_add(1);
        }
        if object.class.name == "hkbBehaviorReferenceGenerator"
            && let Some(name) = object.get("behaviorName").and_then(text)
        {
            found.references.push(normalize(name));
        }
        object.fields.iter().for_each(|value| push_pointers(value, &mut stack));
    }
    found
}

fn text<'v>(value: &'v Value<'_>) -> Option<&'v str> {
    match value {
        Value::String(text) => text.as_deref(),
        _ => None,
    }
}

fn push_pointers(value: &Value<'_>, stack: &mut Vec<ObjId>) {
    match value {
        Value::Pointer(Some(id)) | Value::Variant { object: Some(id), .. } => stack.push(*id),
        Value::Struct(values) => values.iter().for_each(|value| push_pointers(value, stack)),
        Value::Array(values) => values.iter().for_each(|value| push_pointers(value, stack)),
        _ => {}
    }
}
