//! For `animationdatasinglefile.txt`: how an animation moves the actor (`MD`, `RD`).
use std::borrow::Cow;

use fnis_list::line::{Trigger, fnis_animation::FNISAnimation};
use skyrim_anim_data::anim_data::{Clip, Key, Motion};

use crate::{
    anim_data::{AnimDataPatch, PatchKind},
    collect::owned::OwnedFnisInjection,
};

/// The name of a clip in `animationdatasinglefile.txt`: the game finds the motion of a clip by it.
///
/// It has to be the name that the behavior of the mod has, or the actor does not move. FNIS for modders wrote that
/// one: `$M1$_$FXb$` of its `FNIS_Behavior_TEMPLATE.txt`, the namespace and the file of the list without `.hkx`. It is
/// the same for all mods with a list. (`Check_MRD` of `GenerateFNISforUsers.exe` 7.6)
///
/// - A directory in front of the file stays.
/// - The event is not part of it, and never has the namespace: neither in the behavior of a mod nor in its scripts.
///
/// | Namespace   | File of the list          | Clip                          |
/// |-------------|---------------------------|-------------------------------|
/// | `FNISFlyer` | `FNISfl_BackUp2_fm.hkx`   | `FNISFlyer_FNISfl_BackUp2_fm` |
/// | `MyMod`     | `sub\run.hkx`             | `MyMod_sub\run`               |
fn clip_name(namespace: &str, anim_file: &str) -> String {
    let stem = match anim_file.rsplit_once('.') {
        Some((stem, extension)) if extension.eq_ignore_ascii_case("hkx") => stem,
        _ => anim_file,
    };
    format!("{namespace}_{stem}")
}

pub(super) fn new_anim_data_patch<'a>(
    owned_data: &'a OwnedFnisInjection,
    fnis_animation: FNISAnimation<'a>,
) -> Vec<AnimDataPatch<'a>> {
    let FNISAnimation { flag_set, anim_file, motions, rotations, .. } = fnis_animation;

    // As FNIS: the last `MD`, also when `RD` goes on longer. (`fnis_list` lets no `RD` be there without an `MD`.)
    let Some(duration) = motions.last().map(|motion| motion.time.clone()) else {
        return vec![];
    };

    let priority = owned_data.priority;
    let namespace = &owned_data.namespace;

    // To link them, `translation` and `rotation` must always use the same ID.
    // use Nemesis variable(`AnimDataFile` is implemented to automatically assign IDs during serialization, so it's fine.)
    let clip_id: Cow<'a, str> = Cow::Borrowed(owned_data.next_anim_data_id());

    let anim_block = PatchKind::AddClip(Clip {
        name: Cow::Owned(clip_name(namespace, anim_file)),
        clip_id: clip_id.clone(),
        play_back_speed: Cow::Borrowed("1"),
        crop_start_local_time: Cow::Borrowed("0"),
        crop_end_local_time: Cow::Borrowed("0"),
        trigger_names: flag_set
            .triggers
            .into_iter()
            .map(|Trigger { event, time }| Cow::Owned(format!("{event}:{time}")))
            .collect(),
    });

    let motion_block = {
        let rotations: Vec<Key<'a>> = rotations.into_iter().map(|rotation| rotation.into_key()).collect();

        PatchKind::AddMotion(Motion { clip_id, duration, translations: motions, rotations })
    };

    let anim_data_target = owned_data.behavior_entry.anim_data_key;
    if owned_data.behavior_entry.is_3rd_person_character() {
        vec![
            AnimDataPatch { target: anim_data_target, id: namespace, priority, patch: anim_block.clone() },
            AnimDataPatch { target: anim_data_target, id: namespace, priority, patch: motion_block.clone() },
            AnimDataPatch { target: "DefaultFemale~1", id: namespace, priority, patch: anim_block },
            AnimDataPatch { target: "DefaultFemale~1", id: namespace, priority, patch: motion_block },
        ]
    } else if owned_data.behavior_entry.is_draugr() {
        // The draugr synchronizes its skeleton and animation.
        // It also synchronizes events and anim data. (It's unclear if this is actually correct)
        vec![
            AnimDataPatch { target: anim_data_target, id: namespace, priority, patch: anim_block.clone() },
            AnimDataPatch { target: anim_data_target, id: namespace, priority, patch: motion_block.clone() },
            AnimDataPatch { target: "DraugrSkeletonProject~1", id: namespace, priority, patch: anim_block },
            AnimDataPatch { target: "DraugrSkeletonProject~1", id: namespace, priority, patch: motion_block },
        ]
    } else {
        vec![
            AnimDataPatch { target: anim_data_target, id: namespace, priority, patch: anim_block },
            AnimDataPatch { target: anim_data_target, id: namespace, priority, patch: motion_block },
        ]
    }
}
