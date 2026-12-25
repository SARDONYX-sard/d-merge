pub mod owned;

use std::sync::LazyLock;

use crate::{
    PriorityMap,
    collect::owned::{OwnedFnisInjection, collect_fnis_injection},
    errors::Error,
    patch_gen::generated_behaviors::{AUXBONES, BehaviorEntry, CREATURES, HUMANOID, PLANTS_ACTIVATORS, SKELETONS},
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
/// - `fnis_entries`: namespace -> priority, e.g. `XPMSE` -> `3`
///
/// Two directories of `mods/*` with the same namespace have the same priority. The later path wins there.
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

    let mut handles = tokio::task::JoinSet::new();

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
                let Some(&priority) = fnis_entries.get(namespace) else {
                    #[cfg(feature = "tracing")]
                    tracing::trace!(namespace, "Skipping namespace not present in fnis_entries");
                    continue;
                };

                #[cfg(feature = "tracing")]
                tracing::debug!(namespace, priority, base_dir = entry.base_dir, "Spawning FNIS injection task");

                // Creatures of one folder (`canine`: dog and wolf) share the folders of the mods. A mod may
                // have the list of only one of them.
                if is_list_of_another_creature(&ns_path, entry, namespace) {
                    #[cfg(feature = "tracing")]
                    tracing::trace!(namespace, entry.behavior_object, "Skipping a creature without a list");
                    continue;
                }

                let namespace = namespace.to_string();
                let entry: &'static BehaviorEntry = entry;

                handles.spawn(async move { collect_fnis_injection(&ns_path, entry, &namespace, priority).await });
            }
        }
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

/// `entry` has no list in `ns_path`, but another behavior of the same folder has one.
///
/// Without any list, it is not skipped: the missing list is an error then.
fn is_list_of_another_creature(ns_path: &std::path::Path, entry: &BehaviorEntry, namespace: &str) -> bool {
    let has_list = |entry: &BehaviorEntry| ns_path.join(owned::list_file_name(entry, namespace)).is_file();
    !has_list(entry)
        && ALL_ENTRIES
            .iter()
            .any(|other| other.base_dir == entry.base_dir && !std::ptr::eq(*other, entry) && has_list(other))
}

#[cfg(test)]
mod tests {
    use rayon::prelude::*;

    use super::*;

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
