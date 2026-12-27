//! Dispatches animation I/O jobs across three parallel branches:
//! HKX conversion, static config writes, and FNIS AA deferred config writes.
pub(super) mod config;
pub(crate) mod dummy_esp;
pub(super) mod fnis_aa;
pub(super) mod hkx;
mod unique;

use std::{path::Path, sync::Arc};

use rayon::prelude::*;

pub(super) use crate::output::hkx::{AnimKind, ConversionJob};
use crate::{
    alternate::{FnisAANamespaceConfigJob, FnisAASlotConfigJob},
    config::OutPutTarget,
    errors::Error,
    output::unique::keep_last_writers,
};

#[derive(Debug)]
pub(crate) enum AnimIoJob {
    Hkx(ConversionJob),
    /// Static namespace-level OAR config (no base dependency).
    FnisAANamespaceConfig(FnisAANamespaceConfigJob),
    /// Per-slot OAR config whose `Value B` depends on the computed base.
    FnisAASlotConfig(FnisAASlotConfigJob),
}

/// Runner for animation I/O jobs, including HKX conversions and FNIS AA config writes.
#[derive(Debug)]
pub struct FNISIoJobRunner {
    jobs: Vec<AnimIoJob>,
    output_target: OutPutTarget,
    aa_base_map: Option<super::alternate::aa_config::BaseMap>,
}

impl FNISIoJobRunner {
    pub(crate) const fn new(
        jobs: Vec<AnimIoJob>,
        output_target: OutPutTarget,
        aa_base_map: Option<super::alternate::aa_config::BaseMap>,
    ) -> Self {
        Self { jobs, output_target, aa_base_map }
    }

    /// The alternate animations that [`Self::convert`] writes for Open Animation Replacer.
    ///
    /// NOTE: Not those without an input: a mod registers more slots than it has files for.
    #[inline]
    pub fn oar_animations(&self) -> impl Iterator<Item = &Path> {
        self.jobs.iter().filter_map(|job| match job {
            AnimIoJob::Hkx(ConversionJob { input_path, output_path, kind: AnimKind::FnisAA { .. } })
                if input_path.exists() =>
            {
                Some(output_path.as_path())
            }
            _ => None,
        })
    }

    /// Run the HKX conversion jobs in parallel.
    ///
    /// Checks each file header first; skips files already matching the target format.
    /// Returns all errors encountered during conversion.
    ///
    /// # Note
    /// AAConfig is pre-built by the caller; None when no FnisAA jobs exist.
    ///
    /// # Returns Errors
    /// Returns a collection of errors if any file:
    /// - Cannot be read (I/O errors),
    /// - Has invalid HKX magic numbers,
    /// - Has a pointer size that cannot be determined.
    #[must_use]
    #[inline]
    pub fn convert(self) -> Vec<Error> {
        run_conversion_jobs(self.jobs, self.output_target, self.aa_base_map.as_ref())
    }
}

#[must_use]
fn run_conversion_jobs(
    jobs: Vec<AnimIoJob>,
    output_target: OutPutTarget,
    aa_base_map: Option<&super::alternate::aa_config::BaseMap>,
) -> Vec<Error> {
    #[cfg(feature = "tracing")]
    tracing::debug!("jobs to run: {:#?}", jobs);

    let (hkx_jobs, namespace_config_jobs, slot_config_jobs) = partition_jobs(jobs);
    let namespace_config_jobs = keep_last_writers(namespace_config_jobs, |job| &job.output_path);
    let slot_config_jobs = keep_last_writers(slot_config_jobs, |job| &job.output_path);

    let mut hkx_errors = vec![];
    let mut namespace_config_errors = vec![];
    let mut slot_config_errors = vec![];

    rayon::scope(|s| {
        s.spawn(|_| {
            hkx_errors = hkx::run(hkx_jobs, output_target);
        });
        s.spawn(|_| {
            namespace_config_errors = config::run(namespace_config_jobs);
        });
        s.spawn(|_| {
            slot_config_errors = fnis_aa::run(slot_config_jobs, aa_base_map);
        });
    });

    let mut errors = hkx_errors;
    errors.extend(namespace_config_errors);
    errors.extend(slot_config_errors);
    errors
}

/// Partitions jobs into three buckets in a single parallel pass. The order in each bucket stays.
fn partition_jobs(
    jobs: Vec<AnimIoJob>,
) -> (Vec<ConversionJob>, Vec<FnisAANamespaceConfigJob>, Vec<FnisAASlotConfigJob>) {
    jobs.into_par_iter()
        .fold(
            || (Vec::new(), Vec::new(), Vec::new()),
            |mut acc, job| {
                match job {
                    AnimIoJob::Hkx(j) => {
                        // Mirror to female/ before moving j into acc
                        if let Some(female_job) = mirror_male_to_female(&j) {
                            acc.0.push(female_job);
                        }

                        acc.0.push(j);
                    }
                    AnimIoJob::FnisAANamespaceConfig(j) => acc.1.push(j),
                    AnimIoJob::FnisAASlotConfig(j) => acc.2.push(j),
                }
                acc
            },
        )
        .reduce(
            || (Vec::new(), Vec::new(), Vec::new()),
            |mut a, b| {
                a.0.extend(b.0);
                a.1.extend(b.1);
                a.2.extend(b.2);
                a
            },
        )
}

pub(super) fn write_file(output_path: &std::path::Path, bytes: &[u8]) -> Result<(), Error> {
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| Error::FNISHkxIoError { path: parent.to_path_buf(), source: e })?;
    }
    std::fs::write(output_path, bytes).map_err(|e| Error::FNISHkxIoError { path: output_path.into(), source: e })
}

/// Creates a mirrored `female/` copy of a `male/` HKX job.
///
/// Returns `None` when `job.kind` is not `FnisAA { is_male_subdir: true, .. }`.
fn mirror_male_to_female(job: &ConversionJob) -> Option<ConversionJob> {
    let AnimKind::FnisAA { is_male_subdir: true, prefix, group_name, slot_count, priority } = &job.kind else {
        return None;
    };

    let Some(grandparent) = job.output_path.parent().and_then(|p| p.parent()) else {
        #[cfg(feature = "tracing")]
        tracing::error!(
            path = %job.output_path.display(),
            "Failed to get grandparent of male animation path; Skip to avoid panic."
        );
        return None;
    };

    let Some(file_name) = job.output_path.file_name() else {
        #[cfg(feature = "tracing")]
        tracing::error!(
            path = %job.output_path.display(),
            "Failed to get file name of male animation path; Skip to avoid panic."
        );
        return None;
    };

    let female_output = grandparent.join("female").join(file_name);

    Some(ConversionJob {
        input_path: job.input_path.clone(),
        output_path: female_output,
        kind: AnimKind::FnisAA {
            prefix: Arc::clone(prefix),
            group_name: *group_name,
            slot_count: *slot_count,
            is_male_subdir: false, // prevent infinite mirroring
            priority: *priority,
        },
    })
}
