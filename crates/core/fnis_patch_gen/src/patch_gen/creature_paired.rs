//! `pa` and `km` in the list of a creature: the creature plays its part of an animation for two actors.
//!
//! FNIS has no such lines for creatures, so the meaning is d-merge's own, after the kill moves of the game:
//! the creature is the second actor (the tracks `2_...` of the file), as the troll is in
//! `Paired_1HMKillMoveTrollA.hkx`. The first actor, the human, is not added by this: the mod has the
//! same line in its human list too, with the same event and a copy of the file. An Idle with the event `pa_<event>`
//! then starts both: the human plays `pa_<event>`, and the creature `<event>`.
//!
//! ```text
//! FNIS_<mod>_troll_List.txt:  km -D3.0 MyTrollKill my_kill.hkx
//!
//! trollbehavior: KillMoveTrollBehavior (#0216)
//!   states      += state MyTrollKill -> BSSynchronizedClipGenerator (prefix `2_`) -> clip `Animations\<mod>\my_kill.hkx`
//!   wildcards (#0193) += MyTrollKill -> that state (global, as those of the game)
//! ```
//!
//! The clip sends what those of the game send, at the end (`-D`): `2_KillMoveEnd`, `2_KillActor` (only `km`)
//! and `2_PairEnd`; `2_KillMoveStart` at the start (only `km`); and the events of `-T`.
//!
//! The file is also added to the set of `animationsetdatasinglefile.txt` that the creature always has, where
//! the game has those of its own kill moves: without it the creature does not play the animation.
//!
//! Only the creatures whose kill moves are in one state machine of their master behavior are known (see
//! [`kill_move_machine`]). Those with a state machine for each kill move (giant, riekling, ...) and those
//! whose kill moves are in another file (bear, wolf, sabrecat: `quadrupedbehavior.hkx`) are not yet.
use std::borrow::Cow;

use fnis_list::patterns::pair_and_kill::{FNISPairedAndKillAnimation, FNISPairedType};
use hkx_patch::{Literal, hkx_value};

use crate::{
    collect::owned::OwnedFnisInjection,
    patch_gen::{
        Patches, array_of,
        classes::{ClipGenerator, StateInfo, new_clip_trigger_array},
        kill_move::{calculate_hash, new_push_transitions_seq_patch},
        new_class_patch, new_push_events_seq_patch, new_seq_push,
    },
};

/// The state machine of the kill moves of a creature, and its wildcard transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KillMoveMachine {
    pub state_machine: &'static str,
    pub wildcards: &'static str,
    /// The set of `animationsetdatasinglefile.txt` without triggers and conditions. The game has the files of
    /// the kill moves in it.
    pub anim_set: &'static str,
}

/// Of the master behavior of a creature, by the name of its behavior object.
///
/// Read from the behaviors of the game: the `hkbStateMachine` whose states are `BSSynchronizedClipGenerator`s
/// with the prefix `2_`, and whose `wildcardTransitions` go to them on their events.
#[must_use]
pub(crate) const fn kill_move_machine(behavior_object: &str) -> Option<KillMoveMachine> {
    let (state_machine, wildcards, anim_set) = match behavior_object.as_bytes() {
        b"troll" => ("#0216", "#0193", "FullCharacter.txt"),
        b"falmer" => ("#0198", "#0170", "BaseSet.txt"),
        b"spriggan" => ("#0197", "#0198", "FullCharacter.txt"),
        b"draugr" => ("#0346", "#0320", "Draugr_MTSolo.txt"),
        b"hagraven" => ("#0222", "#0204", "FullCharacter.txt"),
        b"frostbitespider" => ("#0180", "#0162", "FullCharacter.txt"),
        b"dwarvensteamcenturion" => ("#0195", "#0176", "Centurion_MTSolo.txt"),
        b"chaurusflyer" => ("#0255", "#0237", "FullCharacter.txt"),
        b"dragon" => ("#1459", "#1460", "FullCharacter.txt"),
        _ => return None,
    };
    Some(KillMoveMachine { state_machine, wildcards, anim_set })
}

/// The events at the end of a kill move of the game, sent by the clip of the second actor.
const KILL_MOVE_END: [&str; 3] = ["2_KillMoveEnd", "2_KillActor", "2_PairEnd"];
const KILL_MOVE_START: &str = "2_KillMoveStart";
const PAIR_END: &str = "2_PairEnd";

/// Into the master behavior of the creature.
pub(super) fn new_creature_paired_patches<'a>(
    animation: &FNISPairedAndKillAnimation<'a>,
    machine: KillMoveMachine,
    owned_data: &'a OwnedFnisInjection,
) -> (Patches<'a>, Patches<'a>) {
    let [state_index, sync_index, clip_index, triggers_index] =
        core::array::from_fn(|_| owned_data.next_class_name_attribute());
    let event = animation.anim_event;
    let priority = owned_data.priority;
    let entry = owned_data.behavior_entry;
    let is_kill_move = animation.kind == FNISPairedType::KilMove;
    // Unique in the state machine. The name of the state is the event, which is unique in the behavior.
    let state_name = owned_data.keep(format!("FNIS_{}_{event}", owned_data.namespace));
    let anim_file = owned_data.keep(format!("Animations\\{}\\{}", owned_data.namespace, animation.anim_file));

    let mut one_patches = vec![];
    let mut seq_patches = vec![];

    // The events of the game are there: d-merge leaves the names of a template as they are.
    let mut events: Vec<Cow<'a, str>> = vec![event.into(), PAIR_END.into()];
    if is_kill_move {
        events.extend([KILL_MOVE_START, KILL_MOVE_END[0], KILL_MOVE_END[1]].map(Cow::Borrowed));
    }
    events.extend(animation.flag_set.triggers.iter().map(|trigger| Cow::Borrowed(trigger.event)));
    seq_patches.extend(new_push_events_seq_patch(
        events,
        entry.master_string_data_index,
        entry.master_behavior_graph_index,
        priority,
    ));
    seq_patches.push(new_seq_push(
        array_of(machine.state_machine, "hkbStateMachine", "states"),
        priority,
        hkx_value!([state_index]),
    ));
    seq_patches.push(new_push_transitions_seq_patch(
        machine.wildcards,
        // The blend of a transition of the game to a kill move would be the same; none is as good: the
        // synchronized clip puts both actors in place.
        "#0000",
        [event],
        [state_name],
        priority,
    ));

    one_patches.push(
        StateInfo {
            index: state_index,
            generator: sync_index,
            name: state_name.into(),
            state_id: calculate_hash(state_name),
            ..Default::default()
        }
        .into_patch(priority),
    );
    one_patches.push(new_class_patch(
        sync_index,
        "BSSynchronizedClipGenerator",
        priority,
        // As those of the troll: the prefix of the tracks of the second actor, and leading.
        hkx_value!({
            "variableBindingSet": "#0000",
            "userData": 0,
            "name": event,
            "pClipGenerator": clip_index,
            "SyncAnimPrefix": "2_",
            "bSyncClipIgnoreMarkPlacement": false,
            "fGetToMarkTime": 0.0,
            "fMarkErrorThreshold": 0.1,
            "bLeadCharacter": true,
            "bReorientSupportChar": true, // as all kill moves of the game have it
            "bApplyMotionFromRoot": false,
            "sAnimationBindingIndex": -1
        }),
    ));
    one_patches.push(
        ClipGenerator {
            index: clip_index,
            name: format!("Paired_{state_name}").into(),
            animation_name: anim_file.into(),
            triggers: triggers_index,
            mode: "MODE_SINGLE_PLAY",
        }
        .into_patch(priority),
    );
    one_patches.push(new_clip_trigger_array(triggers_index, priority, triggers(animation, is_kill_move)));

    (one_patches, seq_patches)
}

fn triggers<'a>(animation: &FNISPairedAndKillAnimation<'a>, is_kill_move: bool) -> Literal<'a> {
    let duration = animation.flag_set.duration;
    let trigger = |event: &str, time: f32| {
        hkx_value!({
            "localTime": time,
            "event": {
                "id": format!("$eventID[{event}]$"),
                "payload": "#0000"
            },
            "relativeToEndOfClip": false,
            "acyclic": false,
            "isAnnotation": false
        })
    };
    let mut values = Vec::new();
    if is_kill_move {
        values.push(trigger(KILL_MOVE_START, 0.0));
    }
    values.extend(animation.flag_set.triggers.iter().map(|t| trigger(t.event, t.time)));
    let ends: &[&str] = if is_kill_move { &KILL_MOVE_END } else { &[PAIR_END] };
    values.extend(ends.iter().map(|event| trigger(event, duration)));
    hkx_value!(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_creatures() {
        let troll = KillMoveMachine { state_machine: "#0216", wildcards: "#0193", anim_set: "FullCharacter.txt" };
        assert_eq!(kill_move_machine("troll"), Some(troll));
        // A state machine for each kill move: not yet.
        assert_eq!(kill_move_machine("giant"), None);
    }
}
