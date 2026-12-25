//! Makes the game know a mod: its behavior, and its animations.
use hkx_patch::hkx_value;

use crate::{
    collect::owned::OwnedFnisInjection,
    generated_behaviors::{BehaviorEntry, DEFAULT_FEMALE, DRAUGR_SKELETON},
    havok::{
        Patch, array_of,
        classes::{StateInfo, calculate_hash},
        new_class_patch, new_seq_push,
    },
    patches::BehaviorPatchesMap,
};

/// Register a mod's root behavior (`behaviors\FNIS_<namespace>_Behavior.hkx`)
/// into `meshes\actors\character\behaviors\0_master.xml`.
///
/// - `behavior_id`: Unique identifier for the behavior (e.g., `#<namespace>${index}`).
/// - `behavior_path`: Path to the behavior file used in `hkbBehaviorReferenceGenerator.behavior_name`.
pub(crate) fn new_injectable_mod_root_behavior<'a>(owned_data: &'a OwnedFnisInjection) -> [Patch<'a>; 3] {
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

/// Registers the animations of a mod in each template that has to know them.
pub(crate) fn add_animation_paths<'a>(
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
