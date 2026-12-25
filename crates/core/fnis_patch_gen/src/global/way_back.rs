//! The way back from the state of an FNIS mod to that of the creature, at the end of an animation.
//!
//! The last clip of a mod sends the event that is first in `eventNames` of `FNIS_<mod>_Behavior.hkx`. In most creatures
//! the transition on it is a global wildcard, so it also leaves a state beside the state machine that it is in. In
//! those here it is only a local one: the creature stayed in the state of the mod, and as a state machine does not
//! enter the state again that it is in, the same animation could not be played twice in a row.
//!
//! The templates of FNIS (`FNIS Creature Pack`, `*_TEMPLATE.txt`) differ from the game in this: they have the flag
//! `FLAG_IS_GLOBAL_WILDCARD`, and for two creatures an event of their own, `FNISDefault`.
use hkx_patch::{Edit, hkx_value};

use crate::{
    generated_behaviors::{BehaviorEntry, CREATURES, SKELETONS},
    havok::{
        Patch, array_of,
        graph_data::new_push_events_seq_patch,
        new_seq_push,
        transition::{WILDCARD_FLAGS, new_transition},
    },
    patches::BehaviorPatchesMap,
};

const TRANSITIONS: (&str, &str) = ("hkbStateMachineTransitionInfoArray", "transitions");

/// The wildcard transition of the game that FNIS makes global.
struct WayBack {
    behavior_object: &'static str,
    /// `hkbStateMachineTransitionInfoArray`
    wildcards: &'static str,
    /// In `transitions`.
    position: usize,
    /// All of them, as a patch sets the whole field.
    flags: &'static str,
}

const NESTED_FLAGS: &str =
    "FLAG_TO_NESTED_STATE_ID_IS_VALID|FLAG_IS_LOCAL_WILDCARD|FLAG_IS_GLOBAL_WILDCARD|FLAG_DISABLE_CONDITION";
const NESTED_DELAYED_FLAGS: &str = "FLAG_TO_NESTED_STATE_ID_IS_VALID|FLAG_IS_LOCAL_WILDCARD|FLAG_IS_GLOBAL_WILDCARD|FLAG_DISABLE_CONDITION|FLAG_DELAY_STATE_CHANGE";

const fn way_back(
    behavior_object: &'static str,
    wildcards: &'static str,
    position: usize,
    flags: &'static str,
) -> WayBack {
    WayBack { behavior_object, wildcards, position, flags }
}

const WAYS_BACK: [WayBack; 15] = [
    // on `returnToDefault`
    way_back("atronachflame", "#0166", 0, WILDCARD_FLAGS),
    way_back("horse", "#0180", 1, WILDCARD_FLAGS),
    way_back("spriggan", "#0194", 0, WILDCARD_FLAGS),
    way_back("troll", "#0271", 4, WILDCARD_FLAGS),
    way_back("vampirebrute", "#0153", 1, WILDCARD_FLAGS),
    way_back("dwarvenspider", "#0143", 2, NESTED_FLAGS),
    way_back("frostbitespider", "#0155", 3, NESTED_DELAYED_FLAGS),
    // on `idleReturnToDefault`
    way_back("vampirelord", "#0172", 0, WILDCARD_FLAGS),
    way_back("werewolfbeast", "#0184", 0, WILDCARD_FLAGS),
    // on `ReturnDefaultState`
    way_back("hare", "#0135", 3, WILDCARD_FLAGS),
    way_back("slaughterfish", "#0129", 1, WILDCARD_FLAGS),
    // on `forceFurnExit`
    way_back("dwarvenballistacenturion", "#0180", 1, WILDCARD_FLAGS),
    way_back("dwarvenspherecenturion", "#0176", 1, WILDCARD_FLAGS),
    way_back("dwarvensteamcenturion", "#0173", 1, WILDCARD_FLAGS),
    way_back("hmdaedra", "#0167", 0, WILDCARD_FLAGS),
];

/// The event that the behaviors of mods for these creatures end with. The game does not have it.
const FNIS_DEFAULT: &str = "FNISDefault";

/// `(behavior object, wildcards, effect)`. The effect is `DefaultBlendFromAnimationDriven`; the state is 0.
const WITH_FNIS_DEFAULT: [(&str, &str, &str); 2] = [("chaurus", "#0171", "#0174"), ("dwarvenspider", "#0143", "#0148")];

/// Adds it to each creature that a mod has animations for, once.
///
/// Of the lowest priority: what a mod sets there itself stays.
pub(crate) fn add_ways_back(patches: &mut BehaviorPatchesMap<'_>) {
    let mut add = |behavior_object: &str, new: &dyn Fn(&'static BehaviorEntry) -> Vec<Patch<'static>>| {
        let Some(entry) = entry_of(behavior_object) else { return };
        if let Some(maps) = patches.0.get_mut(&entry.to_master_behavior_template_key()) {
            maps.extend(new(entry));
        }
    };
    for WayBack { behavior_object, wildcards, position, flags } in WAYS_BACK {
        add(behavior_object, &|_| vec![new_flags(wildcards, position, flags)]);
    }
    for (behavior_object, wildcards, effect) in WITH_FNIS_DEFAULT {
        add(behavior_object, &|entry| {
            let transition = new_transition(effect, FNIS_DEFAULT, 0, "FLAG_IS_GLOBAL_WILDCARD|FLAG_DISABLE_CONDITION");
            let (class, field) = TRANSITIONS;
            let mut new = vec![new_seq_push(array_of(wildcards, class, field), 0, vec![transition].into())];
            new.extend(new_push_events_seq_patch(
                vec![FNIS_DEFAULT.into()],
                entry.master_string_data_index,
                entry.master_behavior_graph_index,
                0,
            ));
            new
        });
    }
}

fn entry_of(behavior_object: &str) -> Option<&'static BehaviorEntry> {
    CREATURES.get(behavior_object).or_else(|| SKELETONS.get(behavior_object))
}

fn new_flags(wildcards: &'static str, position: usize, flags: &'static str) -> Patch<'static> {
    let (class, field) = TRANSITIONS;
    let place = array_of(wildcards, class, field).in_element(position, "flags");
    let Ok((place, Some(field))) = place.map(|place| (place.clone(), place.innermost_field())) else {
        panic!("a transition has flags");
    };
    (place, array_patch::Ranked::new(Edit::Value(hkx_value!(flags).into_value(field)), 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_creatures_are_known() {
        let names = WAYS_BACK.iter().map(|way| way.behavior_object);
        for name in names.chain(WITH_FNIS_DEFAULT.map(|(name, ..)| name)) {
            assert!(entry_of(name).is_some(), "{name}");
        }
    }
}
