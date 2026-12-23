//! Processes a list of Nemesis XML paths and generates JSON output in the specified directory.
use std::path::Path;

use array_patch::Ranked;
use behavior_merge_types::patches::PatchJson;
use hkx_patch::{Edit, Patcher};
use rayon::prelude::*;

use crate::{
    Config,
    behaviors::tasks::{
        patches::types::{BehaviorPatchesMap, HkxPatchMaps},
        templates::{key::TemplateKey, types::TemplateMap},
    },
    config::{ReportType, StatusReportCounter},
    errors::{Error, Result},
    results::filter_results,
};

/// Applies the patches of all mods to the templates.
///
/// # Lifetime
/// In terms of code flow, the `patch` is longer lived than the `template`, but this inversion is achieved by
/// shrinking the lifetime of the patch by the higher-level function.
///
/// Therefore, this seemingly strange lifetime annotation is intentional.
pub(crate) fn apply_patches<'t, 'p: 't>(
    templates: &mut TemplateMap<'t>,
    borrowed_patches: BehaviorPatchesMap<'p>,
    config: &Config,
) -> Result<(), Vec<Error>> {
    let status_report = &config.status_report;
    // Optimization: If we don't use the progress bar, there is no need to calculate.
    let total = match status_report {
        Some(_) => borrowed_patches.len(),
        None => 0,
    };

    let status_reporter = StatusReportCounter::new(status_report, ReportType::ApplyingPatches, total);

    // Step 1: Remove templates and build working set
    let working_set: Vec<_> = borrowed_patches
        .0
        .into_iter()
        .filter_map(|(key, patches)| templates.remove(&key).map(|(_, template)| (key, patches, template)))
        .collect();

    // Step 2: Apply patches in parallel
    let (results, updated_templates): (Vec<_>, Vec<_>) = working_set
        .into_par_iter()
        .map(|(key, patches, mut template)| {
            let patch_results = apply_to_one_template(config, &key, &mut template, patches, &status_reporter);
            (patch_results, (key, template))
        })
        .unzip();

    // Step 3: Put patched templates back
    templates.par_extend(updated_templates);

    // Step 4: Return aggregated results
    let flat: Vec<_> = results.into_par_iter().flatten().collect();
    filter_results(flat)
}

/// Applies one-field and sequence patches to a single template.
///
/// # Returns
/// Parallel iterator of patch results (success or error).
fn apply_to_one_template<'a, 'b: 'a>(
    config: &Config,
    key: &TemplateKey<'a>,
    template: &mut Patcher<'a>,
    patches: HkxPatchMaps<'b>,
    status_reporter: &StatusReportCounter,
) -> Vec<Result<(), Error>> {
    if config.debug.output_patch_json
        && let Err(err) = write_debug_json_patch(&config.output_dir, key, &patches)
    {
        #[cfg(feature = "tracing")]
        tracing::error!("{err}");
    }

    let patches_len = patches.len();
    let HkxPatchMaps { one: one_patch_map, seq: seq_patch_map } = patches;

    let mut results = Vec::with_capacity(patches_len);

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
    let failed = |source| Error::PatchError { template_name: key.to_string(), source };
    let mut one_patches: Vec<_> = one_patch_map.into_winners().collect();
    one_patches.sort_unstable_by(|(a, _), (b, _)| a.depth().cmp(&b.depth()).then_with(|| a.cmp(b)));
    for (place, Ranked { value, .. }) in one_patches {
        let result = match value {
            Edit::Object(object) => {
                template.set_object(place.into_object_name(), object);
                Ok(())
            }
            Edit::Value(value) => template.set(&place, value).map_err(failed),
            Edit::Array(_) => Ok(()), // Never here: see `HkxPatchMaps::one`
        };
        status_reporter.increment();
        results.push(result);
    }

    let mut seq_patches: Vec<_> = seq_patch_map.into_groups().collect();
    seq_patches.sort_unstable_by(|(a, _), (b, _)| b.depth().cmp(&a.depth()).then_with(|| a.cmp(b)));
    for (place, edits) in seq_patches {
        // Edits that do not fit are left out: the others are applied.
        results.extend(template.edit_array(&place, edits).into_iter().map(|source| Err(failed(source))));
        status_reporter.increment();
    }

    results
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
