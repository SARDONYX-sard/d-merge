//! Applies the patches of all mods to one template.
use std::path::Path;

use array_patch::Ranked;
use behavior_merge_types::patches::PatchJson;
use hkx_patch::{Edit, Patcher};

use crate::{
    Config,
    behaviors::tasks::{patches::types::HkxPatchMaps, templates::key::TemplateKey},
    errors::{Error, Result},
};

/// Applies the patches of all mods to one template.
///
/// Returns what could not be applied. The other patches are applied.
pub(crate) fn apply_patches<'a>(
    template: &mut Patcher<'a>,
    key: &TemplateKey<'_>,
    patches: HkxPatchMaps<'a>,
    config: &Config,
) -> Vec<Error> {
    if config.debug.output_patch_json
        && let Err(_error) = write_debug_json_patch(&config.output_dir, key, &patches)
    {
        #[cfg(feature = "tracing")]
        tracing::error!("{_error}");
    }

    let HkxPatchMaps { one: one_patch_map, seq: seq_patch_map } = patches;
    let failed = |source| Error::PatchError { template_name: key.to_string(), source };
    let mut errors = Vec::new();

    // NOTE: Why not use par_iter here?
    // - Since the template change targets overlap, locking with Arc<Mutex<T>> will likely slow things down.
    // - Parallelizing per class(`#xxxx`) was also tried, but it had no effect.
    //   (This whole step takes only ~30ms, and the nested rayon tasks only add stealing overhead.)
    //
    // NOTE: Why apply one field patches first?
    // One field patches never remove array elements, so they never shift any index.
    // Destructive changes to arrays(add/remove that shift indexes) are applied later as seq patches,
    // so the paths of one field patches are always valid when they are applied.
    //
    // The order is by the depth of the paths: a new object comes before the patches of its fields, and an array
    // in an element comes before a patch that moves the element. (And it does not depend on the hash map.)
    let mut one_patches: Vec<_> = one_patch_map.into_winners().collect();
    one_patches.sort_unstable_by(|(a, _), (b, _)| a.depth().cmp(&b.depth()).then_with(|| a.cmp(b)));
    for (place, Ranked { value, .. }) in one_patches {
        match value {
            Edit::Object(object) => template.set_object(place.into_object_name(), object),
            Edit::Value(value) => errors.extend(template.set(&place, value).map_err(failed).err()),
            Edit::Array(_) => {} // Never here: see `HkxPatchMaps::one`
        }
    }

    let mut seq_patches: Vec<_> = seq_patch_map.into_groups().collect();
    seq_patches.sort_unstable_by(|(a, _), (b, _)| b.depth().cmp(&a.depth()).then_with(|| a.cmp(b)));
    for (place, edits) in seq_patches {
        // Edits that do not fit are left out: the others are applied.
        errors.extend(template.edit_array(&place, edits).into_iter().map(failed));
    }

    errors
}

/////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

/// Writes a [`PatchJson`](behavior_merge_types::patches::PatchJson), for a person to look at.
fn write_debug_json_patch(output_dir: &Path, key: &TemplateKey, patches: &HkxPatchMaps) -> Result<(), Error> {
    use snafu::ResultExt as _;

    use crate::errors::FailedIoSnafu;

    let mut output_path = stdx::path::joined(output_dir, &[".d_merge", ".debug", "patches"]);
    output_path.push(key.as_meshes_inner_path());
    output_path.set_extension("patch.json");

    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent).context(FailedIoSnafu { path: parent })?;
    }

    let json = sonic_rs::to_string_pretty(&PatchJson::new(patches))
        .with_context(|_| crate::errors::JsonSnafu { path: output_path.clone() })?;
    std::fs::write(&output_path, &json).context(FailedIoSnafu { path: output_path })?;

    Ok(())
}
