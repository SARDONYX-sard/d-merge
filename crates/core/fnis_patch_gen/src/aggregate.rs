//! Puts the patches of each list to those of the other lists, by the template that they are for.
use std::borrow::Cow;

use fast_hash::HashSet;
use stdx::text::cmp_ignore_case;

use crate::{
    anim_data::AnimDataPatch,
    anim_set::AnimSetPatch,
    collect::owned::OwnedFnisInjection,
    config::Config,
    havok::{Patches, graph_data::new_push_events_seq_patch},
    list::{
        OneListPatch,
        paired::creature::NestedBehavior,
        register::{add_animation_paths, new_injectable_mod_root_behavior},
    },
    output::{AnimIoJob, hkx},
    patches::{BehaviorIndexMap, BehaviorIndexes, BehaviorPatchesMap},
    template_key::{THREAD_PERSON_MT_BEHAVIOR_KEY, TemplateKey},
};

/// The patches of some lists together.
pub(crate) struct LocalAgg<'a> {
    pub borrowed_patches: BehaviorPatchesMap<'a>,
    pub behavior_index_map: BehaviorIndexMap<'a>,

    pub anim_data_patches: Vec<AnimDataPatch<'a>>,
    pub anim_set_patches: Vec<AnimSetPatch<'a>>,
    pub furniture_groups: Vec<&'a str>,

    pub conversion_jobs: Vec<AnimIoJob>,
}

impl<'a> LocalAgg<'a> {
    pub(crate) fn new() -> Self {
        Self {
            borrowed_patches: BehaviorPatchesMap::default(),
            behavior_index_map: BehaviorIndexMap::new(),
            anim_data_patches: Vec::new(),
            anim_set_patches: Vec::new(),
            furniture_groups: Vec::new(),
            conversion_jobs: Vec::new(),
        }
    }

    pub(crate) fn merge(mut self, other: Self) -> Self {
        self.borrowed_patches.merge(other.borrowed_patches);

        self.behavior_index_map.0.extend(other.behavior_index_map.0);
        self.anim_data_patches.extend(other.anim_data_patches);
        self.anim_set_patches.extend(other.anim_set_patches);
        self.furniture_groups.extend(other.furniture_groups);
        self.conversion_jobs.extend(other.conversion_jobs);

        self
    }
}

/// Adds what was generated from one `FNIS_*_List.txt`.
pub(crate) fn add_one_list<'a>(
    acc: &mut LocalAgg<'a>,
    owned_data: &'a OwnedFnisInjection,
    patches: OneListPatch<'a>,
    config: &'a Config,
) {
    let OneListPatch {
        animation_paths,
        events,
        anim_data_patches,
        anim_set_patches,
        one_master_patches,
        seq_master_patches,
        one_mt_behavior_patches,
        seq_mt_behavior_patches,
        nested_behavior_patches,
        furniture_group_root_indexes,
        mut conversion_jobs,
    } = patches;

    if owned_data.behavior_entry.is_3rd_person_character() {
        add_mt_behavior_patches(acc, one_mt_behavior_patches, seq_mt_behavior_patches);
    }
    for (behavior, one, seq) in nested_behavior_patches {
        add_nested_behavior_patches(acc, behavior, one, seq);
    }
    add_master_patches(acc, owned_data, one_master_patches, seq_master_patches, events);

    if let Some(job) = hkx::prepare_behavior_conversion_job(owned_data, config) {
        conversion_jobs.push(job);
    }
    if !animation_paths.is_empty() {
        // NOTE: The addition of animations has been tested to work in any order.
        let animations = unique_files(animation_paths);

        conversion_jobs.extend(hkx::prepare_conversion_jobs(&animations, owned_data, config));
        add_animation_paths(&animations, owned_data, &mut acc.borrowed_patches);
    }

    acc.anim_data_patches.extend(anim_data_patches);
    acc.anim_set_patches.extend(anim_set_patches);
    acc.furniture_groups.extend(furniture_group_root_indexes);
    acc.conversion_jobs.extend(conversion_jobs);
}

/// Each file once. The game ignores the case of a path, and so does FNIS here.
///
/// e.g. `["run.hkx", "a.hkx", "Run.hkx", "a.hkx"]` -> `["a.hkx", "Run.hkx"]`
fn unique_files(mut files: Vec<&str>) -> Vec<&str> {
    // `then_with`: which spelling stays must not depend on the order in the list.
    files.sort_unstable_by(|a, b| cmp_ignore_case(a, b).then_with(|| a.cmp(b)));
    files.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    files
}

/// Adds patches to `mt_behavior.xml`.
fn add_mt_behavior_patches<'a>(acc: &mut LocalAgg<'a>, one: Patches<'a>, seq: Patches<'a>) {
    let entry = acc.borrowed_patches.0.entry(THREAD_PERSON_MT_BEHAVIOR_KEY).or_default();

    // Indexes of `meshes/actors/character/behaviors/mt_behavior.bin`
    acc.behavior_index_map.0.entry(THREAD_PERSON_MT_BEHAVIOR_KEY).or_insert(BehaviorIndexes {
        string_data: Cow::Borrowed("#0083"),
        behavior_graph: Some(Cow::Borrowed("#0085")),
    });

    entry.extend(one);
    entry.extend(seq);
}

/// Adds patches to a behavior that the master behavior refers to, e.g. `quadrupedbehavior.xml` of the bear.
fn add_nested_behavior_patches<'a>(
    acc: &mut LocalAgg<'a>,
    behavior: &'static NestedBehavior,
    one: Patches<'a>,
    seq: Patches<'a>,
) {
    // Safety: the path of a template of the game.
    let key = unsafe { TemplateKey::new_unchecked(Cow::Borrowed(behavior.template)) };
    acc.behavior_index_map.0.entry(key.clone()).or_insert(BehaviorIndexes {
        string_data: Cow::Borrowed(behavior.string_data_index),
        behavior_graph: Some(Cow::Borrowed(behavior.behavior_graph_index)),
    });
    let entry = acc.borrowed_patches.0.entry(key).or_default();
    entry.one.extend_unique(one);
    entry.extend(seq);
}

/// Adds patches to the master file of the behavior, e.g. `0_master.xml`.
fn add_master_patches<'a>(
    acc: &mut LocalAgg<'a>,
    owned_data: &'a OwnedFnisInjection,
    one: Patches<'a>,
    seq: Patches<'a>,
    events: HashSet<Cow<'a, str>>,
) {
    let entry_of_behavior = owned_data.behavior_entry;
    let master_template_key = entry_of_behavior.to_master_behavior_template_key();

    // NOTE: By using `contains` instead of `.entry`, we avoid unnecessary cloning.
    if !acc.behavior_index_map.0.contains_key(&master_template_key) {
        acc.behavior_index_map.0.insert(
            master_template_key.clone(),
            BehaviorIndexes {
                string_data: Cow::Borrowed(entry_of_behavior.master_string_data_index),
                behavior_graph: Some(Cow::Borrowed(entry_of_behavior.master_behavior_graph_index)),
            },
        );
    }

    // Push Mod Root behavior to master xml
    let entry = acc.borrowed_patches.0.entry(master_template_key).or_default();
    entry.extend(new_injectable_mod_root_behavior(owned_data));

    // Insert patches for FNIS_*_List.txt
    // additions only, there won't be any duplicate keys, so we should be able to use `extend_unique`.
    entry.one.extend_unique(one);
    entry.extend(seq);

    if !events.is_empty() {
        let mut events: Vec<_> = events.into_iter().collect();
        events.sort_unstable();
        let patches = new_push_events_seq_patch(
            events,
            entry_of_behavior.master_string_data_index,
            entry_of_behavior.master_behavior_graph_index,
            owned_data.priority,
        );
        entry.extend(patches);
    }
}

#[cfg(test)]
mod tests {
    use super::unique_files;

    #[test]
    fn a_file_comes_once_whatever_its_case() {
        let expected = ["..\\b.hkx", "a.hkx", "Run.hkx"];
        assert_eq!(unique_files(vec!["run.hkx", "a.hkx", "Run.hkx", "..\\b.hkx", "a.hkx"]), expected);
        assert_eq!(unique_files(vec!["Run.hkx", "..\\b.hkx", "a.hkx", "run.hkx"]), expected, "in any order");
    }
}
