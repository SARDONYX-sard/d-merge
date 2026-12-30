use std::path::Path;

use mod_info::ModInfo;
pub use mod_info::ModType;
use rayon::{iter::Either, prelude::*};

/// Represents a single mod entry.
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)] // Need hash to dnd
pub struct ModItem {
    /// Whether the mod is enabled.
    pub enabled: bool,
    /// - Nemesis/FNIS(vfs): e.g. `aaaa`
    /// - Nemesis(manual): e.g. `<skyrim data dir>/Nemesis_Engine/mod/aaaa`
    /// - FNIS(manual): e.g. `<skyrim data dir>/meshes/actors/character/animations/aaaa`
    pub id: String,
    /// Display name of the mod.
    pub name: String,
    /// Mod source site.
    pub site: String,
    /// Load priority.
    pub priority: usize,

    /// Mod type. Nemesis, FNIS
    #[serde(default)]
    pub mod_type: ModType,
}

impl ModItem {
    /// Is it the Nemesis mod of this mod code? FNIS mods have none.
    ///
    /// e.g. the id `tudm` (VFS) or `D:/mods/a/Nemesis_Engine/mod/tudm` (manual) with `tudm` -> `true`
    pub fn is_of_code(&self, code: &str) -> bool {
        let last = Path::new(&self.id).file_name();
        self.mod_type != ModType::Fnis && last.is_some_and(|last| last.eq_ignore_ascii_case(code))
    }

    /// The directory of its patches. `None`: FNIS, generated from elsewhere. `vfs_data_dir`: the Skyrim data
    /// directory, in VFS mode.
    ///
    /// e.g. the id `aaaa` in `D:/Data` -> `D:/Data/Nemesis_Engine/mod/aaaa`; in manual mode, the id is the directory
    pub fn patch_dir(&self, vfs_data_dir: Option<&str>) -> Option<String> {
        let engine = match self.mod_type {
            ModType::Nemesis => "Nemesis_Engine",
            ModType::NemesisExt => "Nemesis_EngineExt",
            ModType::Fnis => return None,
        };
        let id = &self.id;
        Some(vfs_data_dir.map_or_else(|| id.clone(), |data_dir| format!("{data_dir}/{engine}/mod/{id}")))
    }
}

/// Is the mod of this code merged? Manual mode can list a mod of one code twice: one that is on is enough.
pub fn is_code_on(list: &[ModItem], code: &str) -> bool {
    list.iter().any(|item| item.enabled && item.is_of_code(code))
}

/// Inherit priority/enabled from old list.
/// New items are appended in alphabetical order.
/// Final priorities are always normalized.
///
/// # FNIS
/// In manual mode, the id is the path of the first creature the mod has a list of. It is another one after an update of
/// the mod adds a creature: the same namespace in the same data directory is the same mod.
///
/// ```text
/// old: D:/mods/Zoo/meshes/actors/bear/animations/FNISZoo (on, 5)
/// new: D:/mods/Zoo/meshes/actors/ambient/chicken/animations/FNISZoo (on, 5)
/// ```
///
/// Up to 3.0.0-beta.1, the id was the namespace: all mods of it take over what that had.
///
/// ```text
/// old: XPMSE (on, 36)    new: D:/mods/A/meshes/actors/character/animations/XPMSE (on, 36)
///                             D:/mods/B/meshes/actors/character/animations/XPMSE (on, 37)
/// ```
pub fn inherit_reorder_cast(old: &[ModItem], new: Vec<ModInfo>) -> Vec<ModItem> {
    let old_map: fast_hash::HashMap<&str, (bool, usize)> =
        old.par_iter().map(|m| (m.id.as_str(), (m.enabled, m.priority))).collect();
    let old_fnis: fast_hash::HashMap<(&Path, &str), (bool, usize)> = {
        let fnis = old.par_iter().filter(|m| m.mod_type == ModType::Fnis);
        fnis.filter_map(|m| Some((fnis_place(&m.id)?, (m.enabled, m.priority)))).collect()
    };

    let old_of = |info: &ModInfo| {
        let of_fnis = || {
            let (data_dir, namespace) = fnis_place(&info.id).filter(|_| info.mod_type == ModType::Fnis)?;
            old_fnis.get(&(data_dir, namespace)).or_else(|| old_map.get(namespace))
        };
        old_map.get(info.id.as_str()).or_else(of_fnis).copied()
    };

    let (mut with_old, mut without_old): (Vec<ModItem>, Vec<ModItem>) = new.into_par_iter().partition_map(|info| {
        if let Some((enabled, priority)) = old_of(&info) {
            Either::Left(ModItem {
                enabled,
                id: info.id,
                name: info.name,
                site: info.site,
                priority,
                mod_type: info.mod_type,
            })
        } else {
            Either::Right(ModItem {
                enabled: false,
                id: info.id,
                name: info.name,
                site: info.site,
                priority: 0, // temporary
                mod_type: info.mod_type,
            })
        }
    });

    rayon::join(
        // Existing mods: order by old priority. FNIS mods can have got the same one.
        || with_old.par_sort_unstable_by(|a, b| (a.priority, &a.id).cmp(&(b.priority, &b.id))),
        // New mods: alphabetical
        || without_old.par_sort_unstable_by(|a, b| a.id.cmp(&b.id)),
    );
    with_old.par_extend(without_old);

    // Final deterministic normalization
    with_old.par_iter_mut().enumerate().for_each(|(index, item)| item.priority = index);

    with_old
}

/// The data directory and the namespace of a FNIS mod in manual mode: the same whichever creature its id is of.
/// `None`: the id is no path.
///
/// e.g. `D:/mods/Zoo/meshes/actors/bear/animations/FNISZoo` -> `(D:/mods/Zoo, FNISZoo)`
fn fnis_place(id: &str) -> Option<(&Path, &str)> {
    let path = Path::new(id);
    Some((stdx::path::dir_with(path, "meshes")?, path.file_name()?.to_str()?))
}

/// Reorder priorities:
/// 1. Sort mods by type:
///    Nemesis -> NemesisExt -> FNIS
/// 2. Sort mods alphabetically within each type.
/// 3. Reassign priorities sequentially starting from `0`.
pub fn reorder_mods_priorities(mods: &mut [ModItem]) {
    const fn mod_type_rank(mod_type: &ModType) -> u8 {
        match mod_type {
            ModType::Nemesis => 0,
            ModType::NemesisExt => 1,
            ModType::Fnis => 2,
        }
    }

    mods.par_sort_unstable_by(|a, b| {
        mod_type_rank(&a.mod_type).cmp(&mod_type_rank(&b.mod_type)).then_with(|| a.id.cmp(&b.id))
    });
    mods.par_iter_mut().enumerate().for_each(|(priority, item)| {
        item.priority = priority;
    });
}

/// Disable duplicate mods and keep only the first occurrence enabled.
///
/// Duplicate detection uses:
///
/// 1. The full `id` for VFS mods.
/// 2. The last path component of `id` for manual mode mods.
///
/// The first occurrence of a duplicate group remains unchanged.
/// All subsequent duplicates are disabled.
///
/// This function does not modify mod ordering or priorities.
///
/// # Purpose of this function
///
/// In manual mode, applying patches with the same ID but different versions results in the simultaneous addition
/// of different classes to the same pointer, causing a `tailing char 0` error. This function prevents that.
pub fn dedup_mods_by_id(mods: &mut [ModItem]) {
    use std::path::Path;

    use fast_hash::HashSet;

    let mut seen = HashSet::<_>::default();

    for item in mods {
        let key = Path::new(&item.id).file_name().and_then(|x| x.to_str()).unwrap_or(&item.id);

        if !seen.insert(key) {
            item.enabled = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_gaps_and_non_zero_start() {
        let old = vec![
            ModItem {
                enabled: true,
                id: "b".into(),
                name: "B".into(),
                site: "x".into(),
                priority: 10,
                mod_type: ModType::Nemesis,
            },
            ModItem {
                enabled: true,
                id: "a".into(),
                name: "A".into(),
                site: "x".into(),
                priority: 3,
                mod_type: ModType::Nemesis,
            },
        ];

        let new = vec![
            ModInfo {
                id: "a".into(),
                name: "A".into(),
                site: "x".into(),
                mod_type: ModType::Nemesis,
                ..Default::default()
            },
            ModInfo {
                id: "b".into(),
                name: "B".into(),
                site: "x".into(),
                mod_type: ModType::Fnis,
                ..Default::default()
            },
            ModInfo {
                id: "c".into(),
                name: "C".into(),
                site: "x".into(),
                mod_type: ModType::Fnis,
                ..Default::default()
            },
        ];

        let result = inherit_reorder_cast(&old, new);

        let priorities: Vec<usize> = result.iter().map(|m| m.priority).collect();
        assert_eq!(priorities, vec![0, 1, 2]);

        let ids: Vec<&str> = result.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b", "c"]);
    }

    #[test]
    fn fnis_mods_take_over_what_their_namespace_had() {
        let item = |id: &str, enabled, priority| ModItem { id: id.into(), enabled, priority, ..Default::default() };
        let old = [item("XPMSE", true, 0), item("D:/mods/C/Nemesis_Engine/mod/tudm", true, 1), item("Off", false, 2)];
        let ids = [
            ("D:/mods/B/meshes/actors/character/animations/XPMSE", ModType::Fnis),
            ("D:/mods/A/meshes/actors/character/animations/XPMSE", ModType::Fnis),
            ("D:/mods/A/meshes/actors/character/animations/Off", ModType::Fnis),
            ("D:/mods/A/Nemesis_Engine/mod/XPMSE", ModType::Nemesis), // no FNIS mod: it is new
            ("D:/mods/C/Nemesis_Engine/mod/tudm", ModType::Nemesis),
        ];
        let new = ids.map(|(id, mod_type)| ModInfo { id: id.into(), mod_type, ..Default::default() });

        let result = inherit_reorder_cast(&old, new.into());

        let result: Vec<_> = result.iter().map(|item| (item.id.as_str(), item.enabled)).collect();
        let expected = [(ids[1].0, true), (ids[0].0, true), (ids[4].0, true), (ids[2].0, false), (ids[3].0, false)];
        assert_eq!(result, expected);
    }

    /// An update of `Zoo` added a chicken, which is found before the bear. `Other` has the namespace too: it is new.
    #[test]
    fn a_fnis_mod_is_the_same_whichever_creature_its_id_is_of() {
        const BEAR: &str = "D:/mods/Zoo/meshes/actors/bear/animations/FNISZoo";
        const CHICKEN: &str = "D:/mods/Zoo/meshes/actors/ambient/chicken/animations/FNISZoo";
        const OTHER: &str = "D:/mods/Other/meshes/actors/bear/animations/FNISZoo";
        let old = ["a", BEAR, "b"].map(|id| {
            let mod_type = if id == BEAR { ModType::Fnis } else { ModType::Nemesis };
            ModItem { id: id.into(), enabled: true, mod_type, ..Default::default() }
        });
        let old: Vec<_> = old.into_iter().enumerate().map(|(priority, item)| ModItem { priority, ..item }).collect();
        let new = [("b", ModType::Nemesis), (OTHER, ModType::Fnis), (CHICKEN, ModType::Fnis), ("a", ModType::Nemesis)];
        let new = new.map(|(id, mod_type)| ModInfo { id: id.into(), mod_type, ..Default::default() });

        let result = inherit_reorder_cast(&old, new.into());

        let result: Vec<_> = result.iter().map(|item| (item.id.as_str(), item.enabled)).collect();
        assert_eq!(result, [("a", true), (CHICKEN, true), ("b", true), (OTHER, false)]);
    }

    #[test]
    fn preserves_relative_order_of_existing_mods() {
        let old = vec![
            ModItem {
                enabled: true,
                id: "low".into(),
                name: "Low".into(),
                site: "x".into(),
                priority: 1,
                ..Default::default()
            },
            ModItem {
                enabled: true,
                id: "high".into(),
                name: "High".into(),
                site: "x".into(),
                priority: 100,
                ..Default::default()
            },
        ];

        let new = vec![
            ModInfo { id: "high".into(), name: "High".into(), site: "x".into(), ..Default::default() },
            ModInfo { id: "low".into(), name: "Low".into(), site: "x".into(), ..Default::default() },
        ];

        let result = inherit_reorder_cast(&old, new);

        let ids: Vec<&str> = result.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, vec!["low", "high"]);
    }
}
