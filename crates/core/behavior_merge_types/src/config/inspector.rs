use crate::{adsf::AdsfPatch, asdsf::AsdsfPatch, patches::HkxPatchMaps};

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
    Adsf {
        /// `meshes/animationdatasinglefile.bin`
        target: &'a str,
        patches: &'a [AdsfPatch<'a>],
    },
    /// Of `animationsetdatasinglefile`.
    Asdsf {
        /// `meshes/animationsetdatasinglefile.bin`
        target: &'a str,
        patches: &'a [AsdsfPatch<'a>],
    },
}
