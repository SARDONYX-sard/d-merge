mod alternate;
mod anim_var;
mod chair;
mod classes;
mod creature_paired;
mod dummy_esp;
mod furniture;
mod gen_list_patch;
pub(crate) mod generated_behaviors;
mod global;
mod io_jobs;
mod kill_move;
mod offset_arm;
mod pair;
mod skeleton_arm_fix;
#[cfg(test)]
pub(crate) mod snapshot_tests;
mod way_back;

use std::borrow::Cow;

use array_patch::{ArrayEdit, Ranked};
use fast_hash::HashSet;
use fnis_list::parse_fnis_list;
use hkx_patch::{Edit, Literal, Place, hkx_value};
use rayon::{iter::Either, prelude::*};
use snafu::ResultExt;
use winnow::Parser;

pub use self::io_jobs::FNISIoJobRunner;
use self::{
    classes::StateInfo,
    creature_paired::NestedBehavior,
    gen_list_patch::{OneListPatch, generate_patch},
    generated_behaviors::{BehaviorEntry, DEFAULT_FEMALE, DRAUGR_SKELETON},
    global::{
        _0_master::{alternate::new_push_alt_anim_values_seq_patch, new_global_master_patch},
        mt_behavior::new_mt_global_patch,
    },
    io_jobs::AnimIoJob,
    kill_move::calculate_hash,
};
use crate::{
    adsf::AdsfPatch,
    asdsf::AsdsfPatch,
    collect::owned::OwnedFnisInjection,
    config::{Config, ReportType, StatusReportCounter},
    errors::{Error, FailedParseFnisModListSnafu},
    patches::{BehaviorIndexMap, BehaviorIndexes, BehaviorPatchesMap, PatchCollection},
    template_key::{THREAD_PERSON_0_MASTER_KEY, THREAD_PERSON_MT_BEHAVIOR_KEY, TemplateKey},
};

/// What a mod does at one place, and the mod's priority.
pub(crate) type Patch<'a> = (Place<'a>, Ranked<Edit<'a>>);
pub(crate) type Patches<'a> = Vec<Patch<'a>>;

/// A patch that adds an object to a template.
///
/// e.g. `new_class_patch("#Mod$1", "hkbStateMachine", 7, hkx_value!({}))` is
/// `<hkobject name="#Mod$1" class="hkbStateMachine">` in the XML.
#[must_use]
#[track_caller]
pub(crate) fn new_class_patch<'a>(
    index: &'a str,
    class: &'static str,
    priority: usize,
    fields: Literal<'a>,
) -> Patch<'a> {
    let object = fields.into_object(class);
    (Place::object(Cow::Borrowed(index)), Ranked::new(Edit::Object(object), priority))
}

/// The place of an array that the template has. e.g. `array_of("#0724", "hkbStateMachine", "states")`
#[must_use]
#[track_caller]
pub(crate) fn array_of<'a>(index: &'a str, class: &'static str, field: &'static str) -> Place<'a> {
    match Place::field(index, class, field) {
        Ok(place) if place.is_array() => place,
        Ok(place) => panic!("{place} is not an array"),
        Err(reason) => panic!("{reason}"),
    }
}

/// A patch that appends to an array: `values` is a list of what is appended.
///
/// e.g. `new_seq_push(array_of("#0724", "hkbStateMachine", "states"), 7, hkx_value!(["#Mod$1"]))`
#[must_use]
#[track_caller]
pub(crate) fn new_seq_push<'a>(array: Place<'a>, priority: usize, values: Literal<'a>) -> Patch<'a> {
    let values = array.innermost_field().map(|field| values.into_elements(field)).unwrap_or_default();
    (array, Ranked::new(Edit::Array(ArrayEdit::Push { values }), priority))
}

struct LocalAgg<'a> {
    borrowed_patches: BehaviorPatchesMap<'a>,
    behavior_index_map: BehaviorIndexMap<'a>,

    adsf_patches: Vec<AdsfPatch<'a>>,
    asdsf_patches: Vec<AsdsfPatch<'a>>,
    furniture_groups: Vec<&'a str>,

    conversion_jobs: Vec<AnimIoJob>,
}

impl<'a> LocalAgg<'a> {
    fn new() -> Self {
        Self {
            borrowed_patches: BehaviorPatchesMap::default(),
            behavior_index_map: BehaviorIndexMap::new(),
            adsf_patches: Vec::new(),
            asdsf_patches: Vec::new(),
            furniture_groups: Vec::new(),
            conversion_jobs: Vec::new(),
        }
    }

    fn merge(mut self, other: Self) -> Self {
        self.borrowed_patches.merge(other.borrowed_patches);

        self.behavior_index_map.0.extend(other.behavior_index_map.0);
        self.adsf_patches.extend(other.adsf_patches);
        self.asdsf_patches.extend(other.asdsf_patches);
        self.furniture_groups.extend(other.furniture_groups);
        self.conversion_jobs.extend(other.conversion_jobs);

        self
    }
}

/// Collect borrowed patches from multiple FNIS One Mods.
///
/// # Note
/// Since this function uses I/O internally for operations like hkx conversion,
/// do not call this function itself within `rayon::par_iter`.
/// This is because semaphore locks in MO2 may potentially deadlock.
pub fn collect_borrowed_patches<'a>(
    mods_patches: &'a [OwnedFnisInjection],
    config: &'a Config,
) -> (PatchCollection<'a>, Vec<AdsfPatch<'a>>, Vec<AsdsfPatch<'a>>, FNISIoJobRunner, Vec<Error>) {
    let reporter =
        StatusReportCounter::new(&config.status_report, ReportType::GeneratingFnisPatches, mods_patches.len());

    // Only the lists are done in parallel. What one list has is too little: `par_iter` in there took longer
    // than `iter` (151 lists, 12 threads: 15 ms instead of 11 ms).
    let (patches, mut errors): (Vec<_>, Vec<_>) = mods_patches.par_iter().partition_map(|owned_data| {
        match parse_fnis_list
            .parse(&owned_data.list_content)
            .map_err(|e| winnow_ext::ReadableError::from_parse(e))
            .with_context(|_| FailedParseFnisModListSnafu { path: owned_data.to_list_path() })
            .and_then(|list| {
                #[cfg(feature = "tracing")]
                tracing::debug!("{}: \n{list:#?}", owned_data.to_list_path().display());

                generate_patch(owned_data, list, config).map_err(|e| Error::FnisPatchGenerationError { source: e })
            }) {
            Ok(patches) => Either::Left((owned_data, patches)),
            Err(err) => {
                reporter.increment();
                Either::Right(err)
            }
        }
    });
    let LocalAgg {
        mut borrowed_patches,
        behavior_index_map,
        adsf_patches,
        asdsf_patches,
        furniture_groups,
        conversion_jobs,
    } = patches
        .into_par_iter()
        .fold(LocalAgg::new, |mut acc, (owned_data, patches)| {
            add_one_list(&mut acc, owned_data, patches, config);
            reporter.increment();
            acc
        })
        .reduce(LocalAgg::new, |a, b| a.merge(b));

    add_global_patches(&mut borrowed_patches, furniture_groups);
    way_back::add_ways_back(&mut borrowed_patches);

    let aa_base_map = apply_alternate_animations(&mut borrowed_patches, &conversion_jobs, config, &mut errors);
    #[cfg(feature = "tracing")]
    tracing::debug!("aa_base_map = {aa_base_map:#?}");

    if config.skeleton_arm_fix
        && let Err(e) = self::skeleton_arm_fix::apply(config, &mut borrowed_patches)
    {
        errors.push(Error::Custom { msg: e.to_string() });
    }

    if config.generate_fnis_esp
        && config.patch_inspector.is_none()
        && let Err(e) = self::dummy_esp::save_dummy_esp(&config.output_dir, config.output_target)
    {
        errors.push(Error::FNISGenerateEspError { source: e });
    };

    (
        PatchCollection { borrowed_patches, behavior_index_map },
        adsf_patches,
        asdsf_patches,
        FNISIoJobRunner::new(conversion_jobs, config.output_target, aa_base_map),
        errors,
    )
}

/// Adds what was generated from one `FNIS_*_List.txt`.
fn add_one_list<'a>(
    acc: &mut LocalAgg<'a>,
    owned_data: &'a OwnedFnisInjection,
    patches: OneListPatch<'a>,
    config: &'a Config,
) {
    let OneListPatch {
        animation_paths,
        events,
        adsf_patches,
        asdsf_patches,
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

    if let Some(job) = io_jobs::hkx::prepare_behavior_conversion_job(owned_data, config) {
        conversion_jobs.push(job);
    }
    if !animation_paths.is_empty() {
        let mut animations: Vec<_> = animation_paths.into_iter().collect();
        animations.sort_unstable(); // NOTE: The addition of animations has been tested to work in any order, but just to be safe.

        conversion_jobs.extend(io_jobs::hkx::prepare_conversion_jobs(&animations, owned_data, config));
        add_animation_paths(&animations, owned_data, &mut acc.borrowed_patches);
    }

    acc.adsf_patches.extend(adsf_patches);
    acc.asdsf_patches.extend(asdsf_patches);
    acc.furniture_groups.extend(furniture_group_root_indexes);
    acc.conversion_jobs.extend(conversion_jobs);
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

/// Registers the animations of a mod in each template that has to know them.
fn add_animation_paths<'a>(
    animations: &[&'a str],
    owned_data: &'a OwnedFnisInjection,
    patches: &mut BehaviorPatchesMap<'a>,
) {
    new_push_anim_seq_patch(animations, owned_data, owned_data.behavior_entry, patches);

    // NOTE: Since `events` shares the master file, there's no need to add it.
    match owned_data.behavior_entry.behavior_object {
        // NOTE: The sync between `defaultmale` and `defaultfemale` must be performed.
        "character" => new_push_anim_seq_patch(animations, owned_data, &DEFAULT_FEMALE, patches),
        // NOTE: Adding animation only to `draugr` will cause `draugrskeleton` to assume the A pose.
        //       Therefore, we must add it in the same manner.
        "draugr" => new_push_anim_seq_patch(animations, owned_data, &DRAUGR_SKELETON, patches),
        _ => {}
    }
}

/// Adds the classes that all mods of a template share, once.
fn add_global_patches<'a>(patches: &mut BehaviorPatchesMap<'a>, furniture_groups: Vec<&'a str>) {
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

/// If a mod has alternate animations: writes `fnis_aa/config.json`, and adds what `0_master` needs for
/// them. Returns the base of each group, for writing the configs of the slots later.
fn apply_alternate_animations(
    patches: &mut BehaviorPatchesMap<'_>,
    conversion_jobs: &[AnimIoJob],
    config: &Config,
    errors: &mut Vec<Error>,
) -> Option<alternate::aa_config::BaseMap> {
    if !conversion_jobs.iter().any(|job| matches!(job, AnimIoJob::FnisAANamespaceConfig(_))) {
        return None;
    }
    match alternate::aa_config::build_aa_config_from_jobs(conversion_jobs, &config.output_dir) {
        Ok(aa_base_map) => {
            patches.0.entry(THREAD_PERSON_0_MASTER_KEY).or_default().extend(new_push_alt_anim_values_seq_patch(0));
            Some(aa_base_map)
        }
        Err(e) => {
            errors.push(e);
            None
        }
    }
}

/// Register a mod's root behavior (`behaviors\FNIS_<namespace>_Behavior.hkx`)
/// into `meshes\actors\character\behaviors\0_master.xml`.
///
/// - `behavior_id`: Unique identifier for the behavior (e.g., `#<namespace>${index}`).
/// - `behavior_path`: Path to the behavior file used in `hkbBehaviorReferenceGenerator.behavior_name`.
fn new_injectable_mod_root_behavior<'a>(owned_data: &'a OwnedFnisInjection) -> [Patch<'a>; 3] {
    // NOTE: To learn the additional method, I enabled only one FNIS mod and ran it, then read the XML in tools/*/`temporary_logs`.
    let namespace = owned_data.namespace.as_str();
    let priority = owned_data.priority;
    let behavior_path = owned_data.behavior_path.as_str();
    let new_generator_index = owned_data.next_class_name_attribute();
    let new_root_state_info_index = owned_data.next_class_name_attribute();
    let master_index = owned_data.behavior_entry.master_behavior_index;

    let root_state_name = format!("FNIS_State{new_root_state_info_index}");

    let one_state_info = StateInfo {
        index: new_root_state_info_index,
        generator: new_generator_index,
        state_id: calculate_hash(root_state_name.as_str()), // FNIS: 1000 + n
        name: root_state_name.into(),
        ..Default::default()
    }
    .into_patch(priority);

    let one_gen = new_class_patch(
        new_generator_index,
        "hkbBehaviorReferenceGenerator",
        priority,
        hkx_value!({
            "variableBindingSet": "#0000", // null
            "userData": 0,

            // NOTE: FNIS_ROOT_BFR{index}: In FNIS, it's actually the ordering index.
            // but here we use priority instead.
            "name": format!("FNIS_ROOT_BFR_{namespace}_{priority}"), // StringPtr
            "behaviorName": behavior_path, // StringPtr
        }),
    );

    let seq_state = new_seq_push(
        array_of(master_index, "hkbStateMachine", "states"),
        priority,
        hkx_value!([new_root_state_info_index]),
    );

    [one_gen, one_state_info, seq_state]
}

/// Register event name & event flag(`"0"`).
pub(crate) fn new_push_events_seq_patch<'a>(
    events: Vec<Cow<'a, str>>,
    string_data_index: &'static str,
    behavior_graph_index: &'static str,
    priority: usize,
) -> [Patch<'a>; 2] {
    let event_infos: Vec<_> = events.iter().map(|_| hkx_value!({ "flags": "0" })).collect();
    [
        new_seq_push(
            array_of(string_data_index, "hkbBehaviorGraphStringData", "eventNames"),
            priority,
            hkx_value!(events),
        ),
        new_seq_push(
            array_of(behavior_graph_index, "hkbBehaviorGraphData", "eventInfos"),
            priority,
            hkx_value!(event_infos),
        ),
    ]
}

/// Insert a new animation sequence patch into the borrowed patches map.
///
/// Create an additional patch for the animations for one of the following template files.
/// - `#0029`
///    - `meshes/actors/character/_1stperson/firstperson.xml`
///    - `meshes/actors/character/default_female/defaultfemale.xml`
///    - `meshes/actors/character/defaultmale/defaultmale.xml`
///
/// # Note
/// `animations`: Windows path to the Animations dir containing files within `meshes/actors/character/animations/<FNIS one mod namespace>/*.hkx`.
///
/// - sample animations
/// ```txt
/// [
///     "Animations\<FNIS one mod namespace>\sample.hkx",
///     "Animations\<FNIS one mod namespace>\sample1.hkx"
/// ]
/// ```
fn new_push_anim_seq_patch<'a>(
    animations: &[&'a str],
    owned_data: &'a OwnedFnisInjection,
    behavior_entry: &'static BehaviorEntry,
    patches: &mut BehaviorPatchesMap<'a>,
) {
    let namespace = &owned_data.namespace;
    let priority = owned_data.priority;
    let behavior_key = behavior_entry.to_default_behavior_template_key();

    let (json_path, patch) = {
        let index = behavior_entry.default_behavior_index;

        let animations: Vec<String> =
            animations.iter().map(|anim_file| format!("Animations\\{namespace}\\{anim_file}")).collect();

        new_seq_push(array_of(index, "hkbCharacterStringData", "animationNames"), priority, hkx_value!(animations))
    };

    #[cfg(feature = "tracing")]
    tracing::debug!("FNIS Generated for animations: {json_path:?}: {patch:#?}");

    patches.0.entry(behavior_key).or_default().extend([(json_path, patch)]);
}
