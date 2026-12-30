use std::path::Path;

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
        /// e.g. `meshes/actors/character/behaviors/0_master.hkx`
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

/// Is shown what a merge wrote. See [`crate::Config::output_inspector`].
///
/// Called from several threads at a time.
pub type OutputInspectorFn = Option<Box<dyn Fn(Output<'_>) + Send + Sync>>;

/// One file that a merge wrote to the output directory.
#[derive(Debug, Clone, Copy)]
pub enum Output<'a> {
    /// A behavior or a character with the patches of all mods.
    Hkx {
        /// The path of its template. e.g. `meshes/actors/character/behaviors/0_master.hkx`
        path: &'a Path,
        document: &'a hkx::Document<'a>,
    },
    /// An alternate animation of FNIS, converted for Open Animation Replacer.
    OarAnimation {
        /// e.g. `meshes/actors/character/animations/OpenAnimationReplacer/XPMSE/xpe_1hmeqp_1/1hm_equip.hkx`
        path: &'a Path,
    },
}
