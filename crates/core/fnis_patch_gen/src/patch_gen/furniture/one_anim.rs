//! To learn the additional method, "FNIS Behavior SE 7.6\tools\GenerateFNIS_for_Users\templates\mt_behavior_TEMPLATE.txt"
//!
//! How to read it: see [`super`].
use std::borrow::Cow;

use fnis_list::combinator::{
    Trigger,
    flags::{AnimVar, FNISAnimFlags},
    fnis_animation::FNISAnimation,
};
use hkx_patch::{Literal, hkx_value};

use crate::{
    collect::owned::OwnedFnisInjection,
    patch_gen::{
        Patch, Patches, array_of,
        classes::{
            ClipGenerator, ModifierGenerator, NULL, StateInfo, anim_object_events, new_anim_object,
            new_clip_trigger_array, new_event_array, new_variable_binding_set,
        },
        furniture::options::AnimOptions,
        kill_move::calculate_hash,
        new_class_patch, new_push_events_seq_patch, new_seq_push,
    },
};

/// Represents the phase of a Furniture animation sequence as defined in FNIS.
///
/// According to *FNIS_modders.pdf*, Furniture animations require at least four
/// animations forming a special sequence:
///
/// FNIS TEMPLATE.txt block
/// - `-F`(First): Start of the Furniture syntax sequence
/// - (middle entries): Continuation of the Furniture sequence
/// - `-L`(Last): End of the Furniture syntax sequence
///
/// This enum is used to identify which phase of the sequence is currently being processed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FurniturePhase {
    /// The first phase of the Furniture animation sequence (`-F`).
    Start,

    /// A middle phase of the Furniture sequence.
    /// Contains an index (e.g., `Middle(1)`, `Middle(2)`).
    Middle(usize),

    /// The final phase of the Furniture animation sequence (`-L`).
    /// Contains an index
    End(usize),
}

/// The classes of one animation of a sequence.
pub(super) struct AnimClasses<'a> {
    /// The new classes, in the order the `$RI+n` comments count them.
    pub indexes: [&'a str; 9],
    /// The blend into this animation. See `new_blend_transition`.
    pub blend: &'a str,
}

/// Creates JSON patches for a single Furniture animation, depending on its phase.
///
/// - `options`: what the animation does when it starts and ends
///
/// # Target Template
/// `meshes\actors\character\behaviors\mt_behavior.xml`.
pub(super) fn new_furniture_one_anim_patches<'a>(
    animation: &FNISAnimation<'a>,
    owned_data: &'a OwnedFnisInjection,
    options: &AnimOptions<'a>,
    current_phase: FurniturePhase,
    &AnimClasses { indexes: class_indexes, blend }: &AnimClasses<'a>,
    end_anim_state_id: i32,
    next_event_name: Option<&'a str>,
) -> (Patches<'a>, Patches<'a>) {
    let namespace = &owned_data.namespace;
    let priority = owned_data.priority;
    let flags = animation.flag_set.flags;
    let event_name = animation.anim_event;

    // FNIS gives those of the first animation to the whole group. See `new_furniture_one_group_patches`.
    let anim_vars = match current_phase {
        FurniturePhase::Start => &[],
        FurniturePhase::Middle(_) | FurniturePhase::End(_) => animation.flag_set.anim_vars.as_slice(),
    };

    // NOTE: Must be 1 file unique ID
    let class_index_0_id = calculate_hash(class_indexes[0]);

    let anim_file = format!("Animations\\{namespace}\\{}", animation.anim_file); // Animations\\$Foa$

    let mut one_patches = vec![];
    let mut seq_patches = vec![];

    seq_patches.extend({
        let mut events: Vec<Cow<'a, str>> = if matches!(current_phase, FurniturePhase::End(_)) {
            vec![event_name.into(), format!("{}_DONE", event_name).into()]
        } else {
            vec![event_name.into()]
        };
        // The clip sends the events of `-T` (see `new_values_from_triggers`), so the behavior must have them:
        // FNIS adds them to `eventNames` too (`$aae$` of `mt_behavior_TEMPLATE.txt`).
        events.extend(animation.flag_set.triggers.iter().map(|trigger| Cow::Borrowed(trigger.event)));

        new_push_events_seq_patch(events, "#0083", "#0085", priority)
    });
    if !animation.flag_set.anim_vars.is_empty() {
        seq_patches.extend(new_push_values_seq_patch(
            &animation.flag_set.anim_vars,
            "#0083",
            "#0084",
            "#0085",
            priority,
        ));
    }

    // Associate the number of times an assigned index occurs with the name of the AnimObject at that time, and use this association to reference the eventID.
    // e.g. (#FNIS$1, 1)
    let mut anim_object_indexes = Vec::with_capacity(options.loads.len());
    one_patches.extend(options.loads.iter().map(|name| {
        let new_anim_object_index = owned_data.next_class_name_attribute();
        anim_object_indexes.push(new_anim_object_index);

        // One anim object
        new_anim_object(new_anim_object_index, name, priority)
    }));

    let enter_events = new_enter_events(options, flags, &anim_object_indexes);
    let exit_events = new_exit_events(options, flags, current_phase);

    // $RI
    one_patches.push({
        // $-o+|#%RI+1%|h-|#%RI+1%|ac1|#%RI+1%|null$
        let enter_notify_events = if enter_events.is_empty() { NULL } else { class_indexes[1] };
        // $-o-|#%RI+2%|h+|#%RI+2%|F|#%RI+2%|ac0|#%RI+2%|null$
        let exit_notify_events = if exit_events.is_empty() { NULL } else { class_indexes[2] };

        // $-F|#%RI+3%|L|null|#%:FuTransExit%$
        let transition = if matches!(current_phase, FurniturePhase::End(_)) {
            "#0000"
        } else {
            // first phase $RI+3
            class_indexes[3] // `#%:FuTransExit` only matched two entries within mt_behavior, both pointing to RI+3.
        };

        // #$-AV|%RI+4%|%RI+7%$
        let generator = if anim_vars.is_empty() { class_indexes[7] } else { class_indexes[4] };

        // Actually, since this comes in as 1, 2, 3... every sequence, it seems fine to reuse the same stateId.
        // one FNIS_List.txt
        // - fu syntax: 1, 2, 3
        // - fu syntax: 1, 2, 3
        let state_id = match current_phase {
            FurniturePhase::Start => 1,
            FurniturePhase::Middle(i) | FurniturePhase::End(i) => i.saturating_add(1) as i32,
        };

        StateInfo {
            index: class_indexes[0],
            enter_notify_events,
            exit_notify_events,
            transitions: transition,
            generator,
            name: event_name.into(),
            state_id, // $1+.fu$
        }
        .into_patch(priority)
    });
    // $RI+1
    if !enter_events.is_empty() {
        one_patches.push(new_event_array(class_indexes[1], priority, hkx_value!(enter_events)));
    }
    // $RI+2
    if !exit_events.is_empty() {
        one_patches.push(new_event_array(class_indexes[2], priority, hkx_value!(exit_events)));
    }

    // #$RI+3$ hkbStateMachineTransitionInfoArray
    one_patches.push(new_class_patch(
        class_indexes[3],
        "hkbStateMachineTransitionInfoArray",
        priority,
        hkx_value!({
            "transitions": [
                {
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
                    "transition": blend, // #$:BlendTransition+&bl$
                    "condition": "#0000",
                    "eventId": 152, // IdleChairExitStart

                    // Last index of the sequence. (e.g., len 4 is 4. However,
                    // we use the hash of the last seq state class index here.)
                    "toStateId": end_anim_state_id, // $&fu$
                    "fromNestedStateId": 0,
                    "toNestedStateId": 0,
                    "priority": 0,
                    "flags": "FLAG_DISABLE_CONDITION",
                }
            ],
        }),
    ));

    // Skip to RI+7 if non use anim_vars
    if !anim_vars.is_empty() {
        // RI+4
        one_patches.push(
            ModifierGenerator {
                index: class_indexes[4],
                name: "IdleMesmerizes_MG".into(),
                modifier: class_indexes[5],
                generator: class_indexes[7],
            }
            .into_patch(priority),
        );

        // #RI+5
        one_patches.push({
            let inverse_flags: [bool; 5] = core::array::from_fn(|i| anim_vars.get(i).is_some_and(|v| v.inverse));

            new_class_patch(
                class_indexes[5],
                "BSIsActiveModifier",
                priority,
                hkx_value!({
                    "variableBindingSet": class_indexes[6],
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
            let bindings: Vec<_> = anim_vars
                .iter()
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

            new_variable_binding_set(class_indexes[6], priority, hkx_value!(bindings))
        });
    }

    // #$RI+7$  hkbClipGenerator
    one_patches.push({
        //  $-F|IdleBlessingKneelEnter|FNISCG_%BI%$
        //
        // The meaning of this template block is:
        // - first: `IdleBlessingKneelEnter`
        // - 2nd: `FNISCG_1`
        // - 3rd: `FNISCG_2`
        //
        // NOTE: Even when the fu syntax appeared twice within a single list, the names did not duplicate.
        // Therefore, it seems necessary to make them unique per file.
        let name = match current_phase {
            FurniturePhase::Start => Cow::Borrowed("IdleBlessingKneelEnter"),
            FurniturePhase::Middle(_) | FurniturePhase::End(_) => format!("FNISCG_{class_index_0_id}").into(),
        };

        // $-L|#%RI+8%|a|#%RI+8%|T|#%RI+8%|null$
        let triggers_index = if matches!(current_phase, FurniturePhase::End(_))
            || flags.contains(FNISAnimFlags::Acyclic)
            || !animation.flag_set.triggers.is_empty()
        {
            class_indexes[8]
        } else {
            "#0000"
        };

        // $-a|MODE_SINGLE_PLAY|MODE_LOOPING$
        let mode = if flags.contains(FNISAnimFlags::Acyclic) { "MODE_SINGLE_PLAY" } else { "MODE_LOOPING" };

        ClipGenerator {
            index: class_indexes[7],
            name,
            animation_name: anim_file.into(), // Animations\\Ffu$
            triggers: triggers_index,
            mode,
        }
        .into_patch(priority)
    });
    one_patches.push({
        let triggers =
            new_values_from_triggers(flags, &animation.flag_set.triggers, event_name, next_event_name, current_phase);

        new_clip_trigger_array(class_indexes[8], priority, hkx_value!(triggers))
    });

    (one_patches, seq_patches)
}

/// `$RI+1$`: what the animation sends when it starts.
#[must_use]
fn new_enter_events<'a>(
    options: &AnimOptions<'a>,
    flags: FNISAnimFlags,
    anim_object_indexes: &[&'a str],
) -> Vec<Literal<'a>> {
    // $^ao$
    let mut events: Vec<_> = anim_object_events(anim_object_indexes).collect();

    // $-h-$
    if options.head_tracking_off {
        events.push(hkx_value!({
            "id": 20, // HeadTrackingOff
            "payload": "#0000"
        }));
    }

    // $-ac1$
    if flags.contains(FNISAnimFlags::AnimatedCameraSet) {
        events.push(hkx_value!({
            "id": 461, // StartAnimatedCamera
            "payload": "#1978"
        }));
    }

    events
}

/// `$RI+2$`: what the animation sends when it ends.
#[must_use]
fn new_exit_events<'a>(
    options: &AnimOptions<'a>,
    flags: FNISAnimFlags,
    current_phase: FurniturePhase,
) -> Vec<Literal<'a>> {
    let events = [
        (options.unequips, 165),                                   // $-o-$ AnimObjectUnequip
        (options.head_tracking_on, 18),                            // $-h+$ HeadTrackingOn
        (matches!(current_phase, FurniturePhase::Start), 14),      // $-F$ IdleChairSitting
        (flags.contains(FNISAnimFlags::AnimatedCameraReset), 462), // $-ac0$ EndAnimatedCamera
    ];

    events
        .into_iter()
        .filter(|&(sends, _)| sends)
        .map(|(_, id)| {
            hkx_value!({
                "id": id,
                "payload": "#0000"
            })
        })
        .collect()
}

#[must_use]
fn new_values_from_triggers<'a>(
    flags: FNISAnimFlags,
    triggers: &[Trigger<'a>],
    current_event_name: &'a str,
    next_event_name: Option<&'a str>,
    current_phase: FurniturePhase,
) -> Vec<Literal<'a>> {
    let mut values: Vec<Literal> = vec![];
    values.extend(triggers.iter().map(|Trigger { event, time }| {
        hkx_value!({
            "localTime": *time, // $&TT$
            "event": {
                "id": format!("$eventID[{event}]$"), // use Nemesis eventID variable. instead of $&TAE$
                "payload": "#0000"
            },
            // $&TT-$: `-0.5` is half a second before the end.
            "relativeToEndOfClip": time.is_sign_negative(),
            "acyclic": false,
            "isAnnotation": false
        })
    }));

    // `$-L$` <- When Furniture seq is last
    if matches!(current_phase, FurniturePhase::End(_)) {
        // "$AE1fug+&fug$", "5"
        values.push(hkx_value!({
            "localTime": -0.05,
            "event": {
                "id": 130, // IdleForceDefaultState
                "payload": "#0000"
            },
            "relativeToEndOfClip": true,
            "acyclic": false,
            "isAnnotation": false
        }));
        values.push(hkx_value!({
            "localTime": -0.2,
            "event": {
                "id": format!("$eventID[{current_event_name}_DONE]$"), // DONE AnimEvent: $AE1fug+&fug$ (Need: seq last event + _DONE suffix)
                "payload": "#0000"
            },
            "relativeToEndOfClip": true,
            "acyclic": false,
            "isAnnotation": false
        }));
        values.push(hkx_value!({
            "localTime": -0.2,
            "event": {
                "id": 5, // IdleFurnitureExit
                "payload": "#0000"
            },
            "relativeToEndOfClip": true,
            "acyclic": false,
            "isAnnotation": false
        }));
    }

    // `$-a$`, an `else if` of `$-L$`: an animation that plays once goes on to the next one when it ends.
    if flags.contains(FNISAnimFlags::Acyclic)
        && let Some(next_event_name) = next_event_name
    {
        values.push(hkx_value!({
            "localTime": -0.3,
            "event": {
                "id": format!("$eventID[{next_event_name}]$"), // next AnimEvent: $AE1fu+1/1$
                "payload": "#0000"
            },
            "relativeToEndOfClip": true,
            "acyclic": false,
            "isAnnotation": false
        }));
    }

    values
}

/// This variable likely needs to be registered below.
/// - `hkbBehaviorGraphStringData.variableNames`
/// - `hkbVariableValueSet.wordVariableValues`
/// - `hkbBehaviorGraphData.variableInfos`(as [i32])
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
