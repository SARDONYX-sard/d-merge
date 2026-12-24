//! To learn the additional method, "FNIS Behavior SE 7.6\tools\GenerateFNIS_for_Users\templates\mt_behavior_TEMPLATE.txt"
use fnis_list::{combinator::flags::FNISAnimFlags, patterns::furniture::FurnitureAnimation};
use hkx_patch::hkx_value;
use rayon::prelude::*;

use crate::{
    collect::owned::OwnedFnisInjection,
    patch_gen::{
        Patches, array_of,
        classes::{
            ModifierGenerator, StateInfo, StateMachine, new_anim_object, new_blend_transition, new_variable_binding_set,
        },
        furniture::one_anim::{AnimClasses, FurniturePhase, new_furniture_one_anim_patches},
        global::mt_behavior::{
            FNIS_AA_MT_AUTO_GEN_5220, FNIS_AA_MT_AUTO_GEN_5221, FNIS_FU_MT_5216, FNIS_GLOBAL_FU_MT_STATE_ID,
        },
        kill_move::calculate_hash,
        new_class_patch, new_seq_push,
    },
};

/// This patch treats a single piece of furniture as consisting of at least 4 animations.
///
/// # Note
/// Not yet tested.
///
/// # Target Template
/// `meshes\actors\character\behaviors\mt_behavior.xml`.
pub(crate) fn new_furniture_one_group_patches<'a>(
    furniture: &FurnitureAnimation<'a>,
    owned_data: &'a OwnedFnisInjection,
) -> (Patches<'a>, Patches<'a>, &'a str) {
    let mut one_patches = vec![];
    let mut seq_patches = vec![];

    ////////////////////////////////////////////////////////////////////////////////////////////////////////////////////
    // Furniture seq iter
    let total = furniture.animations.len();

    let all_classes: Vec<AnimClasses<'a>> = furniture
        .animations
        .iter()
        .map(|animation| AnimClasses {
            indexes: core::array::from_fn(|_| owned_data.next_class_name_attribute()),
            blend: new_blend_transition(animation.flag_set.blend_time, owned_data, &mut one_patches),
        })
        .collect();

    // Why need this?
    // Analysis of the FNIS output reveals that the stateId for each $RI+3$ index in the Furniture sequence must be set to the sequence's final stateId.
    let end_anim_state_id = total as i32;

    let has_any_anim_obj = furniture.animations.iter().any(|anim| !anim.anim_objects.is_empty());

    for (i, (animation, classes)) in furniture.animations.iter().zip(&all_classes).enumerate() {
        let phase = match i {
            0 => FurniturePhase::Start,
            n if n == total.saturating_sub(1) => FurniturePhase::End(total.saturating_sub(1)),
            n => FurniturePhase::Middle(n),
        };

        let next_event_name = furniture.animations.get(i.saturating_add(1)).map(|next| next.anim_event);

        let (one, seq) = new_furniture_one_anim_patches(
            animation,
            owned_data,
            has_any_anim_obj,
            phase,
            classes,
            end_anim_state_id,
            next_event_name,
        );

        one_patches.par_extend(one);
        seq_patches.par_extend(seq);
    }

    ////////////////////////////////////////////////////////////////////////////////////////////////////////////////////
    // One Furniture seq root

    let class_indexes: [&'a str; 6] = std::array::from_fn(|_| owned_data.next_class_name_attribute());
    // NOTE: Assign a unique ID for each furniture sequence. Must be 1 file unique.
    let class_index_0_id = calculate_hash(class_indexes[0]);
    let furniture_one_seq_state_name = format!("FNIS_Furniture{class_index_0_id}_State"); // FNIS_Furniture$1/1$_State
    let priority = owned_data.priority;

    // Safety(no-panic): Since the list parser checks for length, the first animation must always exist.
    let first_animation = &furniture.animations[0];
    let first_animation_flags = first_animation.flag_set.flags;
    let first_animation_vars = first_animation.flag_set.anim_vars.as_slice();
    // furniture seq hkbStateMachineStateInfo indexes
    let all_state_infos_indexes: Vec<&'a str> = all_classes.iter().map(|classes| classes.indexes[0]).collect();

    // Push the first animation for furniture seq
    seq_patches.push({
        new_seq_push(
            array_of("#0089", "hkbStateMachineTransitionInfoArray", "transitions"),
            priority,
            hkx_value!([{
                "triggerInterval": {
                    "enterEventId": -1,
                    "exitEventId": -1,
                    "enterTime": 0.0,
                    "exitTime": 0.0
                },
                "initiateInterval": {
                    "enterEventId": -1,
                    "exitEventId": -1,
                    "enterTime": 0.0,
                    "exitTime": 0.0
                },
                "transition": FNIS_FU_MT_5216,
                "condition": "#0000",
                "eventId": format!("$eventID[{}]$", first_animation.anim_event), // eventId is Nemesis variable
                "toStateId": FNIS_GLOBAL_FU_MT_STATE_ID, // Must match root_state
                "fromNestedStateId": 0,
                "toNestedStateId": class_index_0_id, // $1/1$ (original FNIS: 1, 2, 3...) group state ID
                "priority": 0,
                "flags": "FLAG_TO_NESTED_STATE_ID_IS_VALID|FLAG_IS_LOCAL_WILDCARD|FLAG_DISABLE_CONDITION"
            }]),
        )
    });

    // Associate the number of times an assigned index occurs with the name of the AnimObject at that time, and use this association to reference the eventID.
    // e.g. (#FNIS$1, 1)
    one_patches.extend(first_animation.anim_objects.iter().map(|name| {
        let new_anim_object_index = owned_data.next_class_name_attribute();

        // One anim object
        new_anim_object(new_anim_object_index, name, priority)
    }));

    // $RI
    one_patches.push({
        // $-ac1|#5220|null$
        let enter_notify_events = if first_animation_flags.contains(FNISAnimFlags::AnimatedCameraSet) {
            FNIS_AA_MT_AUTO_GEN_5220
        } else {
            "#0000"
        };
        // $-ac0|#5221|null$
        let exit_notify_events = if first_animation_flags.contains(FNISAnimFlags::AnimatedCameraReset) {
            FNIS_AA_MT_AUTO_GEN_5221
        } else {
            "#0000"
        };

        // #$-AV|%RI+1%|%RI+4%$
        let generator = if first_animation_vars.is_empty() { class_indexes[4] } else { class_indexes[1] };

        StateInfo {
            index: class_indexes[0],
            enter_notify_events,
            exit_notify_events,
            generator,
            name: furniture_one_seq_state_name.into(),
            state_id: class_index_0_id, // $1/1$
            ..Default::default()
        }
        .into_patch(priority)
    });

    // <!-- $-AV$ -->
    if !first_animation_vars.is_empty() {
        // RI+2
        one_patches.push(
            ModifierGenerator {
                index: class_indexes[1],
                name: "IdleMesmerizes_MG".into(),
                modifier: class_indexes[2],
                generator: class_indexes[4],
            }
            .into_patch(priority),
        );

        // #RI+2
        one_patches.push({
            let inverse_flags: [bool; 5] =
                core::array::from_fn(|i| first_animation_vars.get(i).is_some_and(|v| v.inverse));

            new_class_patch(
                class_indexes[2],
                "BSIsActiveModifier",
                priority,
                hkx_value!({
                    "variableBindingSet": class_indexes[3],
                    "userData": 2,
                    "name": "bMesmerizeIsActive",
                    "enable": true,
                    "bIsActive0": false,
                    "bInvertActive0": inverse_flags[0],
                    "bIsActive1": false,
                    "bInvertActive1": inverse_flags[1],
                    "bIsActive2": false,
                    "bInvertActive2": inverse_flags[2],
                    "bIsActive3": false,
                    "bInvertActive3": inverse_flags[3],
                    "bIsActive4": false,
                    "bInvertActive4": inverse_flags[4],
                }),
            )
        });

        one_patches.push({
            let bindings: Vec<_> = first_animation_vars
                .par_iter()
                .take(5) // `BSIsActiveModifier` has `bIsActive0` to `bIsActive4`
                .enumerate()
                .map(|(i, var)| {
                    hkx_value!({
                        "memberPath": format!("bIsActive{i}"),
                        "variableIndex": format!("$variableID[{}]$", var.name),  // $&AVI$
                        "bitIndex": -1,
                        "bindingType": "BINDING_TYPE_VARIABLE"
                    })
                })
                .collect();

            new_variable_binding_set(class_indexes[3], priority, hkx_value!(bindings))
        });
    }

    // RI+4
    one_patches.push({
        StateMachine {
            index: class_indexes[4],
            name: format!("FNIS_Furniture{class_index_0_id}_Behavior").into(),
            start_state_id: 1,               // first_animation_root_state_id
            states: all_state_infos_indexes, // #$!fu$ -> all furniture's hkbStateMachineStateInfo indexes
            wildcard_transitions: class_indexes[5],
            ..Default::default()
        }
        .into_patch(priority)
    });

    // #$RI+5$ hkbStateMachineTransitionInfoArray
    one_patches.push({
        let transitions: Vec<_> = (1_i32..)
            .zip(furniture.animations.iter().zip(&all_classes))
            .map(|(state_id, (anim, classes))| {
                let event_id = format!("$eventID[{}]$", anim.anim_event); // use Nemesis variable

                hkx_value!({
                    "triggerInterval": {
                        "enterEventId": -1,
                        "exitEventId": -1,
                        "enterTime": 0.0,
                        "exitTime": 0.0,
                    },
                    "initiateInterval": {
                        "enterEventId": -1,
                        "exitEventId": -1,
                        "enterTime": 0.0,
                        "exitTime": 0.0,
                    },
                    "transition": classes.blend, // #$:BlendTransition+&bl$
                    "condition": "#0000",
                    "eventId": event_id, // $AE1fu+%fu$
                    "toStateId": state_id, // $1/1$
                    "fromNestedStateId": 0,
                    "toNestedStateId": 0,
                    "priority": 0,
                    "flags": "FLAG_IS_LOCAL_WILDCARD|FLAG_IS_GLOBAL_WILDCARD|FLAG_DISABLE_CONDITION",
                })
            })
            .collect();

        new_class_patch(
            class_indexes[5],
            "hkbStateMachineTransitionInfoArray",
            priority,
            hkx_value!({
                "transitions": transitions,
            }),
        )
    });

    (one_patches, seq_patches, class_indexes[0])
}
