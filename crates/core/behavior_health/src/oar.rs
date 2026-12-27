//! The files that Open Animation Replacer adds to the animations of a character.
//!
//! ```text
//! <project>/animations/OpenAnimationReplacer/<mod>/<sub mod>/male/mt_idle.hkx              animations/male/mt_idle.hkx
//! <project>/animations/OpenAnimationReplacer/<mod>/<sub mod>/_variants_mt_idle/a.hkx       animations/mt_idle.hkx
//! <project>/animations/DynamicAnimationReplacer/_CustomConditions/<priority>/mt_idle.hkx   animations/mt_idle.hkx
//! <project>/animations/DynamicAnimationReplacer/<plugin>/<form id>/mt_idle.hkx             animations/mt_idle.hkx
//! ```
//! A file is added for each character of the project that has the animation it replaces.
use std::path::{Path, PathBuf};

use fast_hash::HashMap;
use rayon::prelude::*;

use crate::game_path::normalize;

const ROOTS: [&str; 2] = ["OpenAnimationReplacer", "DynamicAnimationReplacer"];

/// Which animation the file replaces. `None`: it is no replacement.
///
/// `path`: under the directory of the project and normalized.
/// e.g. `animations/openanimationreplacer/a/b/mt_idle.hkx` -> `animations/mt_idle.hkx`
pub(crate) fn replaced_animation(path: &str) -> Option<String> {
    let path = path.strip_prefix("animations/")?;
    if !path.ends_with(".hkx") {
        return None;
    }

    let mut parts = path.splitn(4, '/');
    let root = parts.next()?;
    if !ROOTS.iter().any(|name| name.eq_ignore_ascii_case(root)) {
        return None;
    }
    let inner = parts.nth(2)?; // after the mod and the sub mod

    let (dir, _) = inner.rsplit_once('/').unwrap_or_default();
    let (above, dir_name) = dir.rsplit_once('/').unwrap_or(("", dir));
    Some(match dir_name.strip_prefix("_variants_") {
        Some(name) if above.is_empty() => format!("animations/{name}.hkx"),
        Some(name) => format!("animations/{above}/{name}.hkx"),
        None => format!("animations/{inner}"),
    })
}

/// All files that may be replacements in this project: the normalized path under `data_dir`, and the path to open.
/// The normalized one opens nothing where case matters (Linux).
///
/// e.g. `meshes/actors/bear/animations/openanimationreplacer/a/b/idle.hkx`
///   -> `<data_dir>/meshes/actors/bear/animations/OpenAnimationReplacer/A/B/Idle.hkx`
pub(crate) fn files_of_project(data_dir: &Path, project_dir: &str) -> HashMap<String, PathBuf> {
    let animations = data_dir.join(project_dir).join("animations");
    ROOTS
        .par_iter()
        .map(|root| animations.join(root))
        .filter(|root| root.is_dir())
        .flat_map(jwalk_glob::walk_files)
        .filter_map(|file| Some((normalize(&file.strip_prefix(data_dir).ok()?.to_string_lossy()), file)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replaced(inner: &str) -> Option<String> {
        replaced_animation(&format!("animations/{inner}"))
    }

    #[test]
    fn a_replacement_has_the_path_of_the_animation_below_its_sub_mod() {
        assert_eq!(replaced("openanimationreplacer/a/b/idle.hkx").unwrap(), "animations/idle.hkx");
        assert_eq!(replaced("openanimationreplacer/a/b/male/idle.hkx").unwrap(), "animations/male/idle.hkx");
        assert_eq!(replaced("dynamicanimationreplacer/_customconditions/10/idle.hkx").unwrap(), "animations/idle.hkx");
    }

    #[test]
    fn each_variant_replaces_the_animation_its_directory_names() {
        assert_eq!(replaced("openanimationreplacer/a/b/_variants_idle/1.hkx").unwrap(), "animations/idle.hkx");
        assert_eq!(
            replaced("openanimationreplacer/a/b/male/_variants_idle/1.hkx").unwrap(),
            "animations/male/idle.hkx"
        );
    }

    #[test]
    fn the_files_of_both_replacers_are_found() {
        let data_dir = std::env::temp_dir().join(format!("behavior_health_oar_{}", std::process::id()));
        let animations = data_dir.join("meshes/actors/bear/animations");
        for file in
            ["OpenAnimationReplacer/A/B/Idle.hkx", "DynamicAnimationReplacer/_CustomConditions/1/run.hkx", "c.hkx"]
        {
            let path = animations.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }

        let files = files_of_project(&data_dir, "meshes/actors/bear");
        assert!(files.values().all(|path| path.is_file()), "{files:?}");
        std::fs::remove_dir_all(&data_dir).unwrap();

        let mut replaced: Vec<_> =
            files.keys().filter_map(|path| replaced_animation(path.strip_prefix("meshes/actors/bear/")?)).collect();
        replaced.sort_unstable();
        assert_eq!(files.len(), 2);
        assert_eq!(replaced, ["animations/idle.hkx", "animations/run.hkx"]);
    }

    #[test]
    fn other_files_replace_nothing() {
        assert_eq!(replaced("openanimationreplacer/a/b/config.json"), None);
        assert_eq!(replaced("openanimationreplacer/a/idle.hkx"), None);
        assert_eq!(replaced("fnisflyer/a/b/idle.hkx"), None);
    }
}
