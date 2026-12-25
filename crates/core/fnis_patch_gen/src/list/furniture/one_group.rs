//! The classes of a group, around those of its animations. See [`super`].
use std::borrow::Cow;

use fnis_list::{line::flags::AnimVar, patterns::furniture::FurnitureAnimation};
use hkx_patch::hkx_value;

use crate::{
    collect::owned::OwnedFnisInjection,
    global::mt_behavior::{FNIS_FU_MT_5216, FNIS_GLOBAL_FU_MT_STATE_ID, new_blend_transition},
    havok::{
        Patches, array_of,
        classes::{ModifierGenerator, StateInfo, StateMachine, calculate_hash, new_variable_binding_set},
        new_class_patch, new_seq_push,
    },
    list::furniture::{
        one_anim::{AnimClasses, FurniturePhase, new_furniture_one_anim_patches},
        options::resolve_options,
    },
};

/// The variables (`-AV`) of the whole group: those of its first animation.
///
/// FNIS adds one if an animation of the group lifts the actor (`z` of an `MD` is more than 1): it switches off the foot
/// IK, which would pull the feet back to the ground. (`mdz` in `Check_MRD` and `Finish_Multiline` of
/// `GenerateFNISforUsers.exe` 7.6)
///
/// ```text
/// fu -a Sit   sit.hkx
/// MD 1.5 0 0 40            z is 40: as if the line above had `-AVIbHumanoidFootIKEnable`
/// ```
fn group_anim_vars<'f, 'a>(furniture: &'f FurnitureAnimation<'a>) -> Cow<'f, [AnimVar<'a>]> {
    /// `mt_behavior.xml` has it already.
    const FOOT_IK: &str = "bHumanoidFootIKEnable";

    let of_first = furniture.animations.first().map(|first| first.flag_set.anim_vars.as_slice()).unwrap_or_default();

    let z = |translation: &str| translation.split_whitespace().nth(2).and_then(|z| z.parse::<f32>().ok());
    let mut motions = furniture.animations.iter().flat_map(|animation| &animation.motions);
    let is_lifted = motions.any(|motion| z(&motion.text).is_some_and(|z| z > 1.0));

    if !is_lifted || of_first.iter().any(|var| var.name.eq_ignore_ascii_case(FOOT_IK)) {
        return Cow::Borrowed(of_first);
    }
    let mut anim_vars = of_first.to_vec();
    anim_vars.push(AnimVar { name: FOOT_IK, inverse: true });
    Cow::Owned(anim_vars)
}

/// The patches of one group: `(one, seq, index of the state of the group)`.
///
/// # Note
/// Not yet tested.
///
/// # Target Template
/// `meshes\actors\character\behaviors\mt_behavior.xml`.
pub(super) fn new_furniture_one_group_patches<'a>(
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

    let all_options = resolve_options(furniture);

    for (i, ((animation, classes), options)) in
        furniture.animations.iter().zip(&all_classes).zip(&all_options).enumerate()
    {
        let phase = match i {
            0 => FurniturePhase::Start,
            n if n == total.saturating_sub(1) => FurniturePhase::End(total.saturating_sub(1)),
            n => FurniturePhase::Middle(n),
        };

        let next_event_name = furniture.animations.get(i.saturating_add(1)).map(|next| next.anim_event);

        let (one, seq) = new_furniture_one_anim_patches(
            animation,
            owned_data,
            options,
            phase,
            classes,
            end_anim_state_id,
            next_event_name,
        );

        one_patches.extend(one);
        seq_patches.extend(seq);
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
    let anim_vars = group_anim_vars(furniture);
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

    // $RI
    one_patches.push({
        // `$-ac1|#5220|null$` and `$-ac0|#5221|null$` are always null: FNIS leaves the camera to the animations.

        // #$-AV|%RI+1%|%RI+4%$
        let generator = if anim_vars.is_empty() { class_indexes[4] } else { class_indexes[1] };

        StateInfo {
            index: class_indexes[0],
            generator,
            name: furniture_one_seq_state_name.into(),
            state_id: class_index_0_id, // $1/1$
            ..Default::default()
        }
        .into_patch(priority)
    });

    // <!-- $-AV$ -->
    if !anim_vars.is_empty() {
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
            let inverse_flags: [bool; 5] = core::array::from_fn(|i| anim_vars.get(i).is_some_and(|v| v.inverse));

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

#[cfg(test)]
mod tests {
    use fnis_list::{SyntaxPattern, parse_fnis_list};

    use super::*;

    /// (name, inverse) of the variables of the group
    #[track_caller]
    fn assert_vars(list: &str, expected: &[(&str, bool)]) {
        let list = parse_fnis_list(list).unwrap();
        let [SyntaxPattern::Furniture(furniture)] = list.patterns.as_slice() else { panic!("{list:?}") };
        let anim_vars = group_anim_vars(furniture);
        assert_eq!(anim_vars.iter().map(|var| (var.name, var.inverse)).collect::<Vec<_>>(), expected);
    }

    #[test]
    fn foot_ik_is_off_if_the_actor_is_lifted() {
        assert_vars("fu -a A a.hkx\n+ B b.hkx\nMD 1 0 0 40\n+ -a C c.hkx", &[("bHumanoidFootIKEnable", true)]);
        assert_vars(
            "fu -a,AVbMy A a.hkx\nMD 1 0 0 1.5\n+ B b.hkx\n+ -a C c.hkx",
            &[("bMy", false), ("bHumanoidFootIKEnable", true)],
        );
    }

    #[test]
    fn foot_ik_stays_if_not_lifted_or_set_by_the_list() {
        assert_vars("fu -a A a.hkx\nMD 1 50 0 1\n+ B b.hkx\n+ -a C c.hkx\nMD 1 0 0 -40", &[]);
        assert_vars(
            "fu -a,AVbHumanoidFootIKEnable A a.hkx\nMD 1 0 0 40\n+ B b.hkx\n+ -a C c.hkx",
            &[("bHumanoidFootIKEnable", false)],
        );
    }
}
