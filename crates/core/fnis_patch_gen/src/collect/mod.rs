pub mod owned;

use std::path::{Path, PathBuf};

use behavior_table::fnis::{self, BehaviorEntry};
use fast_hash::{HashMap, HashSet};
use rayon::{iter::Either, prelude::*};

use crate::{
    PriorityMap,
    collect::owned::{OwnedFnisInjection, read_list},
    errors::{Error, FnisError},
};

/// Reads the lists of the mods in `fnis_entries`, in load order.
///
/// `fnis_entries`: e.g. `D:/MO2/mods/A/meshes/actors/character/animations/XPMSE` -> `3`. See `PatchMaps::fnis_entries`.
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
///
/// # Where it looks
/// `mods/*` can have hundreds of mods, and most have nothing for FNIS. So only the data directories in the paths of
/// `fnis_entries` are looked into, and there only the directories that FNIS knows, each once (see [`fnis::directories`]).
#[must_use]
pub fn collect_all_fnis_injections(fnis_entries: &PriorityMap) -> (Vec<OwnedFnisInjection>, Vec<Error>) {
    let (mods, wrong_paths) = mods_by_data_dir(fnis_entries);
    let directories: Vec<_> = fnis::directories().collect();

    #[cfg(feature = "tracing")]
    tracing::debug!(count = mods.len(), "Looking for FNIS lists in the data directories");

    let lists: Vec<_> = mods
        .par_iter()
        .flat_map(|(data_dir, mods)| directories.par_iter().map(move |entries| (data_dir, mods, *entries)))
        .flat_map_iter(|(data_dir, mods, entries)| lists_in(data_dir, mods, entries))
        .collect();

    let (mut oks, mut errs): (Vec<_>, Vec<_>) =
        without_overwritten(lists).into_par_iter().partition_map(|found| match found.into_injection() {
            Ok(injection) => Either::Left(injection),
            Err(error) => Either::Right(Error::from(error)),
        });
    oks.sort_unstable_by(|a, b| a.load_order().cmp(&b.load_order()));
    errs.extend(wrong_paths.into_iter().map(Error::from));

    #[cfg(feature = "tracing")]
    tracing::debug!(succeeded = oks.len(), failed = errs.len(), "FNIS injection collection complete");

    (oks, errs)
}

/// The mods that are on in one data directory: namespace -> priority. e.g. `XPMSE` -> `3`
type Mods<'e> = HashMap<&'e str, usize>;

/// `D:/MO2/mods/A/meshes/actors/bear/animations/FNISZoo` -> `D:/MO2/mods/A`: `FNISZoo`
///
/// Which creature the path is of does not matter: a mod is on for all of them.
fn mods_by_data_dir(fnis_entries: &PriorityMap) -> (HashMap<&Path, Mods<'_>>, Vec<FnisError>) {
    let mut by_dir: HashMap<_, Mods<'_>> = HashMap::default();
    let mut wrong_paths = Vec::new();
    for (key, &priority) in fnis_entries {
        let path = Path::new(key);
        match (stdx::path::dir_with(path, "meshes"), path.file_name().and_then(|name| name.to_str())) {
            (Some(data_dir), Some(namespace)) => {
                // A mod can have a path for each of its creatures: the highest, whatever the order of the map.
                let of_mod = by_dir.entry(data_dir).or_default().entry(namespace).or_insert(priority);
                *of_mod = priority.max(*of_mod);
            }
            _ => wrong_paths.push(FnisError::NotInMeshes { path: path.to_path_buf() }),
        }
    }
    (by_dir, wrong_paths)
}

/// The lists of all mods that are on, in one directory of FNIS.
///
/// `entries`: all that are in that directory. e.g. `[dog, wolf]`: `<data_dir>/meshes/actors/canine/animations/*`
fn lists_in<'e>(data_dir: &Path, mods: &Mods<'e>, entries: &'static [BehaviorEntry]) -> Vec<FoundList<'e>> {
    let Some(first) = entries.first() else { return Vec::new() };
    let animations_dir = stdx::path::joined(data_dir, &["meshes", first.base_dir, "animations"]);
    // Most mods have only one or two of the directories.
    let Ok(dirs) = std::fs::read_dir(&animations_dir) else { return Vec::new() };

    let mut found = Vec::new();
    for dir in dirs.flatten() {
        let name = dir.file_name();
        if let Some((&namespace, &priority)) = name.to_str().and_then(|name| mods.get_key_value(name)) {
            let ns_path = dir.path();
            // Not `DirEntry::file_type`: a link to a directory is one too.
            if ns_path.is_dir() {
                found.extend(lists_of_mod(&ns_path, entries, namespace, priority));
            }
        }
    }
    found
}

/// The lists of one mod: one for each of `entries`, but a mod may have that of only one of them.
///
/// Without any list, all are returned: the missing list is an error then.
fn lists_of_mod<'e>(
    ns_path: &Path,
    entries: &'static [BehaviorEntry],
    namespace: &'e str,
    priority: usize,
) -> Vec<FoundList<'e>> {
    let read = |entry| FoundList {
        entry,
        namespace,
        priority,
        ns_path: ns_path.to_path_buf(),
        content: read_list(ns_path, entry, namespace),
    };
    let mut lists: Vec<_> = entries.iter().map(read).collect();
    if lists.iter().any(FoundList::is_there) {
        lists.retain(FoundList::is_there);
    }
    lists
}

/// A list of a mod that is on, or why it could not be read.
struct FoundList<'e> {
    entry: &'static BehaviorEntry,
    namespace: &'e str,
    priority: usize,
    /// e.g. `D:/MO2/mods/A/meshes/actors/character/animations/XPMSE`
    ns_path: PathBuf,
    content: Result<String, FnisError>,
}

impl FoundList<'_> {
    /// A list that cannot be read is there too.
    fn is_there(&self) -> bool {
        !matches!(&self.content, Err(FnisError::FailedReadingListFile { source, .. })
            if source.kind() == std::io::ErrorKind::NotFound)
    }

    fn into_injection(self) -> Result<OwnedFnisInjection, FnisError> {
        let Self { entry, namespace, priority, ns_path, content } = self;
        Ok(OwnedFnisInjection::of_list(ns_path, entry, namespace, priority, content?))
    }
}

/// Leaves out the lists that are one file for the game with a list of a higher priority.
fn without_overwritten(mut lists: Vec<FoundList<'_>>) -> Vec<FoundList<'_>> {
    lists.sort_unstable_by(|a, b| (b.priority, &b.ns_path).cmp(&(a.priority, &a.ns_path)));

    let mut seen = HashSet::<_>::default();
    lists.retain(|found| {
        // A directory with only animations must not hide the list of another mod.
        let is_read = !found.is_there() || seen.insert((found.entry.behavior_object, found.namespace));

        #[cfg(feature = "tracing")]
        if !is_read {
            let path = found.ns_path.display();
            tracing::warn!("Skipped the FNIS list in `{path}`: a mod of a higher priority has it too.");
        }
        is_read
    });
    lists
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads `LISTS` of a temporary `mods/*`: (mod, behavior, namespace) of each list that is read, in load order.
    ///
    /// `entries`: paths in the `mods` directory.
    fn read_lists(test_name: &str, entries: &[(&str, usize)]) -> Vec<(String, &'static str, String)> {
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

        let key = |path: &str| mods.join(path).display().to_string();
        let entries = entries.iter().map(|&(path, priority)| (key(path), priority)).collect();
        let (lists, errors) = collect_all_fnis_injections(&entries);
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
    const FLYER_OF_B: &str = "B/meshes/actors/character/animations/FNISFlyer";

    #[test]
    fn the_last_path_of_a_namespace_is_read() {
        let expected = [
            list("A", "dog", "XPMSE"),
            list("A", "wolf", "XPMSE"),
            list("C", "character", "XPMSE"),
            list("B", "character", "FNISFlyer"),
        ];
        assert_eq!(read_lists("namespace", &[(XPMSE_OF_A, 0), (XPMSE_OF_C, 0), (FLYER_OF_B, 1)]), expected);
    }

    #[test]
    fn the_highest_priority_is_read() {
        let of_a = [list("A", "dog", "XPMSE"), list("A", "wolf", "XPMSE"), list("A", "character", "XPMSE")];
        assert_eq!(read_lists("highest", &[(XPMSE_OF_A, 7), (XPMSE_OF_C, 3)]), of_a);
    }

    #[test]
    fn a_mod_that_is_off_is_not_read() {
        assert_eq!(read_lists("off", &[(XPMSE_OF_C, 3)]), [list("C", "character", "XPMSE")]);
    }

    #[test]
    fn a_path_without_meshes_is_an_error() {
        let (lists, errors) = collect_all_fnis_injections(&std::iter::once(("XPMSE".to_owned(), 0)).collect());
        assert!(lists.is_empty());
        assert!(
            matches!(errors.as_slice(), [Error::FnisError { source: FnisError::NotInMeshes { .. } }]),
            "{errors:?}"
        );
    }

    #[test]
    #[ignore = "local only"]
    fn test_parse_relative_path() {
        let paths = |namespace| {
            jwalk_glob::glob_dirs(&format!("{}/meshes/**/animations/{namespace}", test_data::FNIS_MODS_GLOB))
        };
        let fnis_entries = ["BiS_WashMe", "FNISFlyer", "FNISZoo", "XPMSE", "TKDodge"]
            .into_iter()
            .enumerate()
            .flat_map(|(idx, namespace)| {
                paths(namespace).into_iter().map(move |path| (path.display().to_string(), idx))
            })
            .collect();
        let res = collect_all_fnis_injections(&fnis_entries);

        test_data::write_output("collect_all_fnis_injections.log", format!("{res:#?}")).unwrap();
    }
}
