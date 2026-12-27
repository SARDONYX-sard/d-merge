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
//! The other creatures get a state of their own beside that of the kill moves of the game (see [`KillMoveHost`]):
//!
//! ```text
//! giantbehavior: GiantBaseBehavior (#0770)
//!   states += state MyGiantKill -> modifier (`bIsSynced` while active) -> state machine with one state,
//!             and the wildcard MyGiantKill -> clip, as above
//! ```
//!
//! - Those with a state machine for each kill move: giant, riekling, ...
//! - Those whose kill moves are in `quadrupedbehavior.hkx`: bear, wolf, sabrecat.
//! - The falmer: other mods replace the state machine of its kill moves. `FlinchingSSE` points
//!   `FalmerPairedKill_State` to a copy of its own, and what was added to that of the game is never reached.
use std::borrow::Cow;

use fnis_list::patterns::pair_and_kill::{FNISPairedAndKillAnimation, FNISPairedType};
use hkx_patch::{Literal, hkx_value};

use crate::{
    collect::owned::OwnedFnisInjection,
    errors::FnisPatchGenerationError,
    havok::{
        Patch, Patches, array_of,
        classes::{
            ClipGenerator, ModifierGenerator, NULL, StateInfo, StateMachine, calculate_hash, new_blend,
            new_clip_trigger_array, new_event_array, new_variable_binding_set,
        },
        graph_data::new_push_events_seq_patch,
        new_class_patch, new_seq_push,
        transition::{WILDCARD_FLAGS, new_push_transitions_seq_patch, new_transition},
    },
    list::{OneListPatch, anim_set::new_creature_anim_set_patch},
};

pub(super) fn add<'a>(
    out: &mut OneListPatch<'a>,
    owned_data: &'a OwnedFnisInjection,
    animation: &FNISPairedAndKillAnimation<'a>,
) -> Result<(), FnisPatchGenerationError> {
    let Some(kill_moves) = creature_kill_moves(owned_data.behavior_entry.behavior_object) else {
        return Err(FnisPatchGenerationError::UnsupportedPairAndKillMoveForCreature {
            path: owned_data.to_list_path(),
        });
    };

    out.register_file(animation.flag_set.flags, animation.anim_file);
    out.anim_set_patches.extend(new_creature_anim_set_patch(owned_data, kill_moves.anim_set, animation.anim_file));

    let patches = new_creature_paired_patches(animation, kill_moves.place, owned_data);
    if let KillMovePlace::Host(KillMoveHost { behavior: Some(nested), .. }) = kill_moves.place {
        // The master behavior is what the game and scripts talk to: it needs the events too.
        out.events.insert(Cow::Borrowed(animation.anim_event));
        out.add_trigger_events(&animation.flag_set.triggers);

        let (one, seq) = patches;
        out.nested_behavior_patches.push((nested, one, seq));
    } else {
        out.add_to_master(patches);
    }
    Ok(())
}

/// Where a creature gets its paired animations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CreatureKillMoves {
    /// The set of `animationsetdatasinglefile.txt` without triggers and conditions. The game has the files of
    /// the kill moves in it.
    pub anim_set: &'static str,
    pub place: KillMovePlace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KillMovePlace {
    Machine(KillMoveMachine),
    Host(KillMoveHost),
}

/// The state machine of all kill moves of a creature, and its wildcard transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KillMoveMachine {
    pub state_machine: &'static str,
    pub wildcards: &'static str,
}

/// The state machine that has the state of the kill moves of the game. Each animation gets a state beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KillMoveHost {
    pub state_machine: &'static str,
    /// The state after it, on `pairedStop`: that of the kill moves of the game.
    pub exit_state_id: i32,
    /// The events of the state of the game, when it is entered and left.
    pub enter_events: &'static [&'static str],
    pub exit_events: &'static [&'static str],
    /// If it is not in the master behavior.
    pub behavior: Option<&'static NestedBehavior>,
}

/// A behavior that the master behavior of a creature refers to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NestedBehavior {
    /// e.g. `meshes/actors/bear/behaviors/quadrupedbehavior.bin`
    pub template: &'static str,
    /// `hkbBehaviorGraphStringData`
    pub string_data_index: &'static str,
    /// `hkbBehaviorGraphData`
    pub behavior_graph_index: &'static str,
}

static BEAR: NestedBehavior = NestedBehavior {
    template: "meshes/actors/bear/behaviors/quadrupedbehavior.bin",
    string_data_index: "#0078",
    behavior_graph_index: "#0080",
};
static SABRECAT: NestedBehavior = NestedBehavior {
    template: "meshes/actors/sabrecat/behaviors/quadrupedbehavior.bin",
    string_data_index: "#0078",
    behavior_graph_index: "#0080",
};
static WOLF: NestedBehavior = NestedBehavior {
    template: "meshes/actors/canine/behaviors wolf/quadrupedbehavior.bin",
    string_data_index: "#0079",
    behavior_graph_index: "#0081",
};

/// Of a creature, by the name of its behavior object. Read from the behaviors of the game:
///
/// - `machine`: the `hkbStateMachine` whose states are `BSSynchronizedClipGenerator`s with the prefix `2_`, and
///   whose `wildcardTransitions` go to them on their events.
/// - `host`: the `hkbStateMachine` above it, with the state of the kill moves.
#[must_use]
pub(crate) const fn creature_kill_moves(behavior_object: &str) -> Option<CreatureKillMoves> {
    const FULL: &str = "FullCharacter.txt";
    const RAGDOLL: &[&str] = &["AddRagdollToWorld"];
    const PAIR_END: &[&str] = &["PairEnd"];

    const fn machine(state_machine: &'static str, wildcards: &'static str) -> KillMovePlace {
        KillMovePlace::Machine(KillMoveMachine { state_machine, wildcards })
    }
    const fn host(
        state_machine: &'static str,
        exit_state_id: i32,
        enter_events: &'static [&'static str],
        exit_events: &'static [&'static str],
        behavior: Option<&'static NestedBehavior>,
    ) -> KillMovePlace {
        KillMovePlace::Host(KillMoveHost { state_machine, exit_state_id, enter_events, exit_events, behavior })
    }

    let (anim_set, place) = match behavior_object.as_bytes() {
        b"troll" => (FULL, machine("#0216", "#0193")),
        b"spriggan" => (FULL, machine("#0197", "#0198")),
        b"draugr" => ("Draugr_MTSolo.txt", machine("#0346", "#0320")),
        b"hagraven" => (FULL, machine("#0222", "#0204")),
        b"frostbitespider" => (FULL, machine("#0180", "#0162")),
        b"dwarvensteamcenturion" => ("Centurion_MTSolo.txt", machine("#0195", "#0176")),
        b"chaurusflyer" => (FULL, machine("#0255", "#0237")),
        b"dragon" => (FULL, machine("#1459", "#1460")),
        b"falmer" => {
            ("BaseSet.txt", host("#1294", 2, &["HeadTrackingOff", "AddRagdollToWorld"], &["returnToDefault"], None))
        }
        b"giant" => (FULL, host("#0770", 0, RAGDOLL, PAIR_END, None)),
        b"benthiclurker" => ("Base.txt", host("#0683", 0, RAGDOLL, PAIR_END, None)),
        b"riekling" => ("Root.txt", host("#0728", 2, &[], PAIR_END, None)),
        b"scrib" => ("default.txt", host("#0578", 0, &[], PAIR_END, None)),
        b"boarriekling" => ("defaultSet.txt", host("#0548", 0, &[], PAIR_END, None)),
        b"dwarvenballistacenturion" => ("base.txt", host("#0475", 0, &[], PAIR_END, None)),
        b"vampirebrute" => (FULL, host("#0487", 0, &[], PAIR_END, None)),
        b"bear" => (FULL, host("#0511", 0, RAGDOLL, PAIR_END, Some(&BEAR))),
        b"sabrecat" => (FULL, host("#0607", 0, RAGDOLL, PAIR_END, Some(&SABRECAT))),
        b"wolf" => (FULL, host("#0739", 0, RAGDOLL, PAIR_END, Some(&WOLF))),
        _ => return None,
    };
    Some(CreatureKillMoves { anim_set, place })
}

/// The events at the end of a kill move of the game, sent by the clip of the second actor.
const KILL_MOVE_END: [&str; 3] = ["2_KillMoveEnd", "2_KillActor", "2_PairEnd"];
const KILL_MOVE_START: &str = "2_KillMoveStart";
const PAIR_END: &str = "2_PairEnd";

/// Sent by the game to both actors, when the animation is over or broken off.
const PAIRED_STOP: [&str; 2] = ["pairedStop", "2_pairedStop"];

/// Into the behavior with the kill moves of the creature: its master behavior, or [`KillMoveHost::behavior`].
fn new_creature_paired_patches<'a>(
    animation: &FNISPairedAndKillAnimation<'a>,
    place: KillMovePlace,
    owned_data: &'a OwnedFnisInjection,
) -> (Patches<'a>, Patches<'a>) {
    let [state_index, sync_index, clip_index, triggers_index] =
        core::array::from_fn(|_| owned_data.next_class_name_attribute());
    let event = animation.anim_event;
    let priority = owned_data.priority;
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
    let entry = owned_data.behavior_entry;
    let (string_data, behavior_graph) = match place {
        KillMovePlace::Host(KillMoveHost { behavior: Some(nested), .. }) => {
            (nested.string_data_index, nested.behavior_graph_index)
        }
        _ => (entry.master_string_data_index, entry.master_behavior_graph_index),
    };
    match place {
        KillMovePlace::Machine(machine) => {
            seq_patches.push(new_seq_push(
                array_of(machine.state_machine, "hkbStateMachine", "states"),
                priority,
                hkx_value!([state_index]),
            ));
            seq_patches.push(new_push_transitions_seq_patch(
                machine.wildcards,
                // The blend of a transition of the game to a kill move would be the same; none is as good: the
                // synchronized clip puts both actors in place.
                NULL,
                [event],
                [state_name],
                priority,
            ));
        }
        KillMovePlace::Host(host) => {
            events.extend(host.enter_events.iter().chain(host.exit_events).chain(&PAIRED_STOP).map(|&e| e.into()));
            let host_state = new_host_state(&mut one_patches, host, state_index, state_name, event, owned_data);
            seq_patches.push(new_seq_push(
                array_of(host.state_machine, "hkbStateMachine", "states"),
                priority,
                hkx_value!([host_state]),
            ));
        }
    }
    seq_patches.extend(new_push_events_seq_patch(events, string_data, behavior_graph, priority));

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

/// The state of one animation in [`KillMoveHost::state_machine`], and the state machine with `clip_state` in it.
/// Returns the index of the state.
fn new_host_state<'a>(
    patches: &mut Patches<'a>,
    host: KillMoveHost,
    clip_state: &'a str,
    state_name: &'a str,
    event: &'a str,
    owned_data: &'a OwnedFnisInjection,
) -> &'a str {
    let priority = owned_data.priority;
    let [
        host_state,
        enter_events,
        exit_events,
        exit_transitions,
        exit_blend,
        modifier_generator,
        modifier,
        bindings,
        machine,
        wildcards,
    ] = core::array::from_fn(|_| owned_data.next_class_name_attribute());

    let event_array = |index: &'a str, events: &[&str]| {
        let events: Vec<_> =
            events.iter().map(|event| hkx_value!({ "id": format!("$eventID[{event}]$"), "payload": NULL })).collect();
        new_event_array(index, priority, hkx_value!(events))
    };
    let enter_notify_events = if host.enter_events.is_empty() { NULL } else { enter_events };
    if !host.enter_events.is_empty() {
        patches.push(event_array(enter_events, host.enter_events));
    }
    patches.push(event_array(exit_events, host.exit_events));

    let host_state_name = owned_data.keep(format!("{state_name}_Paired"));
    patches.push(
        StateInfo {
            index: host_state,
            generator: modifier_generator,
            name: host_state_name.into(),
            state_id: calculate_hash(host_state_name),
            enter_notify_events,
            exit_notify_events: exit_events,
            transitions: exit_transitions,
        }
        .into_patch(priority),
    );
    patches.push(new_blend(exit_blend, format!("{state_name}_ExitBlend").into(), 0.2, priority));
    let exits: Vec<_> = PAIRED_STOP
        .iter()
        .map(|event| new_transition(exit_blend, event, host.exit_state_id, "FLAG_DISABLE_CONDITION"))
        .collect();
    patches.push(new_transition_array(exit_transitions, priority, hkx_value!(exits)));

    // The game wants to know that the actor is synchronized. The quadrupeds also take their feet off the ground.
    patches.push(
        ModifierGenerator {
            index: modifier_generator,
            name: format!("{state_name}_ModGen").into(),
            modifier,
            generator: machine,
        }
        .into_patch(priority),
    );
    patches.push(new_class_patch(
        modifier,
        "BSIsActiveModifier",
        priority,
        hkx_value!({
            "variableBindingSet": bindings,
            "userData": 2,
            "name": format!("{state_name}_ActiveModifier"),
            "enable": true,
            "bIsActive0": false,
            "bInvertActive0": false,
            "bIsActive1": false,
            "bInvertActive1": true,
            "bIsActive2": false,
            "bInvertActive2": false,
            "bIsActive3": false,
            "bInvertActive3": false,
            "bIsActive4": false,
            "bInvertActive4": false
        }),
    ));
    let variables: &[_] = match host.behavior {
        Some(_) => &[("bIsActive0", "bIsSynced"), ("bIsActive1", "bFootIKEnable")],
        None => &[("bIsActive0", "bIsSynced")],
    };
    let variables: Vec<_> = variables
        .iter()
        .map(|&(member, variable)| {
            hkx_value!({
                "memberPath": member,
                "variableIndex": format!("$variableID[{variable}]$"),
                "bitIndex": -1,
                "bindingType": "BINDING_TYPE_VARIABLE"
            })
        })
        .collect();
    patches.push(new_variable_binding_set(bindings, priority, hkx_value!(variables)));

    patches.push(
        StateMachine {
            index: machine,
            name: format!("{state_name}_Behavior").into(),
            states: vec![clip_state],
            start_state_id: calculate_hash(state_name),
            wildcard_transitions: wildcards,
            ..Default::default()
        }
        .into_patch(priority),
    );
    // Global: the state machines above go down to it on the event.
    let enter = new_transition(NULL, event, calculate_hash(state_name), WILDCARD_FLAGS);
    patches.push(new_transition_array(wildcards, priority, hkx_value!([enter])));

    host_state
}

fn new_transition_array<'a>(index: &'a str, priority: usize, transitions: Literal<'a>) -> Patch<'a> {
    new_class_patch(index, "hkbStateMachineTransitionInfoArray", priority, hkx_value!({ "transitions": transitions }))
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
        let machine = KillMoveMachine { state_machine: "#0216", wildcards: "#0193" };
        assert_eq!(creature_kill_moves("troll").map(|moves| moves.place), Some(KillMovePlace::Machine(machine)));
        assert!(matches!(creature_kill_moves("giant").map(|moves| moves.place), Some(KillMovePlace::Host(_))));
        // The game has no kill moves of it.
        assert_eq!(creature_kill_moves("chicken"), None);
    }
}
