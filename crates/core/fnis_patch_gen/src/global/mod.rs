//! What is made once, after all lists.
pub(crate) mod master;
pub(crate) mod mt_behavior;
pub(crate) mod skeleton_arm_fix;
pub(crate) mod way_back;

use crate::{
    global::{master::new_global_master_patch, mt_behavior::new_mt_global_patch},
    patches::BehaviorPatchesMap,
    template_key::{THREAD_PERSON_0_MASTER_KEY, THREAD_PERSON_MT_BEHAVIOR_KEY},
};

/// Adds the classes that all mods of a template share, once.
pub(crate) fn add_global_patches<'a>(patches: &mut BehaviorPatchesMap<'a>, furniture_groups: Vec<&'a str>) {
    // The inclusion of a patch for `0_master` implies that a class for FNIS options for `0_master` is also required.
    if patches.0.contains_key(&THREAD_PERSON_0_MASTER_KEY) {
        patches
            .0
            .entry(THREAD_PERSON_0_MASTER_KEY)
            .or_default()
            // Safety: This only adds private global indexes and does not conflict with the class_name indexes.
            .one
            .extend_unique(new_global_master_patch(0));
    }

    if patches.0.contains_key(&THREAD_PERSON_MT_BEHAVIOR_KEY) {
        let (one, seq) = new_mt_global_patch(furniture_groups, 0);
        let entry = patches.0.entry(THREAD_PERSON_MT_BEHAVIOR_KEY).or_default();

        // Safety: This only adds private global indexes and does not conflict with the class_name indexes.
        entry.one.extend_unique(one);
        entry.extend(seq);
    }
}
