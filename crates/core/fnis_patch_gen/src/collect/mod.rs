pub mod owned;

use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
};

use fast_hash::{HashMap, HashSet};

use crate::{
    PriorityMap,
    collect::owned::{OwnedFnisInjection, collect_fnis_injection},
    errors::Error,
    generated_behaviors::{AUXBONES, BehaviorEntry, CREATURES, HUMANOID, PLANTS_ACTIVATORS, SKELETONS},
};

static ALL_ENTRIES: LazyLock<Vec<&'static BehaviorEntry>> = LazyLock::new(|| {
    HUMANOID
        .values()
        .chain(CREATURES.values())
        .chain(SKELETONS.values().filter(|e| e.behavior_object != "draugr"))
        .chain(AUXBONES.values())
        .chain(PLANTS_ACTIVATORS.values())
        .collect()
});

/// Reads the lists of the mods in `fnis_entries`, in load order.
///
/// - `skyrim_data_dir`: e.g. `D:/Skyrim/Data`, or `D:/MO2/mods/*`
/// - `fnis_entries`: namespace or path -> priority, e.g. `XPMSE` -> `3`. See `PatchMaps::fnis_entries`.
///
/// # Same namespace
/// `mods/*` can have a list more than once, e.g. of two versions of a mod. Only that of the highest priority is read (of
/// the same one: the last path), as MO2 shows the game only one: both number their new classes from 1, so the same id
/// would be of two classes.
///
/// ```text
/// 7: D:/MO2/mods/A/meshes/actors/character/animations/XPMSE/FNIS_XPMSE_List.txt    read
/// 3: D:/MO2/mods/B/meshes/actors/character/animations/XPMSE/FNIS_XPMSE_List.txt    skipped
/// ```
pub async fn collect_all_fnis_injections(
    skyrim_data_dir: &str,
    fnis_entries: &PriorityMap,
) -> (Vec<OwnedFnisInjection>, Vec<Error>) {
    #[cfg(feature = "tracing")]
    tracing::debug!(skyrim_data_dir, entry_count = ALL_ENTRIES.len(), "Starting FNIS injection collection");

    // In manual mode, you need to search everything in the `MO2/mods/*` directory as if it were the meshes directory.
    // That is why `data_dirs` is defined as a Vec.
    let data_dirs = jwalk_glob::glob_dirs(skyrim_data_dir);

    #[cfg(feature = "tracing")]
    tracing::debug!(count = data_dirs.len(), "Expanded skyrim_data_dir");

    let priorities = Priorities::new(fnis_entries);
    let mut lists = Vec::new();

    for data_dir in &data_dirs {
        for entry in ALL_ENTRIES.iter() {
            let animations_dir = data_dir.join("meshes").join(entry.base_dir).join("animations");

            #[cfg(feature = "tracing")]
            tracing::trace!(?animations_dir, "Scanning animations directory");

            let read_dir = match std::fs::read_dir(&animations_dir) {
                Ok(rd) => rd,
                Err(_e) => {
                    #[cfg(feature = "tracing")]
                    tracing::trace!(
                        ?animations_dir,
                        error = %_e,
                        "Skipping animations directory (not found or inaccessible)"
                    );
                    continue;
                }
            };

            for dir_entry in read_dir.flatten() {
                let Ok(file_type) = dir_entry.file_type() else {
                    continue;
                };
                if !file_type.is_dir() {
                    continue;
                }

                let ns_path = dir_entry.path();
                let Some(namespace) = ns_path.file_name().and_then(|n| n.to_str()) else {
                    #[cfg(feature = "tracing")]
                    tracing::trace!(?ns_path, "Skipping namespace dir with non-UTF8 name");
                    continue;
                };
                let Some((namespace, priority)) = priorities.get(data_dir, namespace) else {
                    #[cfg(feature = "tracing")]
                    tracing::trace!(namespace, "Skipping namespace not present in fnis_entries");
                    continue;
                };

                #[cfg(feature = "tracing")]
                tracing::debug!(namespace, priority, base_dir = entry.base_dir, "Found a FNIS mod");

                // Creatures of one folder (`canine`: dog and wolf) share the folders of the mods. A mod may
                // have the list of only one of them.
                if is_list_of_another_creature(&ns_path, entry, namespace) {
                    #[cfg(feature = "tracing")]
                    tracing::trace!(namespace, entry.behavior_object, "Skipping a creature without a list");
                    continue;
                }

                lists.push(FoundList { entry, namespace, priority, ns_path });
            }
        }
    }

    let mut handles = tokio::task::JoinSet::new();
    for FoundList { entry, namespace, priority, ns_path } in without_overwritten(lists) {
        let namespace = namespace.to_owned();
        handles.spawn(async move { collect_fnis_injection(&ns_path, entry, &namespace, priority).await });
    }

    let mut oks = Vec::new();
    let mut errs = Vec::new();
    while let Some(result) = handles.join_next().await {
        match result {
            Ok(Ok(v)) => {
                #[cfg(feature = "tracing")]
                tracing::trace!(namespace = v.namespace, "FNIS injection collected");
                oks.push(v);
            }
            Ok(Err(e)) => {
                #[cfg(feature = "tracing")]
                tracing::error!(error = %e, "FNIS injection task failed");
                errs.push(Error::from(e));
            }
            Err(join_err) => {
                #[cfg(feature = "tracing")]
                tracing::error!(error = %join_err, "FNIS injection task panicked");
                errs.push(Error::from(join_err));
            }
        }
    }

    // The tasks end in any order. The output must not depend on it.
    oks.sort_unstable_by(|a, b| a.load_order().cmp(&b.load_order()));

    #[cfg(feature = "tracing")]
    tracing::debug!(succeeded = oks.len(), failed = errs.len(), "FNIS injection collection complete");

    (oks, errs)
}

/// What `PatchMaps::fnis_entries` says, by what is found on the disk: (the namespace, the priority).
struct Priorities<'e> {
    /// e.g. (`D:/MO2/mods/A`, `XPMSE`)
    of_data_dir: HashMap<(&'e Path, &'e str), (&'e str, usize)>,
    /// In any data directory. e.g. `XPMSE`
    of_any: HashMap<&'e str, (&'e str, usize)>,
}

impl<'e> Priorities<'e> {
    fn new(fnis_entries: &'e PriorityMap) -> Self {
        let (mut of_data_dir, mut of_any) = (HashMap::default(), HashMap::default());
        for (key, &priority) in fnis_entries {
            let path = Path::new(key);
            match (stdx::path::dir_with(path, "meshes"), path.file_name().and_then(|name| name.to_str())) {
                (Some(data_dir), Some(namespace)) => {
                    of_data_dir.insert((data_dir, namespace), (namespace, priority));
                }
                _ => {
                    of_any.insert(key.as_str(), (key.as_str(), priority));
                }
            }
        }
        Self { of_data_dir, of_any }
    }

    /// `None`: the mod is off.
    fn get(&self, data_dir: &Path, namespace: &str) -> Option<(&'e str, usize)> {
        self.of_data_dir.get(&(data_dir, namespace)).or_else(|| self.of_any.get(namespace)).copied()
    }
}

/// A list of a mod that is on. Not read yet, and maybe not there: see [`is_list_of_another_creature`].
struct FoundList<'e> {
    entry: &'static BehaviorEntry,
    namespace: &'e str,
    priority: usize,
    /// e.g. `D:/MO2/mods/A/meshes/actors/character/animations/XPMSE`
    ns_path: PathBuf,
}

/// Leaves out the lists that are one file for the game with a list of a higher priority.
fn without_overwritten(mut lists: Vec<FoundList<'_>>) -> Vec<FoundList<'_>> {
    lists.sort_unstable_by(|a, b| (b.priority, &b.ns_path).cmp(&(a.priority, &a.ns_path)));

    let mut seen = HashSet::<_>::default();
    lists.retain(|FoundList { entry, namespace, ns_path, .. }| {
        // A directory with only animations must not hide the list of another mod.
        let is_read =
            !has_list(ns_path, entry, namespace) || seen.insert((entry.base_dir, entry.behavior_object, *namespace));

        #[cfg(feature = "tracing")]
        if !is_read {
            tracing::warn!("Skipped the FNIS list in `{}`: a mod of a higher priority has it too.", ns_path.display());
        }
        is_read
    });
    lists
}

/// `entry` has no list in `ns_path`, but another behavior of the same folder has one.
///
/// Without any list, it is not skipped: the missing list is an error then.
fn is_list_of_another_creature(ns_path: &Path, entry: &BehaviorEntry, namespace: &str) -> bool {
    !has_list(ns_path, entry, namespace)
        && ALL_ENTRIES.iter().any(|other| {
            other.base_dir == entry.base_dir && !std::ptr::eq(*other, entry) && has_list(ns_path, other, namespace)
        })
}

/// Is there a list of `entry` in `ns_path`? e.g. `D:/MO2/mods/A/meshes/actors/character/animations/XPMSE`
fn has_list(ns_path: &Path, entry: &BehaviorEntry, namespace: &str) -> bool {
    ns_path.join(owned::list_file_name(entry, namespace)).is_file()
}

#[cfg(test)]
mod tests {
    use rayon::prelude::*;

    use super::*;

    /// Reads `LISTS` of a temporary `mods/*`: (mod, behavior, namespace) of each list that is read, in load order.
    ///
    /// `entries`: a key with a `/` is a path in the `mods` directory.
    async fn read_lists(test_name: &str, entries: &[(&str, usize)]) -> Vec<(String, &'static str, String)> {
        const LISTS: [&str; 5] = [
            "A/meshes/actors/character/animations/XPMSE/FNIS_XPMSE_List.txt",
            "A/meshes/actors/canine/animations/XPMSE/FNIS_XPMSE_wolf_List.txt",
            "A/meshes/actors/canine/animations/XPMSE/FNIS_XPMSE_dog_List.txt", // another behavior than `wolf`
            "B/meshes/actors/character/animations/FNISFlyer/FNIS_FNISFlyer_List.txt",
            "C/meshes/actors/character/animations/XPMSE/FNIS_XPMSE_List.txt",
        ];
        let mods = std::env::temp_dir().join(format!("fnis_patch_gen_{test_name}_{}", std::process::id()));
        for list in LISTS {
            let path = mods.join(list);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }

        let key = |key: &str| if key.contains('/') { mods.join(key).display().to_string() } else { key.to_owned() };
        let priorities = entries.iter().map(|&(entry, priority)| (key(entry), priority)).collect();
        let (lists, errors) = collect_all_fnis_injections(&format!("{}/*", mods.display()), &priorities).await;
        std::fs::remove_dir_all(&mods).unwrap();

        assert!(errors.is_empty(), "{errors:?}");
        lists
            .into_iter()
            .map(|list| {
                let mod_dir = list.animations_mod_dir.strip_prefix(&mods).unwrap().iter().next().unwrap();
                (mod_dir.to_str().unwrap().to_owned(), list.behavior_entry.behavior_object, list.namespace)
            })
            .collect()
    }

    fn list(mod_dir: &str, behavior: &'static str, namespace: &str) -> (String, &'static str, String) {
        (mod_dir.to_owned(), behavior, namespace.to_owned())
    }

    const XPMSE_OF_A: &str = "A/meshes/actors/canine/animations/XPMSE";
    const XPMSE_OF_C: &str = "C/meshes/actors/character/animations/XPMSE";

    #[tokio::test]
    async fn the_last_path_of_a_namespace_is_read() {
        let expected = [
            list("A", "dog", "XPMSE"),
            list("A", "wolf", "XPMSE"),
            list("C", "character", "XPMSE"),
            list("B", "character", "FNISFlyer"),
        ];
        assert_eq!(read_lists("namespace", &[("XPMSE", 0), ("FNISFlyer", 1)]).await, expected);
    }

    #[tokio::test]
    async fn the_highest_priority_is_read() {
        let of_a = [list("A", "dog", "XPMSE"), list("A", "wolf", "XPMSE"), list("A", "character", "XPMSE")];
        assert_eq!(read_lists("highest", &[(XPMSE_OF_A, 7), (XPMSE_OF_C, 3)]).await, of_a);
    }

    #[tokio::test]
    async fn a_mod_that_is_off_is_not_read() {
        assert_eq!(read_lists("off", &[(XPMSE_OF_C, 3)]).await, [list("C", "character", "XPMSE")]);
    }

    #[tokio::test]
    #[ignore = "local only"]
    async fn test_parse_relative_path() {
        let output_path = "../../../dummy/debug/collect_all_fnis_injections.log";

        let fnis_entries = ["BiS_WashMe", "FNISFlyer", "FNISZoo", "XPMSE", "TKDodge"]
            .into_par_iter()
            .enumerate()
            .map(|(idx, namespace)| (namespace.to_string(), idx))
            .collect();
        let res = collect_all_fnis_injections("../../../dummy/fnis_test_mods/*", &fnis_entries).await;

        std::fs::write(output_path, format!("{res:#?}")).unwrap();
    }
}
