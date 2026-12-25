//! Transitions: on which event a state machine goes to which state.
use hkx_patch::{Literal, hkx_value};

use crate::havok::{Patch, array_of, classes::calculate_hash, new_seq_push};

/// This is a PairedAndKillMove and specific to `character/behaviors/0_master.xml`,
///
/// - `index`: `hkbStateMachineTransitionInfoArray` index. 0_master: `#0789`, mt_behavior: `#4038`
/// - `events`: the actual event names
///   - e.g. `["back_grab", "pa_back_grab"]`
/// - `root_events`:
///   - e.g. `["NPC_FNISkm{}", "Player_FNISkm{}"]`
///
/// # Why is this needed?
/// The array `hkbStateMachineTransitionInfoArray.transitions` links
/// an **animation event (`eventId`)** to the **root state (`toStateId`)**
/// of the state machine.
///
/// This makes it possible to trigger a transition when a kill move event fires.
///
/// ## Mapping
/// | Role   | Example `eventId`       | Example `toStateId` (root state) |
/// |--------|-------------------------|----------------------------------|
/// | NPC    | `back_grab`             | `NPC_FNISkm{}`                   |
/// | Player | `pa_back_grab`          | `Player_FNISkm{}`                |
///
/// This is what FNIS writes, for `pa` as well: `pa_` is the player's.
///
/// ## Flow
/// ```text
/// anim_event (kill move)
///        │
///        ▼
///   eventId (index of hkbSBehaviorStringData.eventNames)
///        │
///        ▼
///   toStateId (root hkbStateMachineInfo.stateId)
///        │
///        ▼
///   Transition executes → state machine moves to correct root state
/// ```
///
/// ## Crash Warning
/// If `eventId` and `toStateId` do not correctly match the root
/// `hkbStateMachineInfo`, the game will **crash instantly**
/// at the moment the animation is played.
pub(crate) fn new_push_transitions_seq_patch<'a, const N: usize>(
    index: &'static str,
    transition_index: &'a str,
    events: [&str; N],
    root_state_names: [&str; N],
    priority: usize,
) -> Patch<'a> {
    let transitions: Vec<_> = events
        .iter()
        .zip(root_state_names.iter().copied())
        .map(|(event_name, root_state_name)| {
            // toStateId must match root_event (NOT the event)
            new_transition(transition_index, event_name, calculate_hash(root_state_name), WILDCARD_FLAGS)
        })
        .collect();

    new_seq_push(array_of(index, "hkbStateMachineTransitionInfoArray", "transitions"), priority, transitions.into())
}

/// Of a transition from any state, also for the state machines above.
pub(crate) const WILDCARD_FLAGS: &str = "FLAG_IS_LOCAL_WILDCARD|FLAG_IS_GLOBAL_WILDCARD|FLAG_DISABLE_CONDITION";

/// An element of `hkbStateMachineTransitionInfoArray.transitions`.
///
/// `effect`: `hkbBlendingTransitionEffect` or null.
pub(crate) fn new_transition<'a>(
    effect: &'a str,
    event_name: &str,
    to_state_id: i32,
    flags: &'static str,
) -> Literal<'a> {
    hkx_value!({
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
        "transition": effect,
        "condition": "#0000",
        // eventId is Nemesis variable, derived from `event_name`
        "eventId": format!("$eventID[{event_name}]$"),
        "toStateId": to_state_id,
        "fromNestedStateId": 0,
        "toNestedStateId": 0,
        "priority": 0,
        "flags": flags
    })
}
