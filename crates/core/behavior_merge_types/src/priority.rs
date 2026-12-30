use fast_hash::HashMap;

/// Path & Priority map
///
/// - key:
///   - Nemesis => path until mod_code(e.g. `<skyrim data dir>/meshes/Nemesis_Engine/mod/slide`)
///   - FNIS => path until namespace(e.g. `<skyrim_data_dir>/meshes/actors/character/animations/FNISMod`)
/// - value: priority
pub type PriorityMap = HashMap<String, usize>;

/// Nemesis & FNIS patch path
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct PatchMaps {
    /// Nemesis patch path
    /// - key: path until mod_code(e.g. `<skyrim_data_dir>/meshes/Nemesis_Engine/mod/slide`)
    /// - value: priority
    pub nemesis_entries: PriorityMap,
    /// FNIS patch path
    /// - key: path of the directory of a mod in `animations`, of any of its creatures: all the lists that the mod has in
    ///   the same data directory are read. The last directory is the namespace.
    ///   (e.g. `D:/MO2/mods/A/meshes/actors/bear/animations/FNISZoo`)
    /// - value: priority
    ///
    /// In manual mode (outside of VFS) more than one mod can have the same namespace, e.g. two versions of a mod. Only the
    /// list with the highest priority is read then.
    pub fnis_entries: PriorityMap,
}
