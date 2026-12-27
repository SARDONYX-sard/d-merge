//! Processes a list of Nemesis XML paths and generates JSON output in the specified directory.
mod priority_ids;
pub(crate) mod tasks;

use rayon::prelude::*;
pub(crate) use tasks::{
    anim_data::path_parser::ParseError as AnimDataPathParseError,
    anim_set::path_parser::ParseError as AnimSetPathParseError,
};

use crate::{
    PatchMaps,
    behaviors::tasks::{
        anim_data::apply_anim_data_patches,
        anim_set::apply_anim_set_patches,
        behavior::{BehaviorErrors, make_behaviors},
        patches::{
            collect::{collect_borrowed_patches, collect_owned_patches},
            types::{OwnedPatchMap, OwnedPatches, PatchCollection},
        },
    },
    config::{CollectedPatches, Config, Output, Status},
    errors::{BehaviorGenerationError, Error, Result, writer::write_errors},
};

/// - `resource_dir`: Path of the template from which the patch was applied.(e.g. `../templates/` => `../templates/meshes`)
///
/// # Errors
/// Returns an error if file parsing, I/O operations, or JSON serialization fails.
pub async fn behavior_gen(patches: PatchMaps, config: Config) -> Result<()> {
    #[cfg(feature = "tracing")]
    let start = std::time::Instant::now();

    let PatchMaps { nemesis_entries, fnis_entries } = &patches;

    #[cfg(feature = "tracing")]
    {
        tracing::debug!("nemesis_entries = {:#?}", {
            let mut sorted: Vec<_> = nemesis_entries.par_iter().collect();
            sorted.par_sort_by_key(|&(_, v)| *v);
            sorted
        });
        tracing::debug!("fnis_entries = {:#?}", {
            let mut sorted: Vec<_> = fnis_entries.par_iter().collect();
            sorted.par_sort_by_key(|&(_, v)| *v);
            sorted
        });
    }

    let (owned_fnis_patches, mut fnis_errors) = if fnis_entries.is_empty() {
        (vec![], vec![])
    } else {
        let skyrim_data_dir_glob = config.skyrim_data_dir_glob.as_ref().ok_or(Error::MissingSkyrimDataDirGlob)?;
        fnis_patch_gen::collect::collect_all_fnis_injections(skyrim_data_dir_glob, fnis_entries).await
    };

    let (fnis_hkx_patches, fnis_anim_data_patches, fnis_anim_set_patches, io_job_runner) = {
        let (fnis_hkx_patches, fnis_anim_data_patches, fnis_anim_set_patches, io_job_runner, errors) =
            fnis_patch_gen::collect_borrowed_patches(&owned_fnis_patches, &config);
        fnis_errors.par_extend(errors);

        (fnis_hkx_patches, fnis_anim_data_patches, fnis_anim_set_patches, io_job_runner)
    };

    // Collect all patches file.
    let OwnedPatches {
        owned_patches,
        anim_data_patches: owned_anim_data_patches,
        anim_set_patches: owned_anim_set_patches,
        errors: owned_file_errors,
    } = collect_owned_patches(nemesis_entries, &config);

    // Counted here, because the patches are moved into the tasks below.
    #[cfg(feature = "tracing")]
    let nemesis_files = [owned_patches.len(), owned_anim_data_patches.len(), owned_anim_set_patches.len()]
        .into_iter()
        .fold(0, usize::saturating_add);

    let mut anim_data_errors = vec![];
    let mut anim_set_errors = vec![];
    let mut patched_hkx_errors = None;
    let mut fnis_convert_errors = vec![];

    rayon::scope(|s| {
        // What FNIS converts is for the game: not needed if nothing is generated.
        if config.patch_inspector.is_none() {
            s.spawn(|_| {
                if let Some(inspect) = &config.output_inspector {
                    for path in io_job_runner.oar_animations() {
                        inspect(Output::OarAnimation { path: path.strip_prefix(&config.output_dir).unwrap_or(path) });
                    }
                }
                fnis_convert_errors = io_job_runner.convert();
            });
        }
        s.spawn(|_| {
            anim_data_errors = apply_anim_data_patches(owned_anim_data_patches, &config, fnis_anim_data_patches);
        });
        s.spawn(|_| {
            anim_set_errors = apply_anim_set_patches(owned_anim_set_patches, &config, fnis_anim_set_patches);
        });
        s.spawn(|_| {
            patched_hkx_errors = Some(apply_and_gen_patched_hkx(&owned_patches, &config, fnis_hkx_patches));
        });
    });

    // Error process
    {
        let Errors { patch_errors_len, apply_errors_len, hkx_errors_len, hkx_errors } =
            patched_hkx_errors.unwrap_or_default();
        let fnis_errors_errors_len = fnis_errors.len().saturating_add(fnis_convert_errors.len());

        let owned_file_errors_len = owned_file_errors.len();
        let anim_data_errors_len = anim_data_errors.len();
        let anim_set_errors_len = anim_set_errors.len();

        let all_errors = {
            let mut all_errors: Vec<Error> = vec![];

            all_errors.par_extend(fnis_errors.into_par_iter().map(Error::from));
            all_errors.par_extend(fnis_convert_errors.into_par_iter().map(Error::from));

            all_errors.par_extend(owned_file_errors);
            all_errors.par_extend(anim_data_errors);
            all_errors.par_extend(anim_set_errors);
            all_errors.par_extend(hkx_errors);
            all_errors
        };

        // Also with errors: what fits is generated then too. An inspector only reads the patches (e.g. to find conflicts).
        #[cfg(feature = "tracing")]
        if config.patch_inspector.is_none() {
            tracing::info!(
                elapsed = ?start.elapsed(),
                nemesis_files,
                fnis_lists = owned_fnis_patches.len(),
                errors = all_errors.len(),
                "Behavior generation finished"
            );
        }

        if !all_errors.is_empty() {
            let err = BehaviorGenerationError {
                fnis_errors_errors_len,
                owned_file_errors_len,
                anim_data_errors_len,
                anim_set_errors_len,
                patch_errors_len,
                apply_errors_len,
                hkx_errors_len,
            };
            config.on_report_status(Status::Error(err.to_string()));

            write_errors(&config, &all_errors).await?;
            return Err(Error::FailedToGenerateBehaviors { source: err });
        };
    }

    config.on_report_status(Status::Done);
    Ok(())
}

#[derive(Default)]
struct Errors {
    patch_errors_len: usize,
    apply_errors_len: usize,
    hkx_errors_len: usize,
    hkx_errors: Vec<Error>,
}

fn apply_and_gen_patched_hkx<'a>(
    owned_patches: &'a OwnedPatchMap,
    config: &Config,
    fnis_patches: PatchCollection<'a>,
) -> Errors {
    let mut all_errors = vec![];

    // 1/2: Parse nemesis patches
    let (PatchCollection { borrowed_patches, behavior_index_map }, patch_errors_len) = {
        let (borrowed_patches, errors) = collect_borrowed_patches(owned_patches, config, fnis_patches);

        let patch_errors_len = errors.len();
        all_errors.par_extend(errors);

        (borrowed_patches, patch_errors_len)
    };

    if let Some(inspect) = &config.patch_inspector {
        borrowed_patches
            .0
            .par_iter()
            .for_each(|(key, patches)| inspect(CollectedPatches::Behavior { target: key.as_str(), patches }));
        return Errors { patch_errors_len, hkx_errors: all_errors, ..Errors::default() };
    }

    // 2/2: Make the hkx files.
    let BehaviorErrors { apply, write } = make_behaviors(borrowed_patches, &behavior_index_map, config);
    let (apply_errors_len, hkx_errors_len) = (apply.len(), write.len());
    all_errors.extend(apply);
    all_errors.extend(write);

    Errors { patch_errors_len, apply_errors_len, hkx_errors_len, hkx_errors: all_errors }
}
