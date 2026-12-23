use hkx_patch::{Literal, hkx_value};
use rayon::prelude::*;

use crate::patch_gen::{
    Patch,
    alternate::generated_group_table::ALT_GROUPS,
    array_of,
    generated_behaviors::{BehaviorEntry, DEFAULT_FEMALE},
    new_seq_push,
};

/// This variable likely needs to be registered below.
/// - `hkbBehaviorGraphStringData.variableNames`
/// - `hkbVariableValueSet.wordVariableValues`
/// - `hkbBehaviorGraphData.variableInfos`(as [i32])
///
/// # Target template
/// `0_master`
pub(crate) fn new_push_alt_anim_values_seq_patch<'a>(priority: usize) -> [Patch<'a>; 3] {
    let BehaviorEntry {
        master_string_data_index: string_data_index,
        master_behavior_graph_index: behavior_graph_index,
        ..
    } = DEFAULT_FEMALE;

    let mut groups: Vec<_> = ALT_GROUPS.into_iter().map(|(&key, group)| (group.id, key)).collect();
    groups.sort_unstable_by_key(|&(id, _)| id);

    let names = groups.iter().map(|(_, key)| format!("FNISaa{key}"));
    let checksums = groups.iter().map(|(_, key)| format!("FNISaa{key}_crc")); // e.g., FNISaa_1hmeqp_crc
    let keys: Vec<Literal<'a>> =
        names.chain(checksums).map(Literal::from).chain([Literal::from("FNISaa_crc")]).collect();

    [
        new_seq_push(
            array_of("#0107", "hkbVariableValueSet", "wordVariableValues"),
            priority,
            hkx_value!(
                keys.par_iter()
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
                keys.par_iter()
                    .map(|_| {
                        hkx_value!({
                            "role": {
                                "role": "ROLE_DEFAULT",
                                "flags": "0"
                            },
                            "type": "VARIABLE_TYPE_INT32"
                        })
                    })
                    .collect::<Vec<_>>()
            ),
        ),
        new_seq_push(array_of(string_data_index, "hkbBehaviorGraphStringData", "variableNames"), priority, keys.into()),
    ]
}
