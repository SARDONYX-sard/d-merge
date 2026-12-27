//! From the lists of all mods to patches: each list for itself, in parallel, then what is made once.
use fnis_list::parse_fnis_list;
use rayon::{iter::Either, prelude::*};
use snafu::ResultExt;
use winnow_ext::ReadableError;

use crate::{
    aggregate::{LocalAgg, add_one_list},
    alternate::aa_config::{BaseMap, build_aa_config_from_jobs},
    anim_data::AnimDataPatch,
    anim_set::AnimSetPatch,
    collect::owned::OwnedFnisInjection,
    config::{Config, ReportType, StatusReportCounter},
    errors::{Error, FailedParseFnisModListSnafu},
    global::{add_global_patches, master::alternate::new_push_alt_anim_values_seq_patch, skeleton_arm_fix, way_back},
    list::generate_patch,
    output::{AnimIoJob, FNISIoJobRunner, dummy_esp},
    patches::{BehaviorPatchesMap, PatchCollection},
    template_key::THREAD_PERSON_0_MASTER_KEY,
};

/// Collect borrowed patches from multiple FNIS One Mods.
///
/// # Note
/// Since this function uses I/O internally for operations like hkx conversion,
/// do not call this function itself within `rayon::par_iter`.
/// This is because semaphore locks in MO2 may potentially deadlock.
pub fn collect_borrowed_patches<'a>(
    mods_patches: &'a [OwnedFnisInjection],
    config: &'a Config,
) -> (PatchCollection<'a>, Vec<AnimDataPatch<'a>>, Vec<AnimSetPatch<'a>>, FNISIoJobRunner, Vec<Error>) {
    let reporter =
        StatusReportCounter::new(&config.status_report, ReportType::GeneratingFnisPatches, mods_patches.len());

    // Only the lists are done in parallel. What one list has is too little: `par_iter` in there took longer
    // than `iter` (151 lists, 12 threads: 15 ms instead of 11 ms).
    let (patches, mut errors): (Vec<_>, Vec<_>) = mods_patches.par_iter().partition_map(|owned_data| {
        match parse_fnis_list(&owned_data.list_content)
            .map_err(|error| ReadableError::from_display(&error, &owned_data.list_content, error.position()))
            .with_context(|_| FailedParseFnisModListSnafu { path: owned_data.to_list_path() })
            .and_then(|list| {
                #[cfg(feature = "tracing")]
                tracing::debug!("{}: \n{list:#?}", owned_data.to_list_path().display());

                generate_patch(owned_data, list, config).map_err(|e| Error::FnisPatchGenerationError { source: e })
            }) {
            Ok(patches) => Either::Left((owned_data, patches)),
            Err(err) => {
                reporter.increment();
                Either::Right(err)
            }
        }
    });
    let LocalAgg {
        mut borrowed_patches,
        behavior_index_map,
        anim_data_patches,
        anim_set_patches,
        furniture_groups,
        conversion_jobs,
    } = patches
        .into_par_iter()
        .fold(LocalAgg::new, |mut acc, (owned_data, patches)| {
            add_one_list(&mut acc, owned_data, patches, config);
            reporter.increment();
            acc
        })
        .reduce(LocalAgg::new, |a, b| a.merge(b));

    add_global_patches(&mut borrowed_patches, furniture_groups);
    way_back::add_ways_back(&mut borrowed_patches);

    let aa_base_map = apply_alternate_animations(&mut borrowed_patches, &conversion_jobs, config, &mut errors);
    #[cfg(feature = "tracing")]
    tracing::debug!("aa_base_map = {aa_base_map:#?}");

    if config.skeleton_arm_fix
        && let Err(e) = skeleton_arm_fix::apply(config, &mut borrowed_patches)
    {
        errors.push(Error::Custom { msg: e.to_string() });
    }

    if config.generate_fnis_esp
        && config.patch_inspector.is_none()
        && let Err(e) = dummy_esp::save_dummy_esp(&config.output_dir, config.output_target)
    {
        errors.push(Error::FNISGenerateEspError { source: e });
    };

    (
        PatchCollection { borrowed_patches, behavior_index_map },
        anim_data_patches,
        anim_set_patches,
        FNISIoJobRunner::new(conversion_jobs, config.output_target, aa_base_map),
        errors,
    )
}

/// If a mod has alternate animations: writes `fnis_aa/config.json` (not in a conflict check), and adds what `0_master` needs for
/// them. Returns the base of each group, for writing the configs of the slots later.
fn apply_alternate_animations(
    patches: &mut BehaviorPatchesMap<'_>,
    conversion_jobs: &[AnimIoJob],
    config: &Config,
    errors: &mut Vec<Error>,
) -> Option<BaseMap> {
    if !conversion_jobs.iter().any(|job| matches!(job, AnimIoJob::FnisAANamespaceConfig(_))) {
        return None;
    }
    // A conflict check must leave the output as it is.
    let output_dir = config.patch_inspector.is_none().then_some(config.output_dir.as_path());
    match build_aa_config_from_jobs(conversion_jobs, output_dir) {
        Ok(aa_base_map) => {
            patches.0.entry(THREAD_PERSON_0_MASTER_KEY).or_default().extend(new_push_alt_anim_values_seq_patch(0));
            Some(aa_base_map)
        }
        Err(e) => {
            errors.push(e);
            None
        }
    }
}
