//! Two actors in one animation: `pa` and `km` of a list, into `0_master.xml`.
pub(crate) mod creature;
mod kill_move;
mod pair;

use std::borrow::Cow;

use fnis_list::{
    line::{Trigger, flags::FNISAnimFlags},
    patterns::pair_and_kill::{FNISPairedAndKillAnimation, FNISPairedType},
};
use hkx_patch::{Literal, hkx_value};

use self::{kill_move::new_kill_patches, pair::new_pair_patches};
use crate::{
    collect::owned::OwnedFnisInjection,
    errors::FnisPatchGenerationError,
    global::master::{
        FNIS_AA_GLOBAL_AUTO_GEN_2526, FNIS_AA_GLOBAL_AUTO_GEN_2527, FNIS_AA_GLOBAL_AUTO_GEN_2528,
        FNIS_AA_GLOBAL_AUTO_GEN_2529, FNIS_AA_GLOBAL_AUTO_GEN_2530, FNIS_AA_GLOBAL_AUTO_GEN_2532,
        FNIS_AA_GLOBAL_AUTO_GEN_2533, FNIS_AA_GLOBAL_AUTO_GEN_2534,
    },
    havok::{
        Patch,
        classes::{StateInfo, calculate_hash, new_event_array},
        new_class_patch,
    },
    list::{
        OneListPatch,
        anim_set::{new_anim_set_patch, new_kill_move_anim_set_patch},
    },
};

pub(super) fn add<'a>(
    out: &mut OneListPatch<'a>,
    owned_data: &'a OwnedFnisInjection,
    animation: FNISPairedAndKillAnimation<'a>,
) -> Result<(), FnisPatchGenerationError> {
    // NOTE: It seems FNIS doesn't support `_1stperson` kill moves.
    if owned_data.behavior_entry.behavior_object != "character" {
        return creature::add(out, owned_data, &animation);
    }

    let FNISPairedAndKillAnimation { kind, flag_set, anim_file, anim_event, .. } = &animation;

    out.register_file(flag_set.flags, anim_file);
    out.add_trigger_events(flag_set.triggers.iter().chain(&flag_set.triggers2));

    out.anim_set_patches.extend(new_anim_set_patch(owned_data, anim_event, anim_file));
    if *kind == FNISPairedType::KilMove {
        out.anim_set_patches.extend(new_kill_move_anim_set_patch(owned_data, anim_file));
    }

    out.add_to_master(match kind {
        FNISPairedType::KilMove => new_kill_patches(animation, owned_data),
        FNISPairedType::Paired => new_pair_patches(animation, owned_data),
    });
    Ok(())
}

/// What the patches of a paired animation (`pa`, `km`) of two actors have in common.
#[derive(Clone, Copy)]
struct PairedAnimation<'a, 'b> {
    pub animation: &'b FNISPairedAndKillAnimation<'a>,
    /// The new classes, in the order the `$RI+n` comments count them.
    pub class_indexes: &'b [&'a str],
    pub class_index_0_id: i32,
    pub player_event: &'a str,
    /// `pa_<player_event>`
    pub npc_event: &'a str,
    pub player_root_state_name: &'a str,
    pub npc_root_state_name: &'a str,
    /// e.g. `Animations\FNISZoo\back_grab.hkx`
    pub anim_file: &'a str,
    pub flags: FNISAnimFlags,
    pub duration: f32,
    /// The animation objects of each actor. See `AnimObject`.
    pub active_indexes: &'b [&'a str],
    pub passive_indexes: &'b [&'a str],
    pub priority: usize,
}

/// New `hkbStateMachineStateInfo` patch.
/// - `state_name`:  e.g. `Player_FNIS_km{class_index_0_id}`, `Player_FNISpa$1/1$`
///
/// # Note
/// - `enter_notify_events`: #2530 or null
/// - `exit_notify_events`: #2532 or null
#[must_use]
fn make_player_root_state_info_patch<'a>(
    class_index: &'a str,
    generator_index: &'a str,
    flags: FNISAnimFlags,
    priority: usize,
    state_name: &'a str,
) -> Patch<'a> {
    // -ac1|#2530|null
    let enter_notify_events = match flags.contains(FNISAnimFlags::AnimatedCameraSet) {
        true => FNIS_AA_GLOBAL_AUTO_GEN_2530,
        false => "#0000",
    };
    // -ac0|#2532|null
    let exit_notify_events = match flags.contains(FNISAnimFlags::AnimatedCameraReset) {
        true => FNIS_AA_GLOBAL_AUTO_GEN_2532,
        false => "#0000",
    };

    StateInfo {
        index: class_index,
        enter_notify_events,
        exit_notify_events,
        generator: generator_index,
        state_id: calculate_hash(state_name),
        name: state_name.into(), // pa: `$171/2$` km: `$148/2$`
        ..Default::default()
    }
    .into_patch(priority)
}

/// New `hkbStateMachineStateInfo` patch
///
/// - `state_name`:  e.g. `pa_{event_name}`, `pa_$Ekm` -> `pa_back`
///
/// # Note
/// - `enter_notify_events`: index or null or #2526
/// - `exit_notify_events`: `$-h,o|#2528|h|null|o|#2529|#2527$`
#[must_use]
fn make_event_state_info_patch<'a>(
    class_index: &'a str,
    flags: FNISAnimFlags,
    enter_notify_events_index: &'a str,
    generator_index: &'a str,
    priority: usize,
    state_name: impl Into<Cow<'a, str>>,
) -> Patch<'a> {
    let enter_notify_events = if flags.contains(FNISAnimFlags::AnimObjects) {
        enter_notify_events_index
    } else if flags.contains(FNISAnimFlags::HeadTracking) {
        "#0000"
    } else {
        FNIS_AA_GLOBAL_AUTO_GEN_2526
    };
    // $-h,o|#2528|h|null|o|#2529|#2527$
    let exit_notify_events = if flags.contains(FNISAnimFlags::HeadTracking | FNISAnimFlags::AnimObjects) {
        FNIS_AA_GLOBAL_AUTO_GEN_2528
    } else if flags.contains(FNISAnimFlags::HeadTracking) {
        "#0000"
    } else if flags.contains(FNISAnimFlags::AnimObjects) {
        FNIS_AA_GLOBAL_AUTO_GEN_2529
    } else {
        FNIS_AA_GLOBAL_AUTO_GEN_2527
    };

    StateInfo {
        index: class_index,
        enter_notify_events,
        exit_notify_events,
        generator: generator_index,
        name: state_name.into(),
        ..Default::default()
    }
    .into_patch(priority)
}

/// - `state_name`:  e.g. `NPC_FNIS_km{class_index_0_id}`, `NPC_FNISpa$1/1$`
#[must_use]
fn make_npc_root_state_info_patch<'a>(
    class_index: &'a str,
    generator_index: &'a str,
    flags: FNISAnimFlags,
    priority: usize,
    state_name: &'a str,
) -> Patch<'a> {
    // $-ac1|#2534|#2533$
    let enter_notify_events = match flags.contains(FNISAnimFlags::AnimatedCameraSet) {
        true => FNIS_AA_GLOBAL_AUTO_GEN_2534,
        false => FNIS_AA_GLOBAL_AUTO_GEN_2533,
    };
    // $-ac0|#2532|null$
    let exit_notify_events = match flags.contains(FNISAnimFlags::AnimatedCameraReset) {
        true => FNIS_AA_GLOBAL_AUTO_GEN_2532,
        false => "#0000",
    };

    StateInfo {
        index: class_index,
        enter_notify_events,
        exit_notify_events,
        generator: generator_index,
        state_id: calculate_hash(state_name),
        name: state_name.into(),
        ..Default::default()
    }
    .into_patch(priority)
}

#[must_use]
fn new_player_synchronized_clip_generator<'a>(
    class_index: &'a str,
    event: impl Into<Cow<'a, str>>,
    generator_index: &'a str,
    priority: usize,
) -> Patch<'a> {
    new_class_patch(
        class_index,
        "BSSynchronizedClipGenerator",
        priority,
        hkx_value!({
            "variableBindingSet": "#0000",
            "userData": 0,
            "name": event.into(), // $Ekm$ or $Epa$
            "pClipGenerator": generator_index,
            "SyncAnimPrefix": "2_", // <- Important.
            "bSyncClipIgnoreMarkPlacement": false,
            "fGetToMarkTime": 0.0,
            "fMarkErrorThreshold": 0.1,
            "bLeadCharacter": true,
            "bReorientSupportChar": true,
            "bApplyMotionFromRoot": false,
            "sAnimationBindingIndex": -1
        }),
    )
}

#[must_use]
fn new_npc_synchronized_clip_generator<'a>(
    class_index: &'a str,
    event: impl Into<Cow<'a, str>>,
    generator_index: &'a str,
    priority: usize,
) -> Patch<'a> {
    new_class_patch(
        class_index,
        "BSSynchronizedClipGenerator",
        priority,
        hkx_value!({
            "variableBindingSet": "#0000",
            "userData": 0,
            "name": event.into(),
            "pClipGenerator": generator_index,
            "bSyncClipIgnoreMarkPlacement": false,
            "fGetToMarkTime": 0.0,
            "fMarkErrorThreshold": 0.1,
            "bLeadCharacter": false,
            "bReorientSupportChar": true,
            "bApplyMotionFromRoot": false,
            "sAnimationBindingIndex": -1
        }),
    )
}

#[must_use]
fn new_event_property_array<'a>(
    flags: FNISAnimFlags,
    anim_object_indexes: &[&'a str],
    class_index: &'a str,
    priority: usize,
) -> Patch<'a> {
    let mut events = vec![];

    if !flags.contains(FNISAnimFlags::HeadTracking) {
        events.push(hkx_value!({
            "id": 366, // HeadTrackingOff
            "payload": "#0000"
        }));
    };

    // $^ao1$ , $^ao2$
    for anim_object_index in anim_object_indexes {
        // 937: AnimObjLoad
        // 936: AnimObjDraw
        events.extend([937, 936].into_iter().map(|id| {
            hkx_value!({
                "id": id,
                "payload": *anim_object_index
            })
        }));
    }

    new_event_array(class_index, priority, hkx_value!(events))
}

#[must_use]
fn new_values_from_triggers<'a>(event_id: i32, triggers: &[Trigger<'a>]) -> Vec<Literal<'a>> {
    let mut values: Vec<Literal<'_>> = vec![];
    values.push(hkx_value!({
        "localTime": 0.0,
        "event": {
            "id": event_id,
            "payload": "#0000"
        },
        "relativeToEndOfClip": false,
        "acyclic": false,
        "isAnnotation": false
    }));

    values.extend(triggers.iter().map(|Trigger { event, time }| {
        hkx_value!({
            "localTime": *time, // $&TT1$
            "event": {
                "id": format!("$eventID[{event}]$"), // use Nemesis eventID variable. instead of $&TAE1$
                "payload": "#0000"
            },
            "relativeToEndOfClip": false,
            "acyclic": false,
            "isAnnotation": false
        })
    }));

    values
}
