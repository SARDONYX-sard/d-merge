//! The events and variables that a behavior declares: a name in `hkbBehaviorGraphStringData`, and what belongs to it
//! at the same position of other arrays.
use std::borrow::Cow;

use fnis_list::line::flags::AnimVar;
use hkx_patch::hkx_value;

use crate::havok::{Patch, array_of, new_seq_push};

/// Register event name & event flag(`"0"`).
pub(crate) fn new_push_events_seq_patch<'a>(
    events: Vec<Cow<'a, str>>,
    string_data_index: &'static str,
    behavior_graph_index: &'static str,
    priority: usize,
) -> [Patch<'a>; 2] {
    let event_infos: Vec<_> = events.iter().map(|_| hkx_value!({ "flags": "0" })).collect();
    [
        new_seq_push(
            array_of(string_data_index, "hkbBehaviorGraphStringData", "eventNames"),
            priority,
            hkx_value!(events),
        ),
        new_seq_push(
            array_of(behavior_graph_index, "hkbBehaviorGraphData", "eventInfos"),
            priority,
            hkx_value!(event_infos),
        ),
    ]
}

/// Registers the variables of `-AV`, each as `BOOL 0`, at the same position of these arrays:
/// - `hkbBehaviorGraphStringData.variableNames`
/// - `hkbVariableValueSet.wordVariableValues`
/// - `hkbBehaviorGraphData.variableInfos`
pub(crate) fn new_push_values_seq_patch<'a>(
    values: &[AnimVar<'a>],
    string_data_index: &'static str,
    variable_index: &'static str,
    behavior_graph_index: &'static str,
    priority: usize,
) -> [Patch<'a>; 3] {
    [
        new_seq_push(
            array_of(string_data_index, "hkbBehaviorGraphStringData", "variableNames"),
            priority,
            values.iter().map(|value| value.name).collect(),
        ),
        new_seq_push(
            array_of(variable_index, "hkbVariableValueSet", "wordVariableValues"),
            priority,
            hkx_value!(
                values
                    .iter()
                    .map(|_| {
                        hkx_value!({
                            "value": 0
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
        new_seq_push(
            array_of(behavior_graph_index, "hkbBehaviorGraphData", "variableInfos"),
            priority,
            hkx_value!(
                values
                    .iter()
                    .map(|_| {
                        hkx_value!({
                            "role": {
                                "role": "ROLE_DEFAULT",
                                "flags": "0"
                            },
                            "type": "VARIABLE_TYPE_BOOL"
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
    ]
}
