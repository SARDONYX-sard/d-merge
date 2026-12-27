//! Patched templates -> hkx files
use std::{
    fs,
    path::{Path, PathBuf},
};

use hkx::{Document, Header, IdMaps, write_bytes, write_xml};
use hkx_patch::Patcher;
use snafu::ResultExt;

use super::names::{check_lengths, id_maps};
use crate::{
    Config, OutPutTarget,
    behaviors::tasks::{patches::types::BehaviorIndexes, templates::key::TemplateKey},
    config::Output,
    errors::{FailedIoSnafu, HkxWriteSnafu, NamesSnafu, Result},
};

/// Writes a patched template as the hkx file of the game.
///
/// `indexes`: where its event and variable names are. `None`: Nemesis variables are not replaced.
///
/// # Errors
/// Its names do not fit to their infos, or it cannot be written.
pub(crate) fn write_behavior(
    behavior: Patcher<'_>,
    key: &TemplateKey<'_>,
    indexes: Option<&BehaviorIndexes>,
    config: &Config,
) -> Result<()> {
    let inner_path = key.as_meshes_inner_path();
    let mut output_path = config.output_dir.join(inner_path);

    if let Some(output_dir_all) = output_path.parent() {
        fs::create_dir_all(output_dir_all).context(FailedIoSnafu { path: output_dir_all })?;
    }

    // Before the checks: this file shows what the patches made of the template when a check fails.
    if config.debug.output_merged_xml {
        write_patched_xml(&debug_file_path(&config.output_dir, inner_path), behavior.document())?;
    }

    let ids = match indexes {
        Some(indexes) => {
            // Not known from the Nemesis patch xml.
            if let Some(graph_data_id) = indexes.behavior_graph.as_deref() {
                check_lengths(&behavior, graph_data_id).with_context(|_| NamesSnafu { path: output_path.clone() })?;
            }
            id_maps(&behavior, &indexes.string_data)
        }
        None => IdMaps::default(),
    };

    let mut document = behavior.into_document();
    let hkx_bytes = {
        document.sort_for_bytes(); // NOTE: If we don't sort hkx by dependency order, a T/A pose will occur.
        let header = match config.output_target {
            OutPutTarget::SkyrimLe => Header::skyrim_le(),
            OutPutTarget::SkyrimSe => Header::skyrim_se(),
        };
        write_bytes(&document, &header, &ids).with_context(|_| HkxWriteSnafu { path: output_path.clone() })?
    };

    output_path.set_extension("hkx");
    fs::write(&output_path, hkx_bytes).with_context(|_| FailedIoSnafu { path: output_path.clone() })?;

    if let Some(inspect) = &config.output_inspector {
        inspect(Output::Hkx { path: inner_path, document: &document });
    }

    #[cfg(feature = "tracing")]
    tracing::info!("Generated: {}", output_path.display());
    Ok(())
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
