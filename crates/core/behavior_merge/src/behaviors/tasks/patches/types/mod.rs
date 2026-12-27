//! Patch maps of this crate + the ones shared with `fnis_patch_gen`.

use std::path::PathBuf;

pub(crate) use behavior_merge_types::patches::*;
use indexmap::IndexMap;

use crate::behaviors::tasks::anim::OwnedAnimPatch;

#[derive(Debug, Default)]
pub(crate) struct OwnedPatches {
    /// Name of the template that needs to be read.
    ///
    /// - format: template_name, is_1st_person
    /// - e.g. (`0_master`, false)
    pub owned_patches: OwnedPatchMap,

    /// Of `animationdatasinglefile.txt`.
    pub anim_data_patches: Vec<OwnedAnimPatch>,
    /// Of `animationsetdatasinglefile.txt`.
    pub anim_set_patches: Vec<OwnedAnimPatch>,
    pub errors: Vec<crate::errors::Error>,
}

impl OwnedPatches {
    /// Merges `other` into `self`. (For rayon `reduce`)
    pub(crate) fn merge(mut self, other: Self) -> Self {
        self.owned_patches.extend(other.owned_patches);
        self.anim_data_patches.extend(other.anim_data_patches);
        self.anim_set_patches.extend(other.anim_set_patches);
        self.errors.extend(other.errors);
        self
    }
}

/// - key: full path
/// - value: nemesis xml
pub(crate) type OwnedPatchMap = IndexMap<PathBuf, (String, usize), fast_hash::RandomState>;
