//! For `animationdatasinglefile.txt`: how an animation moves the actor (`MD`, `RD`).
use std::borrow::Cow;

use fnis_list::combinator::{Trigger, fnis_animation::FNISAnimation};
use skyrim_anim_data::adsf::{Clip, Key, Motion};

use crate::{
    adsf::{AdsfPatch, PatchKind},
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

pub(super) fn new_adsf_patch<'a>(
    owned_data: &'a OwnedFnisInjection,
    fnis_animation: FNISAnimation<'a>,
) -> Vec<AdsfPatch<'a>> {
    let FNISAnimation { flag_set, anim_file, motions, rotations, .. } = fnis_animation;

    // Since there is no need to output adsf if there are no rotation (RD) or motion (MD) syntaxes,
    // skip it.
    if motions.is_empty() && rotations.is_empty() {
        return vec![];
    };

    let priority = owned_data.priority;
    let namespace = &owned_data.namespace;

    // To link them, `translation` and `rotation` must always use the same ID.
    // use Nemesis variable(`ALltAdsf` is implemented to automatically assign IDs during serialization, so it's fine.)
    let clip_id: Cow<'a, str> = Cow::Borrowed(owned_data.next_adsf_id());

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

        let duration = match (motions.last(), rotations.last()) {
            (None, None) => Cow::Borrowed("0.000000"), // NOTE: Unreachable. The empty check has already been done above.
            (Some(md), _) => md.time.clone(),          // As FNIS: the last `MD`, also when `RD` goes on longer.
            (None, Some(rd)) => rd.time.clone(),       // FNIS has an error here: it wants `MD` first.
        };

        PatchKind::AddMotion(Motion { clip_id, duration, translations: motions, rotations })
    };

    let anim_data_target = owned_data.behavior_entry.anim_data_key;
    if owned_data.behavior_entry.is_3rd_person_character() {
        vec![
            AdsfPatch { target: anim_data_target, id: namespace, priority, patch: anim_block.clone() },
            AdsfPatch { target: anim_data_target, id: namespace, priority, patch: motion_block.clone() },
            AdsfPatch { target: "DefaultFemale~1", id: namespace, priority, patch: anim_block },
            AdsfPatch { target: "DefaultFemale~1", id: namespace, priority, patch: motion_block },
        ]
    } else if owned_data.behavior_entry.is_draugr() {
        // The draugr synchronizes its skeleton and animation.
        // It also synchronizes events and anim data. (It's unclear if this is actually correct)
        vec![
            AdsfPatch { target: anim_data_target, id: namespace, priority, patch: anim_block.clone() },
            AdsfPatch { target: anim_data_target, id: namespace, priority, patch: motion_block.clone() },
            AdsfPatch { target: "DraugrSkeletonProject~1", id: namespace, priority, patch: anim_block },
            AdsfPatch { target: "DraugrSkeletonProject~1", id: namespace, priority, patch: motion_block },
        ]
    } else {
        vec![
            AdsfPatch { target: anim_data_target, id: namespace, priority, patch: anim_block },
            AdsfPatch { target: anim_data_target, id: namespace, priority, patch: motion_block },
        ]
    }
}
