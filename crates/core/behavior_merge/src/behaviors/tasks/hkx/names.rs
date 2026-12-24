//! Event and variable names of a behavior.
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
    fn an_id_is_the_position_of_a_name() {
        assert_eq!(id_maps(&behavior(2), "#2").events.get("jump"), Some(1));
        assert_eq!(id_maps(&behavior(2), "#9"), IdMaps::default());
    }
}
