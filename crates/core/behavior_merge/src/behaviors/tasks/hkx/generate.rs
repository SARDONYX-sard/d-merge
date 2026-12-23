//! Patched templates -> hkx files
use std::{
    fs,
    path::{Path, PathBuf},
};

use hkx::{Document, Header, IdMaps, write_bytes, write_xml};
use rayon::prelude::*;
use snafu::ResultExt;

use super::names::{check_lengths, id_maps};
use crate::{
    Config, OutPutTarget,
    behaviors::tasks::{patches::types::BehaviorIndexMap, templates::types::TemplateMap},
    config::{ReportType, StatusReportCounter},
    errors::{Error, FailedIoSnafu, HkxWriteSnafu, NamesSnafu, Result},
    results::filter_results,
};

pub(crate) fn generate_hkx_files(
    config: &Config,
    templates: TemplateMap<'_>,
    behavior_index_map: BehaviorIndexMap<'_>,
) -> Result<(), Vec<Error>> {
    let reporter = StatusReportCounter::new(&config.status_report, ReportType::GeneratingHkxFiles, templates.len());

    let results = templates
        .into_par_iter()
        .map(|(key, template)| {
            reporter.increment();
            let inner_path = key.as_meshes_inner_path();
            let mut output_path = config.output_dir.join(inner_path);

            if let Some(output_dir_all) = output_path.parent() {
                fs::create_dir_all(output_dir_all).context(FailedIoSnafu { path: output_dir_all })?;
            }

            // Before the checks: this file shows what the patches made of the template when a check fails.
            if config.debug.output_merged_xml {
                write_patched_xml(&debug_file_path(&config.output_dir, inner_path), template.document())?;
            }

            // NOTE: If the indexes are unknown, Nemesis variables are not replaced.
            let ids = match behavior_index_map.0.get(&key) {
                Some(indexes) => {
                    // Not known from the Nemesis patch xml.
                    if let Some(graph_data_id) = indexes.behavior_graph.as_deref() {
                        check_lengths(&template, graph_data_id)
                            .with_context(|_| NamesSnafu { path: output_path.clone() })?;
                    }
                    id_maps(&template, &indexes.string_data)
                }
                None => IdMaps::default(),
            };

            let mut document = template.into_document();
            document.sort_for_bytes(); // NOTE: If we don't sort hkx by dependency order, a T/A pose will occur.
            let header = match config.output_target {
                OutPutTarget::SkyrimLe => Header::skyrim_le(),
                OutPutTarget::SkyrimSe => Header::skyrim_se(),
            };
            let hkx_bytes =
                write_bytes(&document, &header, &ids).with_context(|_| HkxWriteSnafu { path: output_path.clone() })?;

            output_path.set_extension("hkx");
            fs::write(&output_path, hkx_bytes).with_context(|_| FailedIoSnafu { path: output_path.clone() })?;

            #[cfg(feature = "tracing")]
            tracing::info!("Generated: {}", output_path.display());
            Ok(())
        })
        .collect();

    filter_results(results)
}

fn debug_file_path(output_dir: &Path, inner_path: &Path) -> PathBuf {
    let mut path = stdx::path::joined(output_dir, &[".d_merge", ".debug"]);
    path.push(inner_path);
    path
}

/// Output template.json & template.json debug string
pub(crate) fn write_patched_json<S>(output_file: &Path, template_json: S) -> Result<()>
where
    S: serde::Serialize + core::fmt::Debug,
{
    if let Some(output_dir_all) = output_file.parent() {
        fs::create_dir_all(output_dir_all).context(FailedIoSnafu { path: output_dir_all })?;
    }
    if let Ok(pretty_json) = sonic_rs::to_string_pretty(&template_json) {
        let mut json_path = output_file.to_path_buf();
        json_path.set_extension("json");
        fs::write(&json_path, pretty_json).context(FailedIoSnafu { path: json_path })?;
    } else {
        // If pretty print fails, fall back to normal print
        let mut debug_path = output_file.to_path_buf();
        debug_path.set_extension("debug_json.log");
        fs::write(&debug_path, format!("{template_json:#?}")).context(FailedIoSnafu { path: debug_path })?;
    }

    Ok(())
}

fn write_patched_xml(output_path: &Path, document: &Document<'_>) -> Result<()> {
    let mut document = document.clone();
    document.sort_for_xml();
    let xml = write_xml(&document).with_context(|_| HkxWriteSnafu { path: output_path })?;

    let mut xml_path = output_path.to_path_buf();
    xml_path.set_extension("xml");
    if let Some(output_dir_all) = xml_path.parent() {
        fs::create_dir_all(output_dir_all).context(FailedIoSnafu { path: output_dir_all })?;
    }
    fs::write(&xml_path, &xml).context(FailedIoSnafu { path: xml_path.clone() })?;

    Ok(())
}
