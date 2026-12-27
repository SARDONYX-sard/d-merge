use crate::{anim_data::AnimDataPatch, anim_set::AnimSetPatch, patches::HkxPatchMaps};

/// Is shown every patch instead of them being merged. See [`crate::Config::patch_inspector`].
///
/// Called from several threads at a time.
pub type PatchInspectorFn = Option<Box<dyn Fn(CollectedPatches<'_>) + Send + Sync>>;

/// What every mod changes in one target, as the merge would apply it.
#[derive(Debug, Clone, Copy)]
pub enum CollectedPatches<'a> {
    /// The patches of one behavior, what lost to a higher priority among them.
    Behavior {
        /// e.g. `meshes/actors/character/behaviors/0_master.bin`
        target: &'a str,
        patches: &'a HkxPatchMaps<'a>,
    },
    /// Of `animationdatasinglefile`.
    AnimData {
        /// `meshes/animationdatasinglefile.bin`
        target: &'a str,
        patches: &'a [AnimDataPatch<'a>],
    },
    /// Of `animationsetdatasinglefile`.
    AnimSet {
        /// `meshes/animationsetdatasinglefile.bin`
        target: &'a str,
        patches: &'a [AnimSetPatch<'a>],
    },
}
