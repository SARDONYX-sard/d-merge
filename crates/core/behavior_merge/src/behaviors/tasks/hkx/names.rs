//! Event and variable names of a behavior.
use std::borrow::Cow;

use fast_hash::HashMap;
use hkx::{IdMaps, NameIndex, Object, Value};
use hkx_patch::Patcher;

use crate::errors::NamesError;

/// An event or variable has one entry in each of these arrays, at the same index:
///
/// | hkbBehaviorGraphStringData | hkbBehaviorGraphData | hkbVariableValueSet  |
/// | -------------------------- | -------------------- | -------------------- |
/// | `eventNames`               | `eventInfos`         |                      |
/// | `variableNames`            | `variableInfos`      | `wordVariableValues` |
///
/// The game crashes if a patch adds to only some of them. So this is checked before.
///
/// # Errors
/// An object is missing, or the lengths differ.
pub(crate) fn check_lengths(behavior: &Patcher<'_>, graph_data_id: &str) -> Result<(), NamesError> {
    let graph_data = find(behavior, graph_data_id, "hkbBehaviorGraphData")?;
    let target = |field, class| match graph_data.get(field) {
        Some(Value::Pointer(Some(id))) => {
            find(behavior, &behavior.document().name(*id).to_string(), class).map(|object| (*id, object))
        }
        _ => Err(NamesError::Missing { id: "null".to_owned(), class }),
    };
    let (_, string_data) = target("stringData", "hkbBehaviorGraphStringData")?;
    let (_, values) = target("variableInitialValues", "hkbVariableValueSet")?;

    let events = names(string_data, "eventNames").len();
    let event_infos = len(graph_data, "eventInfos");
    let variables = names(string_data, "variableNames").len();
    let variable_infos = len(graph_data, "variableInfos");
    let word_values = len(values, "wordVariableValues");

    let mut differences = Vec::new();
    if events != event_infos {
        differences.push(format!("{events} eventNames, but {event_infos} eventInfos"));
    }
    if variables != variable_infos || variables != word_values {
        differences.push(format!(
            "{variables} variableNames, but {variable_infos} variableInfos and {word_values} wordVariableValues"
        ));
    }
    match differences.is_empty() {
        true => Ok(()),
        false => Err(NamesError::Lengths { id: graph_data_id.to_owned(), differences: differences.join("; ") }),
    }
}

/// Where the names of a template are, and how many it has.
///
/// Mods add names that others have added, or that the template has. e.g. the FNIS option `-T2_KillActor/5.8` of
/// each kill move adds `2_KillActor`. The game needs each only once, and FNIS writes them so.
#[derive(Debug)]
pub(crate) struct TemplateNames {
    /// `hkbBehaviorGraphData`. e.g. `#0108`
    graph_data: String,
    /// `hkbBehaviorGraphStringData`
    string_data: String,
    /// `hkbVariableValueSet`
    values: String,
    events: usize,
    variables: usize,
}

impl TemplateNames {
    /// Of a behavior that is not patched yet. `None`: it has no names.
    pub(crate) fn of(behavior: &Patcher<'_>, graph_data_id: &str) -> Option<Self> {
        let graph_data = behavior.get(graph_data_id)?;
        let id_of = |field| match graph_data.get(field) {
            Some(Value::Pointer(Some(id))) => Some(behavior.document().name(*id).to_string()),
            _ => None,
        };
        let string_data = id_of("stringData")?;
        let names_of = behavior.get(&string_data)?;

        Some(Self {
            graph_data: graph_data_id.to_owned(),
            events: len(names_of, "eventNames"),
            variables: len(names_of, "variableNames"),
            values: id_of("variableInitialValues")?,
            string_data,
        })
    }

    /// Removes the added names that come more than once, with their infos and values.
    ///
    /// The template's own always stay, as it refers to them by position. Of the added ones the last stays, which
    /// has the highest priority. If the lengths differ, nothing is removed: see [`check_lengths`].
    pub(crate) fn remove_repeated(&self, behavior: &mut Patcher<'_>) {
        let Self { graph_data, string_data, values, .. } = self;
        let events = [(string_data, "eventNames"), (graph_data, "eventInfos")];
        let variables = [(string_data, "variableNames"), (graph_data, "variableInfos"), (values, "wordVariableValues")];

        remove_repeated(behavior, &events, self.events);
        remove_repeated(behavior, &variables, self.variables);
    }
}

/// `arrays`: the id of an object, and its array. The first has the names, and the others belong to it.
fn remove_repeated(behavior: &mut Patcher<'_>, arrays: &[(&String, &'static str)], in_template: usize) {
    let array = |&(id, field): &(&String, &str)| behavior.get(id).map_or(&[][..], |object| names(object, field));
    let Some(names) = arrays.first().map(array) else {
        return;
    };
    if arrays.iter().any(|other| array(other).len() != names.len()) {
        return;
    }
    let repeated = repeated(names, in_template);
    if !repeated.contains(&true) {
        return;
    }

    for (id, field) in arrays {
        let elements = behavior.get_mut(id).and_then(|object| object.get_mut(field));
        if let Some(Value::Array(elements)) = elements {
            let mut repeated = repeated.iter();
            elements.retain(|_| repeated.next() != Some(&true));
        }
    }
}

/// Which names can go. The game ignores the case of a name.
///
/// e.g. `["Jump", "a", "jump", "b", "A", "B"]`, of which 2 are in the template: `jump`, `b` and `A`
fn repeated(names: &[Value<'_>], in_template: usize) -> Vec<bool> {
    let mut repeated = vec![false; names.len()];
    if names.len() <= in_template {
        return repeated;
    }

    let mut positions: HashMap<Cow<'_, str>, usize> = HashMap::default();
    for (position, name) in names.iter().enumerate() {
        let Value::String(Some(name)) = name else {
            continue;
        };
        let name = match name.bytes().any(|byte| byte.is_ascii_uppercase()) {
            true => Cow::Owned(name.to_ascii_lowercase()),
            false => Cow::Borrowed(name.as_ref()),
        };

        let kept = positions.entry(name).or_insert(position);
        let goes = match *kept < in_template {
            true => position,
            false => std::mem::replace(kept, position),
        };
        if goes >= in_template
            && goes != *kept
            && let Some(repeated) = repeated.get_mut(goes)
        {
            *repeated = true;
        }
    }
    repeated
}

/// The indexes for `$eventID[name]$` and `$variableID[name]$`. Without the object of the names, there are none.
pub(crate) fn id_maps(behavior: &Patcher<'_>, string_data_id: &str) -> IdMaps {
    match find(behavior, string_data_id, "hkbBehaviorGraphStringData") {
        Ok(string_data) => IdMaps {
            events: index(names(string_data, "eventNames")),
            variables: index(names(string_data, "variableNames")),
        },
        Err(_) => IdMaps::default(),
    }
}

fn index(names: &[Value<'_>]) -> NameIndex {
    names
        .iter()
        .map(|name| match name {
            Value::String(Some(name)) => name.as_ref(),
            _ => "",
        })
        .collect()
}

fn find<'d, 'a>(behavior: &'d Patcher<'a>, id: &str, class: &'static str) -> Result<&'d Object<'a>, NamesError> {
    match behavior.get(id) {
        Some(object) if object.class.name == class => Ok(object),
        _ => Err(NamesError::Missing { id: id.to_owned(), class }),
    }
}

fn names<'d, 'a>(object: &'d Object<'a>, field: &str) -> &'d [Value<'a>] {
    match object.get(field) {
        Some(Value::Array(names)) => names,
        _ => &[],
    }
}

fn len(object: &Object<'_>, field: &str) -> usize {
    names(object, field).len()
}

#[cfg(test)]
mod tests {
    use hkx::read_xml;

    use super::*;

    fn behavior(infos: usize) -> Patcher<'static> {
        let infos = "<hkobject></hkobject>".repeat(infos);
        let xml = format!(
            r##"<hksection name="__data__">
<hkobject name="#1" class="hkbBehaviorGraphData" signature="0x95aca5d">
    <hkparam name="eventInfos">{infos}</hkparam>
    <hkparam name="variableInitialValues">#3</hkparam>
    <hkparam name="stringData">#2</hkparam>
</hkobject>
<hkobject name="#2" class="hkbBehaviorGraphStringData" signature="0xc713064e">
    <hkparam name="eventNames"><hkcstring>a</hkcstring><hkcstring>Jump</hkcstring></hkparam>
</hkobject>
<hkobject name="#3" class="hkbVariableValueSet" signature="0x27812d8d"></hkobject>
</hksection>"##
        );
        Patcher::new(read_xml(xml.leak()).unwrap_or_else(|err| panic!("{err}")))
    }

    #[test]
    fn each_name_needs_an_info() {
        assert_eq!(check_lengths(&behavior(2), "#1"), Ok(()));
        assert_eq!(
            check_lengths(&behavior(1), "#1").map_err(|err| err.to_string()),
            Err("the lengths of these arrays must be the same: 2 eventNames, but 1 eventInfos\n  in #1 hkbBehaviorGraphData".to_owned())
        );
        assert_eq!(
            check_lengths(&behavior(1), "#2").map_err(|err| err.to_string()),
            Err("there is no `hkbBehaviorGraphData` with the id `#2`".to_owned())
        );
    }

    #[test]
    fn added_names_come_once() {
        let names = ["Jump", "a", "jump", "b", "A", "B", "c"].map(|name| Value::String(Some(name.into())));
        assert_eq!(repeated(&names, 2), [false, false, true, true, true, false, false]);
        assert_eq!(repeated(&names, 7), [false; 7], "the template can repeat a name");
    }

    #[test]
    fn a_name_goes_with_its_info() {
        let template = TemplateNames { events: 1, ..TemplateNames::of(&behavior(2), "#1").unwrap() };
        let add = |behavior: &mut Patcher<'static>, infos| {
            for (id, field, count) in [("#2", "eventNames", 2), ("#1", "eventInfos", infos)] {
                let Some(Value::Array(elements)) = behavior.get_mut(id).unwrap().get_mut(field) else { panic!() };
                let first = elements[0].clone();
                elements.extend(std::iter::repeat_n(first, count));
            }
        };

        let mut patched = behavior(2);
        add(&mut patched, 2);
        template.remove_repeated(&mut patched);
        assert_eq!(check_lengths(&patched, "#1"), Ok(()));
        assert_eq!(len(patched.get("#2").unwrap(), "eventNames"), 2);

        let mut wrong = behavior(2);
        add(&mut wrong, 1);
        template.remove_repeated(&mut wrong);
        assert_eq!(len(wrong.get("#2").unwrap(), "eventNames"), 4, "so that the error is shown");
    }

    #[test]
    fn an_id_is_the_position_of_a_name() {
        assert_eq!(id_maps(&behavior(2), "#2").events.get("jump"), Some(1));
        assert_eq!(id_maps(&behavior(2), "#9"), IdMaps::default());
    }
}
