//! HKX read -> convert -> write pipeline.
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use rayon::{iter::Either, prelude::*};

use crate::{
    Config,
    collect::owned::OwnedFnisInjection,
    config::OutPutTarget,
    errors::Error,
    patch_gen::{
        alternate::group_names::AAGroupName,
        io_jobs::{AnimIoJob, unique::keep_last_writers},
    },
};

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub(crate) struct ConversionJob {
    pub input_path: PathBuf,
    pub output_path: PathBuf,
    pub kind: AnimKind,
}

#[derive(Debug, Clone)]
pub(crate) enum AnimKind {
    /// Standard animation — no FNIS metadata needed.
    Standard,
    /// FNIS alternate animation — carries metadata for `aa_config.json`.
    FnisAA {
        /// e.g. `"xpe"`
        prefix: Arc<str>,
        /// e.g. `_1hmeqp`
        group_name: AAGroupName,
        /// Total slots registered by this mod for this group.
        slot_count: u64,
        /// When true, the source was under a `male/` subdirectory.
        /// The converted bytes are written to both `male/` and `female/`.
        ///
        /// # Why need this?
        /// mt_runforward.hkx did not work in OAR even when placed directly under the “animation” folder.
        ///
        /// male/mt_runforward.hkx
        /// female/mt_runforward.hkx
        ///
        /// I have no choice but to copy them to these respective locations.
        is_male_subdir: bool,
        /// Priority(load order) of the mod. Used to order the mods in `aa_config.json`.
        priority: usize,
    },
}

// ---------------------------------------------------------------------------
// Pipeline entry point
// ---------------------------------------------------------------------------

/// Runs the full HKX read -> convert -> write pipeline in parallel.
///
/// `jobs`: in load order. Of those with the same output, the last one whose input exists is written.
#[must_use]
pub(crate) fn run(jobs: Vec<ConversionJob>, output_target: OutPutTarget) -> Vec<Error> {
    // Stage 1: find the inputs
    let (jobs, mut errors): (Vec<ConversionJob>, Vec<Error>) =
        jobs.into_par_iter().filter_map(find_input).partition_map(|job| match job {
            Ok(job) => Either::Left(job),
            Err(e) => Either::Right(e),
        });

    // NOTE: Only after the missing inputs are gone: a mod may lack a file that an earlier one has.
    let jobs = keep_last_writers(jobs, |job| &job.output_path);

    // Stage 2: read
    let read_results: Vec<Result<ConversionBytes, Error>> =
        jobs.into_par_iter().filter_map(|job| read(job, output_target)).collect();

    // Stage 3: convert (in-memory)
    let (converted, convert_errors): (Vec<ConversionBytes>, Vec<Error>) =
        read_results.into_par_iter().partition_map(|res| match res {
            Ok(mut b) => match convert(&b.input_path, &mut b.bytes, output_target) {
                Ok(()) => Either::Left(b),
                Err(e) => Either::Right(e),
            },
            Err(e) => Either::Right(e),
        });
    errors.extend(convert_errors);

    // Stage 4: write
    errors.par_extend(converted.into_par_iter().filter_map(|b| super::write_file(&b.output_path, &b.bytes).err()));

    errors
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

struct ConversionBytes {
    input_path: PathBuf,
    output_path: PathBuf,
    bytes: Vec<u8>,
}

/// The job with an input that exists. `None`: nothing to do.
///
/// A mod registers more slots of an alternate animation than it has files for, so a missing one is no error.
fn find_input(mut job: ConversionJob) -> Option<Result<ConversionJob, Error>> {
    if job.input_path.exists() {
        return Some(Ok(job));
    }

    if matches!(job.kind, AnimKind::FnisAA { .. }) {
        #[cfg(feature = "tracing")]
        tracing::info!(
            path = %job.input_path.display(),
            "Input file does not exist; skipping (FNIS AltAnim -> OAR)."
        );
        return None;
    }

    if let Some(found) = find_case_insensitive(&job.input_path) {
        job.input_path = found;
        return Some(Ok(job));
    }

    Some(Err(Error::FNISHkxIoError {
        path: job.input_path,
        source: std::io::Error::new(std::io::ErrorKind::NotFound, "File not found"),
    }))
}

/// `None`: the file is in the target format already.
fn read(job: ConversionJob, output_target: OutPutTarget) -> Option<Result<ConversionBytes, Error>> {
    use std::{fs::File, io::Read};

    let ConversionJob { input_path, output_path, kind } = job;

    // --- Step 1: Read only 17 bytes (header) ---
    let mut file = match File::open(&input_path) {
        Ok(f) => f,
        Err(e) => {
            return Some(Err(Error::FNISHkxIoError { path: input_path, source: e }));
        }
    };

    let mut header = [0_u8; 17];
    if let Err(e) = file.read_exact(&mut header) {
        return Some(Err(Error::FNISHkxIoError { path: input_path, source: e }));
    }

    let current_format = match check_header(header, &input_path, output_target) {
        Ok(f) => f,
        Err(e) => return Some(Err(e)),
    };

    if matches!(kind, AnimKind::Standard) && current_format == output_target {
        return None; // If no conversion needed -> skip without full read
    }

    // --- Step 2: Read full file only if needed ---
    let bytes = match std::fs::read(&input_path) {
        Ok(b) => b,
        Err(e) => {
            return Some(Err(Error::FNISHkxIoError { path: input_path, source: e }));
        }
    };

    Some(Ok(ConversionBytes { input_path, output_path, bytes }))
}

fn convert(input_path: &Path, bytes: &mut Vec<u8>, output_target: OutPutTarget) -> Result<(), Error> {
    if bytes.is_empty() {
        return Ok(());
    }
    let format = match output_target {
        OutPutTarget::SkyrimLe => hkx_io::Format::Win32,
        OutPutTarget::SkyrimSe => hkx_io::Format::Amd64,
    };
    *bytes =
        hkx_io::with_document(bytes, input_path, |mut document| hkx_io::to_bytes(&mut document, format, input_path))??;
    Ok(())
}

fn check_header(header: [u8; 17], input_path: &Path, output_format: OutPutTarget) -> Result<OutPutTarget, Error> {
    const TAG_MAGIC: [u8; 8] = [0x1E, 0x0D, 0xB0, 0xCA, 0xCE, 0xFA, 0x11, 0xD0];
    if header[0..8] == TAG_MAGIC {
        #[cfg(feature = "tracing")]
        tracing::info!(path = %input_path.display(), "Tag file detected; Skipped.");
        return Ok(output_format);
    }

    const TAG_XML_START: &[u8; 16] = b"<?xml version=\"1";
    if &header[0..16] == TAG_XML_START {
        #[cfg(feature = "tracing")]
        tracing::info!(path = %input_path.display(), "XML Tag file detected; Skipped.");
        return Ok(output_format);
    }

    const HKX_MAGIC: [u8; 8] = [0x57, 0xE0, 0xE0, 0x57, 0x10, 0xC0, 0xC0, 0x10];
    if header[0..8] != HKX_MAGIC {
        #[cfg(feature = "tracing")]
        {
            let err = Error::FNISHkxInvalidMagic {
                input_path: input_path.to_path_buf(),
                target: output_format,
                magic_bytes: header,
            };
            tracing::warn!(path = %input_path.display(), "Skipped.: {err}");
        }
        return Ok(output_format);
    }

    match header[16] {
        4 => Ok(OutPutTarget::SkyrimLe),
        8 => Ok(OutPutTarget::SkyrimSe),
        n => {
            Err(Error::FNISHkxInvalidHeader { input_path: input_path.to_path_buf(), target: output_format, actual: n })
        }
    }
}

/// Case-insensitive file lookup for Unix systems.
fn find_case_insensitive(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    let file_name = path.file_name()?;
    std::fs::read_dir(parent).ok()?.find_map(|e| {
        let e = e.ok()?;
        e.file_name().eq_ignore_ascii_case(file_name).then(|| e.path())
    })
}

////////////////////////////////////////////////////////////////////////////////////////////////////////////////////////

/// Prepare a list of conversion jobs from animation filenames and `OwnedFnisInjection` metadata.
///
/// This stage **performs no IO** and only calculates paths. The final job list can be
/// safely passed to `run_conversion_jobs`.
///
/// The output has the path of the input inside its mod, so that it replaces the input when the output
/// directory is loaded as a mod after it (e.g. in MO2):
/// ```txt
/// mods/FNIS Zoo/meshes/actors/cow/animations/FNISZoo/a.hkx -> <output_dir>/meshes/actors/cow/animations/FNISZoo/a.hkx
/// ```
#[must_use]
pub(crate) fn prepare_conversion_jobs(
    animations: &[&str],
    owned_data: &OwnedFnisInjection,
    config: &Config,
) -> Vec<AnimIoJob> {
    let base_dir = &owned_data.behavior_entry.base_dir;
    let namespace = &owned_data.namespace;
    let output_dir = &config.output_dir;

    animations
        .par_iter()
        .map(|anim| {
            let anim_file = anim.replace("\\", "/"); // normalize path separators
            let input_path = owned_data.animations_mod_dir.join(&anim_file);
            let mut output_path = output_dir.join("meshes");
            output_path.push(base_dir);
            output_path.push("animations");
            output_path.push(namespace);
            output_path.push(&anim_file);

            AnimIoJob::Hkx(ConversionJob { input_path, output_path, kind: AnimKind::Standard })
        })
        .collect()
}

/// Prepare a single conversion job for the behavior file itself.
#[must_use]
pub(crate) fn prepare_behavior_conversion_job(owned_data: &OwnedFnisInjection, config: &Config) -> Option<AnimIoJob> {
    match owned_data.to_behavior_path() {
        Ok((input_path, output_inner)) => {
            let output_path = config.output_dir.join(output_inner);
            Some(AnimIoJob::Hkx(ConversionJob { input_path, output_path, kind: AnimKind::Standard }))
        }
        Err(_err) => {
            #[cfg(feature = "tracing")]
            tracing::error!(
                "Failed to prepare behavior file conversion job(Since it should be checked at the collect::owned stage, it should not normally result in an error.): {_err}"
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch_gen::generated_behaviors::HUMANOID;

    #[test]
    fn a_converted_animation_replaces_the_one_of_the_mod() {
        let inner = Path::new("meshes/actors/character/animations/FNISFlyer");
        let owned_data = OwnedFnisInjection::new(
            Path::new("mods/FNIS Flyer").join(inner),
            HUMANOID.get("character").unwrap(),
            "FNISFlyer".to_string(),
            0,
            String::new(),
            String::new(),
        );
        let config = Config { output_dir: PathBuf::from("out"), ..Default::default() };

        let jobs = prepare_conversion_jobs(&["sub\\fly.hkx"], &owned_data, &config);

        let [AnimIoJob::Hkx(job)] = jobs.as_slice() else { panic!("one hkx job: {jobs:?}") };
        assert_eq!(job.input_path, Path::new("mods/FNIS Flyer").join(inner).join("sub/fly.hkx"));
        assert_eq!(job.output_path, Path::new("out").join(inner).join("sub/fly.hkx"));
    }
}
