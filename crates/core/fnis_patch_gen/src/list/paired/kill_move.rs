//! Kill moves: `km` of a list, into `0_master.xml`.
//!
//! From `0_master_TEMPLATE.txt` of FNIS. How to read it: see [`crate::list`].
use fnis_list::{
    line::anim_object::{ActorRole, AnimObject},
    patterns::pair_and_kill::FNISPairedAndKillAnimation,
};
use hkx_patch::hkx_value;

use crate::{
    collect::owned::OwnedFnisInjection,
    havok::{
        Patches, array_of,
        classes::{
            ClipGenerator, ModifierGenerator, StateInfo, StateMachine, calculate_hash, new_anim_object,
            new_clip_trigger_array, new_variable_binding_set,
        },
        graph_data::new_push_events_seq_patch,
        new_class_patch, new_seq_push,
        transition::new_push_transitions_seq_patch,
    },
    list::paired::{
        PairedAnimation, make_event_state_info_patch, make_npc_root_state_info_patch,
        make_player_root_state_info_patch, new_event_property_array, new_npc_synchronized_clip_generator,
        new_player_synchronized_clip_generator, new_values_from_triggers,
    },
};

/// Into `meshes\actors\character\behaviors\0_master.xml`.
pub(super) fn new_kill_patches<'a>(
    paired_and_kill_animation: FNISPairedAndKillAnimation<'a>,
    owned_data: &'a OwnedFnisInjection,
) -> (Patches<'a>, Patches<'a>) {
    // new C++ Havok class XML name attributes
    let class_indexes: [&'a str; 26] = core::array::from_fn(|_| owned_data.next_class_name_attribute());

    let player_event = paired_and_kill_animation.anim_event;
    let class_index_0_id = calculate_hash(class_indexes[0]); // Must be 1 file unique
    let player_root_state_name = owned_data.keep(format!("Player_FNISkm{class_index_0_id}")); // NOTE: must be unique in 0_master.xml

    let npc_event = owned_data.keep(format!("pa_{player_event}")); // NOTE: Since items in eventNames are inherently unique, this approach is acceptable.
    let class_index_12_id = calculate_hash(class_indexes[12]); // Must be 1 file unique
    let npc_root_state_name = owned_data.keep(format!("NPC_FNISkm{class_index_12_id}")); // NOTE: must be unique in 0_master.xml

    let anim_file =
        owned_data.keep(format!("Animations\\{}\\{}", owned_data.namespace, paired_and_kill_animation.anim_file)); // Animations\\$Fkm$
    let priority = owned_data.priority;
    let flags = paired_and_kill_animation.flag_set.flags;
    let duration = paired_and_kill_animation.flag_set.duration;

    let mut one_patches = vec![];
    let mut seq_patches = vec![];

    seq_patches.extend(new_push_events_seq_patch(
        vec![player_event.into(), npc_event.into()],
        owned_data.behavior_entry.master_string_data_index,
        owned_data.behavior_entry.master_behavior_graph_index,
        priority,
    ));
    seq_patches.push(new_push_transitions_seq_patch(
        "#0789",
        "#0111",
        [player_event, npc_event],
        // Crosswise, as in `pa`: the plain event is sent to the NPC. See `new_push_transitions_seq_patch`.
        [npc_root_state_name, player_root_state_name],
        priority,
    ));
    // Push and register the Root `hkbStateMachineStateInfo` for both Player and NPC.
    seq_patches.push(new_seq_push(
        array_of("#0788", "hkbStateMachine", "states"),
        priority,
        hkx_value!([class_indexes[0], class_indexes[12]]),
    ));

    // Associate the number of times an assigned index occurs with the name of the AnimObject at that time, and use this association to reference the eventID.
    // e.g. (#FNIS$1, 1)
    let mut active_indexes = Vec::new();
    let mut passive_indexes = Vec::new();
    for AnimObject { name, role } in &paired_and_kill_animation.anim_objects {
        let new_anim_object_index = owned_data.next_class_name_attribute();

        one_patches.push(new_anim_object(new_anim_object_index, name, priority));

        match role {
            ActorRole::Active => active_indexes.push(new_anim_object_index),
            ActorRole::Passive => passive_indexes.push(new_anim_object_index),
        }
    }

    let paired = PairedAnimation {
        animation: &paired_and_kill_animation,
        class_indexes: &class_indexes,
        class_index_0_id,
        player_event,
        npc_event,
        player_root_state_name,
        npc_root_state_name,
        anim_file,
        flags,
        duration,
        active_indexes: &active_indexes,
        passive_indexes: &passive_indexes,
        priority,
    };
    player_patches(&paired, &mut one_patches);
    npc_patches(&paired, &mut one_patches);

    (one_patches, seq_patches)
}

/// What the killer plays: `$RI` to `$RI+11`.
fn player_patches<'a>(paired: &PairedAnimation<'a, '_>, one_patches: &mut Patches<'a>) {
    let PairedAnimation {
        animation,
        class_indexes,
        class_index_0_id,
        npc_event,
        player_root_state_name,
        anim_file,
        flags,
        duration,
        active_indexes,
        priority,
        ..
    } = *paired;

    // $RI
    one_patches.push(make_player_root_state_info_patch(
        class_indexes[0],
        class_indexes[1],
        flags,
        priority,
        player_root_state_name,
    ));

    // $RI+1
    one_patches.push(
        ModifierGenerator {
            index: class_indexes[1],
            name: format!("Player_FNISkm{class_index_0_id}_ModGen").into(), // StringPtr
            modifier: class_indexes[14],
            generator: class_indexes[2],
        }
        .into_patch(priority),
    );

    // $RI+2
    one_patches.push(
        StateMachine {
            index: class_indexes[2],
            variable_binding_set: class_indexes[3],
            name: format!("Player_FNISkm{class_index_0_id}_Behavior").into(), // $1/1$
            states: vec![class_indexes[4]],
            ..Default::default()
        }
        .into_patch(priority),
    );

    // $RI+3
    one_patches.push(new_variable_binding_set(
        class_indexes[3],
        priority,
        hkx_value!([
            {
                "memberPath": "isActive",
                "variableIndex": 51, // bIsSynced
                "bitIndex": -1,
                "bindingType": "BINDING_TYPE_VARIABLE"
            }
        ]),
    ));

    // $RI+4
    one_patches.push(
        StateInfo {
            index: class_indexes[4],
            generator: class_indexes[5],
            name: format!("Player_FNISkm{class_index_0_id}_DisablePitch").into(),
            ..Default::default()
        }
        .into_patch(priority),
    );

    // $RI+5
    one_patches.push(
        StateMachine {
            index: class_indexes[5],
            variable_binding_set: class_indexes[6],
            name: format!("Player_FNISkm{class_index_0_id}_DisablePitch_Behavior").into(),
            states: vec![class_indexes[7]],
            ..Default::default()
        }
        .into_patch(priority),
    );

    // $RI+6
    one_patches.push(new_variable_binding_set(
        class_indexes[6],
        priority,
        hkx_value!([
            {
                "memberPath": "isActive",
                "variableIndex": 58, // 2_FootScuffLeft
                "bitIndex": -1,
                "bindingType": "BINDING_TYPE_VARIABLE"
            }
        ]),
    ));

    // $RI+7
    one_patches.push(make_event_state_info_patch(
        class_indexes[7],
        flags,
        class_indexes[8],
        class_indexes[9],
        priority,
        npc_event, // pa_$Ekm$
    ));

    // $RI+8
    one_patches.push({
        // "payload": "#$:AnimObj+&ao1$"
        new_event_property_array(flags, active_indexes, class_indexes[8], priority)
    });

    // $RI+9
    one_patches.push(new_npc_synchronized_clip_generator(class_indexes[9], npc_event, class_indexes[10], priority));

    // $RI+10
    one_patches.push(
        ClipGenerator {
            index: class_indexes[10],
            name: format!("Paired_FNISkm{class_index_0_id}").into(),
            animation_name: anim_file.into(), // Animations\\$Fkm$
            triggers: class_indexes[11],
            mode: "MODE_SINGLE_PLAY",
        }
        .into_patch(priority),
    );

    // $RI+11
    one_patches.push({
        // "id": 615, // NPCKillMoveStart
        let mut triggers = new_values_from_triggers(615, &animation.flag_set.triggers);

        //  156: NPCPairedStop
        //  616: NPCKillMoveEnd
        // 1070: NPCPairEnd. The template has it in place of 159 (PairEnd), which is commented out there.
        triggers.extend([156, 616, 1070].iter().map(|&id| {
            hkx_value!({
                "localTime": duration, // $-D$
                "event": {
                    "id": id,
                    "payload": "#0000"
                },
                "relativeToEndOfClip": false,
                "acyclic": false,
                "isAnnotation": false
            })
        }));

        new_clip_trigger_array(class_indexes[11], priority, hkx_value!(triggers))
    });
}

/// What the victim plays: `$RI+12` to `$RI+25`.
fn npc_patches<'a>(paired: &PairedAnimation<'a, '_>, one_patches: &mut Patches<'a>) {
    let PairedAnimation {
        animation,
        class_indexes,
        class_index_0_id,
        player_event,
        npc_root_state_name,
        anim_file,
        flags,
        duration,
        passive_indexes,
        priority,
        ..
    } = *paired;

    // $RI+12
    one_patches.push(make_npc_root_state_info_patch(
        class_indexes[12],
        class_indexes[13],
        flags,
        priority,
        npc_root_state_name,
    ));

    // $RI+13
    one_patches.push(
        ModifierGenerator {
            index: class_indexes[13],
            name: format!("NPC_FNISkm{class_index_0_id}_ModGen").into(),
            modifier: class_indexes[14],
            generator: class_indexes[16],
        }
        .into_patch(priority),
    );

    // $RI+14
    one_patches.push(new_class_patch(
        class_indexes[14],
        "BSIsActiveModifier",
        priority,
        hkx_value!({
            "variableBindingSet": class_indexes[15],
            "userData": 2,
            "name": format!("FNISkm{class_index_0_id}_ActiveModifier"),
            "enable": true,
            "bIsActive0": false,
            "bInvertActive0": false,
            "bIsActive1": false,
            "bInvertActive1": false,
            "bIsActive2": false,
            "bInvertActive2": false,
            "bIsActive3": false,
            "bInvertActive3": false,
            "bIsActive4": false,
            "bInvertActive4": false
        }),
    ));

    // $RI+15
    one_patches.push(new_variable_binding_set(
        class_indexes[15],
        priority,
        hkx_value!([
            {
                "memberPath": "bIsActive0",
                "variableIndex": 213,
                "bitIndex": -1,
                "bindingType": "BINDING_TYPE_VARIABLE"
            }
        ]),
    ));

    // $RI+16
    one_patches.push(
        StateMachine {
            index: class_indexes[16],
            variable_binding_set: class_indexes[17],
            name: format!("NPC_FNISkm{class_index_0_id}_Behavior").into(),
            states: vec![class_indexes[18]],
            ..Default::default()
        }
        .into_patch(priority),
    );

    // $RI+17
    one_patches.push(new_variable_binding_set(
        class_indexes[17],
        priority,
        hkx_value!([
            {
                "memberPath": "isActive", // `hkbStateMachine` has no `bIsActive0`
                "variableIndex": 51, // bIsSynced
                "bitIndex": -1,
                "bindingType": "BINDING_TYPE_VARIABLE"
            }
        ]),
    ));

    // $RI+18
    one_patches.push(
        StateInfo {
            index: class_indexes[18],
            generator: class_indexes[19],
            name: format!("NPC_FNISkm{class_index_0_id}_DisablePitch").into(),
            ..Default::default()
        }
        .into_patch(priority),
    );

    // $RI+19
    one_patches.push(
        StateMachine {
            index: class_indexes[19],
            variable_binding_set: class_indexes[20],
            name: format!("NPC_FNISkm{class_index_0_id}_DisablePitch_Behavior").into(),
            states: vec![class_indexes[21]],
            ..Default::default()
        }
        .into_patch(priority),
    );

    // $RI+20
    one_patches.push(new_variable_binding_set(
        class_indexes[20],
        priority,
        hkx_value!([
            {
                "memberPath": "isActive",
                "variableIndex": 58, // 2_FootScuffLeft
                "bitIndex": -1,
                "bindingType": "BINDING_TYPE_VARIABLE"
            }
        ]),
    ));

    // $RI+21
    one_patches.push(make_event_state_info_patch(
        class_indexes[21],
        flags,
        class_indexes[22],
        class_indexes[23],
        priority,
        player_event,
    ));

    // $RI+22
    one_patches.push({
        // "payload": "#$:AnimObj+&ao2$"
        new_event_property_array(flags, passive_indexes, class_indexes[22], priority)
    });

    // $RI+23
    one_patches.push(new_player_synchronized_clip_generator(
        class_indexes[23],
        player_event,
        class_indexes[24],
        priority,
    ));

    // $RI+24
    one_patches.push(
        ClipGenerator {
            index: class_indexes[24],
            name: format!("NPCPaired_FNISkm{class_index_0_id}").into(),
            animation_name: anim_file.into(), // Animations\\$Fkm$
            triggers: class_indexes[25],
            mode: "MODE_SINGLE_PLAY",
        }
        .into_patch(priority),
    );

    // $RI+25
    one_patches.push({
        // Syntaxes starting with `T2`, such as `T2_KillActor/5.867`, are processed here.
        let mut triggers = new_values_from_triggers(614, &animation.flag_set.triggers2);

        // Not in `0_master_TEMPLATE.txt`: FNIS adds `T2_killmoveend/D,T2_killactor/D,T2_pairend/D` to the options of
        // each `km` when it reads the list (`ReadAnimationFile` of 7.6).
        // - event index list
        //    622: 2_KillMoveEnd
        //    167: 2_KillActor
        //   1120: 2_PairEnd
        triggers.extend([622, 167, 1120].iter().map(|&id| {
            hkx_value!({
                "localTime": duration,
                "event": {
                    "id": id,
                    "payload": "#0000"
                },
                "relativeToEndOfClip": false,
                "acyclic": false,
                "isAnnotation": false
            })
        }));

        new_clip_trigger_array(class_indexes[25], priority, hkx_value!(triggers))
    });
}
