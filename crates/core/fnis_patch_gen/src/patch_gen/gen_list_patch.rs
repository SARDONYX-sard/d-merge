use std::borrow::Cow;

use fast_hash::HashSet;
use fnis_list::{
    FNISList, SyntaxPattern,
    combinator::{Trigger, fnis_animation::FNISAnimation},
    patterns::{
        pair_and_kill::{FNISPairedAndKillAnimation, FNISPairedType},
        sequenced::SequencedAnimation,
    },
};
use skyrim_anim_data::{
    adsf::{Clip, Key, Motion},
    asdsf::{AnimInfo, AnimSet, SetPatch},
};

use crate::{
    adsf::AdsfPatch,
    asdsf::AsdsfPatch,
    collect::owned::OwnedFnisInjection,
    errors::FnisPatchGenerationError,
    patch_gen::{
        Patches,
        anim_var::new_push_anim_vars_patch,
        chair::new_chair_patches,
        creature_paired::{
            KillMoveHost, KillMovePlace, NestedBehavior, creature_kill_moves, new_creature_paired_patches,
        },
        furniture::one_group::new_furniture_one_group_patches,
        generated_behaviors::DRAUGR_SKELETON,
        io_jobs::AnimIoJob,
        kill_move::new_kill_patches,
        offset_arm::new_offset_arm_patches,
        pair::new_pair_patches,
    },
};

type DashSet<K> = dashmap::DashSet<K, fast_hash::RandomState>;

/// A patch with borrowed references to a single FNIS_*_List.txt file.
#[derive(Debug)]
pub(super) struct OneListPatch<'a> {
    /// A set of raw animation path entries extracted from FNIS list files.
    ///
    /// Each element represents a relative path (e.g. `"..\\sample.hkx"`)
    ///
    /// # How should this information be used?
    /// referenced by a line such as:
    ///
    /// ```text
    /// b ..\sample.hkx
    /// ```
    ///
    /// in files like `character/FNISSample/animations/FNIS_FNISSample_List.txt`.
    ///
    /// These paths correspond to entries that will later be patched into
    /// `hkbCharacterStringData.animationNames` of each default behavior file
    /// (e.g. `defaultmale.xml`) as fully qualified paths such as
    /// `Animations\FNISSample\..\sample.hkx`.
    pub animation_paths: HashSet<&'a str>,
    /// `hkbBehaviorGraphStringData.eventNames` of each master file(e.g. `0_master.xml`).
    pub events: HashSet<Cow<'a, str>>,

    /// `animationdatasinglefile.txt` patch
    pub adsf_patches: Vec<AdsfPatch<'a>>,
    /// `animationsetdatasinglefile.txt` patch
    pub asdsf_patches: Vec<AsdsfPatch<'a>>,

    /// Add/Replace one field/class patches to master file(e.g. `0_master.xml`).
    pub one_master_patches: Patches<'a>,
    /// Add/Replace/Remove array field patches to master file(e.g. `0_master.xml`).
    pub seq_master_patches: Patches<'a>,

    /// Add/Replace one field/class patches to master file(e.g. `mt_behavior.xml`).
    pub one_mt_behavior_patches: Patches<'a>,
    /// Add/Replace/Remove array field patches to master file(e.g. `mt_behavior.xml`).
    pub seq_mt_behavior_patches: Patches<'a>,

    /// Add/Replace one field/class, then array field patches to a behavior that the master refers to
    /// (e.g. `quadrupedbehavior.xml` of the bear).
    pub nested_behavior_patches: Vec<(&'static NestedBehavior, Patches<'a>, Patches<'a>)>,

    /// One group of furniture syntax must be pushed to the states of the Furniture root.
    /// Therefore, it is placed here to be pushed when the furniture root is generated.
    pub furniture_group_root_indexes: Vec<&'a str>,

    pub conversion_jobs: Vec<AnimIoJob>,
}

/// Generate from one list file.
pub(super) fn generate_patch<'a>(
    owned_data: &'a OwnedFnisInjection,
    list: FNISList<'a>,
    config: &crate::Config,
) -> Result<OneListPatch<'a>, FnisPatchGenerationError> {
    // TODO: Support AsciiCaseIgnore
    let mut all_anim_files = HashSet::default();
    // NOTE: Currently, during the creation of the event/variable map immediately before hkx conversion in serde_hkx, duplicates are removed using ASCII ignore.
    let mut all_events = HashSet::default();

    let mut all_adsf_patches = vec![];
    let mut all_asdsf_patches = vec![];
    let mut one_master_patches = vec![];
    let mut seq_master_patches = vec![];
    let mut one_mt_behavior_patches = vec![];
    let mut seq_mt_behavior_patches = vec![];
    let mut nested_behavior_patches = vec![];
    let mut furniture_group_root_indexes = vec![];
    let mut conversion_jobs = vec![];

    for pattern in list.patterns {
        match pattern {
            SyntaxPattern::AnimVar(anim_var) => {
                seq_master_patches.extend(new_push_anim_vars_patch(&[anim_var], owned_data));
            }
            SyntaxPattern::AltAnim(alt_animation) => {
                let (jobs, errs) = super::alternate::alt_anim_to_oar(owned_data, alt_animation, config);
                if !errs.is_empty() {
                    return Err(FnisPatchGenerationError::FailedToConvertAltAnimToOAR { errors: errs });
                }
                conversion_jobs.extend(jobs);
            }
            SyntaxPattern::PairAndKillMove(paired_and_kill_anim) => {
                // NOTE: It seems FNIS doesn't support `_1stperson` kill moves.
                if owned_data.behavior_entry.behavior_object != "character" {
                    // A creature as the second actor: see `creature_paired`. Not FNIS: it has no such lines.
                    let Some(kill_moves) = creature_kill_moves(owned_data.behavior_entry.behavior_object) else {
                        return Err(FnisPatchGenerationError::UnsupportedPairAndKillMoveForCreature {
                            path: owned_data.to_list_path(),
                        });
                    };
                    if paired_and_kill_anim.flag_set.flags.should_register_anim_file() {
                        all_anim_files.insert(paired_and_kill_anim.anim_file);
                    }
                    all_asdsf_patches.extend(new_creature_asdsf_patch(
                        owned_data,
                        kill_moves.anim_set,
                        paired_and_kill_anim.anim_file,
                    ));
                    let (one, seq) = new_creature_paired_patches(&paired_and_kill_anim, kill_moves.place, owned_data);
                    if let KillMovePlace::Host(KillMoveHost { behavior: Some(nested), .. }) = kill_moves.place {
                        // The master behavior is what the game and scripts talk to: it needs the events too.
                        all_events.insert(Cow::Borrowed(paired_and_kill_anim.anim_event));
                        all_events.extend(
                            paired_and_kill_anim.flag_set.triggers.iter().map(|trigger| Cow::Borrowed(trigger.event)),
                        );
                        nested_behavior_patches.push((nested, one, seq));
                    } else {
                        one_master_patches.extend(one);
                        seq_master_patches.extend(seq);
                    }
                    continue;
                }

                let FNISPairedAndKillAnimation { kind, flag_set, anim_file, anim_event, .. } = &paired_and_kill_anim;

                if flag_set.flags.should_register_anim_file() {
                    all_anim_files.insert(*anim_file);
                }
                all_events.extend(
                    flag_set
                        .triggers
                        .iter()
                        .chain(flag_set.triggers2.iter())
                        .map(|trigger| Cow::Borrowed(trigger.event)),
                );
                all_asdsf_patches.extend(new_asdsf_patch(owned_data, anim_event, anim_file));
                if *kind == FNISPairedType::KilMove {
                    all_asdsf_patches.extend(new_kill_move_asdsf_patch(owned_data, anim_file));
                }

                let (one, seq) = match kind {
                    FNISPairedType::KilMove => new_kill_patches(paired_and_kill_anim, owned_data),
                    FNISPairedType::Paired => new_pair_patches(paired_and_kill_anim, owned_data),
                };
                one_master_patches.extend(one);
                seq_master_patches.extend(seq);
            }
            SyntaxPattern::Chair(chair_animation) => {
                // It goes to `mt_behavior`, that of the 3rd person `character`: others would patch a behavior that is not theirs.
                if !owned_data.behavior_entry.is_3rd_person_character() {
                    return Err(FnisPatchGenerationError::UnsupportedFurnitureAnimationToCreature {
                        path: owned_data.to_list_path(),
                    });
                }

                // NOTE: chair animation must be new file. See fnis_list
                all_anim_files.insert(chair_animation.start.anim_file);
                all_anim_files.extend(chair_animation.sequenced.as_slice());

                let (one, seq) = new_chair_patches(&chair_animation, owned_data);
                one_mt_behavior_patches.extend(one);
                seq_mt_behavior_patches.extend(seq);
            }
            SyntaxPattern::Furniture(furniture_animation) => {
                if !owned_data.behavior_entry.is_3rd_person_character() {
                    return Err(FnisPatchGenerationError::UnsupportedFurnitureAnimationToCreature {
                        path: owned_data.to_list_path(),
                    });
                }

                all_anim_files.extend(furniture_animation.animations.iter().filter_map(|fnis_anim| {
                    fnis_anim.flag_set.flags.should_register_anim_file().then_some(fnis_anim.anim_file)
                }));

                let (one, seq, group_root_index) = new_furniture_one_group_patches(&furniture_animation, owned_data);
                one_mt_behavior_patches.extend(one);
                seq_mt_behavior_patches.extend(seq);
                furniture_group_root_indexes.push(group_root_index);
            }
            SyntaxPattern::Sequenced(sequenced_animation) => {
                let (anim_files, events, adsf_patches) = collect_seq_patch(owned_data, sequenced_animation);

                all_anim_files.extend(anim_files);
                all_events.extend(events);
                all_adsf_patches.extend(adsf_patches);
            }
            SyntaxPattern::OffsetArm(fnis_animation) => {
                if !owned_data.behavior_entry.is_3rd_person_character() {
                    return Err(FnisPatchGenerationError::UnsupportedOffsetArmAnimationToCreature {
                        path: owned_data.to_list_path(),
                    });
                }

                let FNISAnimation { flag_set, anim_file, .. } = &fnis_animation;

                if flag_set.flags.should_register_anim_file() {
                    all_anim_files.insert(anim_file);
                }

                let (one, seq) = new_offset_arm_patches(&fnis_animation, owned_data);
                one_mt_behavior_patches.extend(one);
                seq_mt_behavior_patches.extend(seq);
                all_adsf_patches.extend(new_adsf_patch(owned_data, fnis_animation));
            }
            SyntaxPattern::Basic(fnis_animation) | SyntaxPattern::AnimObject(fnis_animation) => {
                let FNISAnimation { flag_set, anim_event, anim_file, .. } = &fnis_animation;

                if flag_set.flags.should_register_anim_file() {
                    all_anim_files.insert(*anim_file);
                }
                // FNIS leaves these events, and those of `-T`, to the behavior of the mod: it adds only those of `pa`
                // and `km` to the master.
                all_events.insert(Cow::Borrowed(*anim_event));
                // The events of `-T`: the mod's behavior sends them, and a script can only wait for an event
                // that the master has.
                all_events.extend(flag_set.triggers.iter().map(|trigger| Cow::Borrowed(trigger.event)));

                all_adsf_patches.extend(new_adsf_patch(owned_data, fnis_animation));
            }
        };
    }

    Ok(OneListPatch {
        animation_paths: all_anim_files,
        events: all_events,
        adsf_patches: all_adsf_patches,
        asdsf_patches: all_asdsf_patches,
        one_master_patches,
        seq_master_patches,
        one_mt_behavior_patches,
        seq_mt_behavior_patches,
        nested_behavior_patches,
        furniture_group_root_indexes,
        conversion_jobs,
    })
}

fn collect_seq_patch<'a>(
    owned_data: &'a OwnedFnisInjection,
    sequenced_animation: SequencedAnimation<'a>,
) -> (DashSet<&'a str>, DashSet<Cow<'a, str>>, Vec<AdsfPatch<'a>>) {
    let files = DashSet::default();
    let events = DashSet::default();

    let adsf_patches: Vec<AdsfPatch<'a>> = sequenced_animation
        .animations
        .into_iter()
        .flat_map(|fnis_animation| {
            let FNISAnimation { flag_set, anim_file, anim_event, .. } = &fnis_animation;

            if flag_set.flags.should_register_anim_file() {
                files.insert(*anim_file);
            }
            events.insert(Cow::Borrowed(*anim_event));
            // See `Basic`: the events of `-T`.
            for trigger in &flag_set.triggers {
                events.insert(Cow::Borrowed(trigger.event));
            }

            new_adsf_patch(owned_data, fnis_animation)
        })
        .collect();

    (files, events, adsf_patches)
}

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

fn new_adsf_patch<'a>(owned_data: &'a OwnedFnisInjection, fnis_animation: FNISAnimation<'a>) -> Vec<AdsfPatch<'a>> {
    use crate::adsf::PatchKind;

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

/// By examining the FNIS output using `git diff`, I discovered that executing
/// `PairedAndKillMove` via `AIProcess::PlayIdle` requires applying a patch to
/// `AnimSet`.
///
/// The following is the patch resulting from that debugging.
///
/// NPC uses the original animation event, while Player uses the `pa_`-prefixed
/// event generated by FNIS.
fn new_asdsf_patch<'a>(
    owned_data: &'a OwnedFnisInjection,
    anim_event: &'a str,
    anim_file: &str,
) -> Vec<AsdsfPatch<'a>> {
    use crate::asdsf::PatchKind;

    let priority = owned_data.priority;
    let namespace = &owned_data.namespace;

    let anim_info = new_anim_info(owned_data, anim_file);

    // It seems there's no problem with using the same ID for both players and NPCs.
    let id = owned_data.next_asdsf_id();

    let make_patch = |anim_event: &'a str, player: bool| -> PatchKind<'a> {
        let event = if player { Cow::Owned(format!("pa_{anim_event}")) } else { Cow::Borrowed(anim_event) };

        PatchKind::AddSet {
            set: AnimSet { triggers: vec![event], anim_infos: vec![anim_info], ..AnimSet::default() },
            replaces: true,
            // FNIS counts all its mods in one go: `NPCFNIS1Start.txt`. Here each mod counts its own, and
            // the sets of one would take the place of another's.
            file_name: format!("{}FNIS_{namespace}_{id}Start.txt", if player { "Player" } else { "NPC" }).into(),
        }
    };

    let npc_patch = make_patch(anim_event, false);
    let player_patch = make_patch(anim_event, true);

    vec![
        AsdsfPatch { target: "DefaultFemaleData~DefaultFemale", id: namespace, priority, patch: npc_patch.clone() },
        AsdsfPatch { target: "DefaultFemaleData~DefaultFemale", id: namespace, priority, patch: player_patch.clone() },
        AsdsfPatch { target: "DefaultMaleData~DefaultMale", id: namespace, priority, patch: npc_patch },
        AsdsfPatch { target: "DefaultMaleData~DefaultMale", id: namespace, priority, patch: player_patch },
    ]
}

/// FNIS also adds the file of a kill move (`km`, not `pa`) to the sets of bare hands: `$KMH$` of its
/// `animationsetdatasinglefile_TEMPLATE.txt`. Its output for "Low-blow human-human killmoves" has them there.
fn new_kill_move_asdsf_patch<'a>(owned_data: &'a OwnedFnisInjection, anim_file: &str) -> Vec<AsdsfPatch<'a>> {
    let anim_info = new_anim_info(owned_data, anim_file);
    let priority = owned_data.priority;

    ["DefaultFemaleData~DefaultFemale", "DefaultMaleData~DefaultMale"]
        .into_iter()
        .flat_map(|target| ["H2HDual.txt", "H2HSolo.txt"].map(|file_name| (target, file_name)))
        .map(|(target, file_name)| AsdsfPatch {
            target,
            id: &owned_data.namespace,
            priority,
            patch: crate::asdsf::PatchKind::EditSet {
                file_name,
                patch: SetPatch::push_anim_infos(vec![anim_info], priority),
            },
        })
        .collect()
}

/// An animation of the list file, as `animationsetdatasinglefile.txt` has it.
fn new_anim_info(owned_data: &OwnedFnisInjection, anim_file: &str) -> AnimInfo {
    let base_dir = owned_data.behavior_entry.base_dir.replace('/', "\\");
    let namespace = &owned_data.namespace;

    // NOTE: need lowercase
    let lower_anim_file = format!("meshes\\{base_dir}\\animations\\{namespace}\\{anim_file}").to_lowercase();
    let (parent, file_stem) = split_game_path(&lower_anim_file);

    AnimInfo {
        hashed_path: skyrim_crc::calc_crc32(parent),
        hashed_file_name: skyrim_crc::calc_crc32(file_stem),
        ascii_extension: AnimInfo::HKX,
    }
}

/// A creature has the files of its kill moves in the set that is always there, not in one for each event as
/// a human: most creatures have only that set.
fn new_creature_asdsf_patch<'a>(
    owned_data: &'a OwnedFnisInjection,
    anim_set: &'static str,
    anim_file: &str,
) -> Vec<AsdsfPatch<'a>> {
    let anim_info = new_anim_info(owned_data, anim_file);
    let priority = owned_data.priority;

    let entry = owned_data.behavior_entry;
    let skeleton = entry.is_draugr().then_some(DRAUGR_SKELETON.anim_data_key);
    core::iter::once(entry.anim_data_key)
        .chain(skeleton)
        .map(|key| {
            // `TrollProject~1` -> `TrollProjectData~TrollProject`
            let project = key.split_once('~').map_or(key, |(project, _)| project);
            AsdsfPatch {
                target: owned_data.keep(format!("{project}Data~{project}")),
                id: &owned_data.namespace,
                priority,
                patch: crate::asdsf::PatchKind::EditSet {
                    file_name: anim_set,
                    patch: SetPatch::push_anim_infos(vec![anim_info], priority),
                },
            }
        })
        .collect()
}

/// Splits a path as the game writes it into its directory and the file name without its extension.
///
/// It is hashed for `animationsetdatasinglefile.txt`, so it has to come out the same on any OS: not
/// with `std::path`, which on Unix doesn't see `\` as a separator and takes the whole as a file name.
///
/// e.g. `meshes\actors\character\animations\foo\bar.hkx` -> (`meshes\actors\character\animations\foo`, `bar`)
fn split_game_path(path: &str) -> (&str, &str) {
    let (parent, file) = path.rsplit_once(['\\', '/']).unwrap_or(("", path));
    let stem = file.rsplit_once('.').map_or(file, |(stem, _extension)| if stem.is_empty() { file } else { stem });
    (parent, stem)
}

#[cfg(test)]
mod tests {
    use super::split_game_path;

    #[test]
    fn a_game_path_splits_the_same_on_any_os() {
        let foo = "meshes\\actors\\character\\animations\\foo";
        assert_eq!(split_game_path("meshes\\actors\\character\\animations\\foo\\bar.hkx"), (foo, "bar"));
        // A list file may go up, or use the other separator. Only the last one counts.
        assert_eq!(split_game_path("a\\foo\\..\\bar.hkx"), ("a\\foo\\..", "bar"));
        assert_eq!(split_game_path("a\\foo/bar.hkx"), ("a\\foo", "bar"));
        // Only the last extension goes, and a name of only an extension stays.
        assert_eq!(split_game_path("a\\bar.1.hkx"), ("a", "bar.1"));
        assert_eq!(split_game_path("a\\.hkx"), ("a", ".hkx"));
        assert_eq!(split_game_path("bar"), ("", "bar"));
    }
}
