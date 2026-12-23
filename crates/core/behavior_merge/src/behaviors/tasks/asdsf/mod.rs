mod sort;

// The patch types are shared with `fnis_patch_gen`.
pub(crate) mod path_parser;
pub(crate) mod types;

use std::{
    borrow::Cow,
    path::{Path, PathBuf},
};

pub(crate) use behavior_merge_types::asdsf::{AsdsfPatch, EditAnimSet, PatchKind};
use rayon::{iter::Either, prelude::*};
use skyrim_anim_data::{
    asdsf::{
        alt::{
            AltAsdsf,
            ser::{SubHeaderDiffMap, serialize_alt_asdsf},
        },
        patch::de::deserializer::parse_anim_set_diff_patch,
    },
    diff_line::{DiffLines, deserializer::parse_lines_diff_patch},
};
use snafu::ResultExt as _;
use stdx::path::joined;
use winnow::Parser;

use self::{
    path_parser::{ParsedAsdsfPatchPath, ParserType, parse_asdsf_path},
    sort::dedup_patches_by_priority_parallel,
    types::OwnedAsdsfPatchMap,
};
use crate::{
    Config, PatchMaps,
    behaviors::tasks::hkx::generate::write_patched_json,
    config::CollectedPatches,
    errors::{
        AnimPatchErrKind, AnimPatchErrSubKind, Error, FailedDiffLinesPatchSnafu, FailedIoSnafu,
        FailedParseAdsfTemplateSnafu, FailedParseAsdsfPatchSnafu, FailedParseEditAsdsfPatchSnafu,
        FailedSerializeAsdsfSnafu,
    },
};

const ASDSF_INNER_PATH: &str = "meshes/animationsetdatasinglefile.bin";

/// Patch to `animationsetdatasinglefile.txt`
pub(crate) fn apply_asdsf_patches(
    owned_anim_data_patches: OwnedAsdsfPatchMap,
    id_order: &PatchMaps,
    config: &Config,
    fnis_asdsf_patches: Vec<AsdsfPatch<'_>>,
) -> Vec<Error> {
    // 1/5 Parse adsf patch
    let (mut borrowed_patches, mut errors): (Vec<_>, Vec<Error>) =
        owned_anim_data_patches.0.par_iter().partition_map(|path| match parse_anim_data_patch(path) {
            Ok(v) => Either::Left(v),
            Err(e) => Either::Right(e),
        });
    if !config.hidden_patches.is_empty() {
        borrowed_patches.retain(|patch| !is_hidden(patch, config));
    }
    borrowed_patches.par_extend(fnis_asdsf_patches);

    // 2/5 Sort by priority ids.(to vec 2 loop) => borrowed_map
    sort_patches_by_priority(&mut borrowed_patches, id_order);
    let borrowed_patches = dedup_patches_by_priority_parallel(borrowed_patches);

    if let Some(inspect) = &config.patch_inspector {
        inspect(CollectedPatches::Asdsf { target: ASDSF_INNER_PATH, patches: &borrowed_patches });
        return errors;
    }

    if config.debug.output_patch_json && !borrowed_patches.is_empty() {
        output_debug_patch_json(&borrowed_patches, config);
    }

    macro_rules! bail {
        ($expr:expr) => {
            match $expr {
                Ok(adsf) => adsf,
                Err(err) => {
                    errors.push(err);
                    return errors;
                }
            }
        };
    }

    // 3/5 read template asdsf.
    let alt_asdsf_bytes = bail!(read_asdsf_file(config));
    let mut alt_adsf: AltAsdsf = bail!(
        rmp_serde::from_slice(&alt_asdsf_bytes)
            .with_context(|_| { FailedParseAdsfTemplateSnafu { path: config.resource_dir.join(ASDSF_INNER_PATH) } })
    );

    let mut txt_project_header_patches = DiffLines::DEFAULT;

    let mut sub_txt_header_patch_map = SubHeaderDiffMap::default();

    // 4/5. Apply adsf patch to base adsf(anim_data & motion data).
    for mut asdsf_patch in borrowed_patches {
        match asdsf_patch.patch {
            PatchKind::TxtProjectHeader(ref mut diff) => {
                txt_project_header_patches.0.par_extend(core::mem::take(&mut diff.0));
                continue;
            }
            PatchKind::SubTxtHeader(ref mut diff) => {
                use std::collections::hash_map::Entry;

                let lines = core::mem::take(&mut diff.0);
                match sub_txt_header_patch_map.entry(asdsf_patch.target) {
                    Entry::Occupied(mut e) => {
                        e.get_mut().0.par_extend(lines);
                    }
                    Entry::Vacant(e) => {
                        e.insert(DiffLines(lines));
                    }
                }
                continue;
            }
            _ => (),
        }

        if let Some(anim_data) = alt_adsf.txt_projects.0.get_mut(asdsf_patch.target) {
            match asdsf_patch.patch {
                PatchKind::AddAnimSet { patch, file_name, .. } => {
                    anim_data.0.insert(file_name, patch);
                }
                PatchKind::EditAnimSet(edit_anim) => {
                    let file_name = edit_anim.file_name;
                    if let Some(anim) = anim_data.0.get_mut(file_name) {
                        bail!(
                            edit_anim
                                .patch
                                .into_apply(anim)
                                .with_context(|_| { FailedParseEditAsdsfPatchSnafu { path: edit_anim.file_name } })
                        );
                    }
                }
                PatchKind::TxtProjectHeader(_) | PatchKind::SubTxtHeader(_) => {}
            };
        }
    }

    if config.debug.output_merged_json
        && let Err(_err) = output_merged_alt_adsf(&alt_adsf, config)
    {
        tracing::error!("{_err}");
    }

    // 5/5 Write adsf.
    let mut output_path = config.output_dir.join(ASDSF_INNER_PATH);
    output_path.set_extension("txt");
    bail!(write_alt_asdsf_file(output_path, alt_adsf, txt_project_header_patches, sub_txt_header_patch_map,));

    errors
}

/// Is the file of this patch hidden? See `HiddenPatches`. The headers only add.
fn is_hidden(patch: &AsdsfPatch<'_>, config: &Config) -> bool {
    let name = match &patch.patch {
        PatchKind::AddAnimSet { file_name, .. } => file_name.as_ref(),
        PatchKind::EditAnimSet(edit) => edit.file_name,
        _ => return false,
    };
    // An id is a mod code, or the path up to it.
    let code = patch.id.rsplit(['/', '\\']).next().unwrap_or(patch.id);
    let rules = config.hidden_patches.rules_of(code, ASDSF_INNER_PATH);
    rules.is_some_and(|rules| rules.hides_file(patch.target, name))
}

fn parse_anim_data_patch<'a>(
    (path, (asdsf_patch, priority)): (&'a PathBuf, &'a (String, usize)),
) -> Result<AsdsfPatch<'a>, Error> {
    let priority = *priority;

    let ParsedAsdsfPatchPath {
        target, // e.g. DefaultFemale
        id,     // e.g. slide
        parser_type,
    } = parse_asdsf_path(path)?;

    let patch = match parser_type {
        ParserType::TxtProjectHeader => {
            PatchKind::TxtProjectHeader(parse_lines_diff_patch(asdsf_patch, priority).with_context(|_| {
                FailedDiffLinesPatchSnafu {
                    kind: AnimPatchErrKind::Asdsf,
                    sub_kind: AnimPatchErrSubKind::TxtProjectHeader,
                    path,
                }
            })?)
        }
        ParserType::SubTxtHeader => {
            PatchKind::SubTxtHeader(parse_lines_diff_patch(asdsf_patch, priority).with_context(|_| {
                FailedDiffLinesPatchSnafu {
                    kind: AnimPatchErrKind::Asdsf,
                    sub_kind: AnimPatchErrSubKind::SubTxtHeader,
                    path,
                }
            })?)
        }
        ParserType::AddAnimSet(file_name) => {
            let patch = skyrim_anim_data::asdsf::normal::de::anim_set_data
                .parse(asdsf_patch)
                .map_err(|err| winnow_ext::ReadableError::from_parse(err))
                .with_context(|_| FailedParseAsdsfPatchSnafu { path: path.clone() })?;
            PatchKind::AddAnimSet { patch, priority, file_name: Cow::Borrowed(file_name) }
        }
        ParserType::EditAnimSet(file_name) => {
            let patch = parse_anim_set_diff_patch(asdsf_patch, priority)
                .with_context(|_| FailedParseEditAsdsfPatchSnafu { path: path.clone() })?;
            PatchKind::EditAnimSet(Box::new(EditAnimSet { patch, priority, file_name }))
        }
    };
    Ok(AsdsfPatch { target, id, patch })
}

/// Sorts ADSF patches by mod priority.
///
/// Higher-priority patches are processed after lower-priority patches.
fn sort_patches_by_priority(patches: &mut [AsdsfPatch], id_orders: &PatchMaps) {
    patches.par_sort_by_key(|patch| {
        id_orders
            .nemesis_entries
            .get(patch.id)
            .copied()
            .or_else(|| id_orders.fnis_entries.get(patch.id).copied())
            .unwrap_or(usize::MAX)
    });
}

/// Read `animationsetdatasinglefile.txt` from the resource directory
fn read_asdsf_file(config: &Config) -> Result<Vec<u8>, Error> {
    let adsf_read_path = config.resource_dir.join(ASDSF_INNER_PATH);
    let adsf_string = std::fs::read(&adsf_read_path).with_context(|_| FailedIoSnafu { path: adsf_read_path })?;
    Ok(adsf_string)
}

/// Write a `animationsetdatasinglefile.txt` file
fn write_alt_asdsf_file(
    path: impl AsRef<Path>,
    alt_asdsf: AltAsdsf,
    patches: DiffLines,
    sub_txt_header_patch_map: SubHeaderDiffMap,
) -> Result<(), Error> {
    let path = path.as_ref();

    let serialized = serialize_alt_asdsf(alt_asdsf, patches, sub_txt_header_patch_map).with_context(|_| {
        FailedSerializeAsdsfSnafu {
            kind: AnimPatchErrKind::Asdsf,
            sub_kind: AnimPatchErrSubKind::TxtProjectHeader,
            path,
        }
    })?;

    if let Some(parent_dir) = path.parent() {
        let _ = std::fs::create_dir_all(parent_dir);
    }
    std::fs::write(path, serialized).with_context(|_| FailedIoSnafu { path: path.to_path_buf() })?;

    #[cfg(feature = "tracing")]
    tracing::info!("Generated: {}", path.display());
    Ok(())
}

/// Outputs debug JSON files for each patch in the provided slice.
fn output_debug_patch_json(patches: &[AsdsfPatch], config: &Config) {
    let mut dest_path = joined(&config.output_dir, &[".d_merge", ".debug", "patches", ASDSF_INNER_PATH]);
    dest_path.set_extension("patch.json");
    if let Err(_err) = write_patched_json(&dest_path, patches) {
        #[cfg(feature = "tracing")]
        tracing::error!("{_err}");
    };
}

/// Debug merged json.
fn output_merged_alt_adsf(alt_adsf: &AltAsdsf, config: &Config) -> Result<(), Error> {
    let mut dest_path = joined(&config.output_dir, &[".d_merge", ".debug", ASDSF_INNER_PATH]);
    dest_path.set_extension("json");
    write_patched_json(&dest_path, alt_adsf)
}
