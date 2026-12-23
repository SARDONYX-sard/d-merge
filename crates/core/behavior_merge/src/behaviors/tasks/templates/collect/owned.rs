use std::path::Path;

use fast_hash::HashSet;
use rayon::{iter::Either, prelude::*};
use snafu::ResultExt as _;

use crate::{
    behaviors::tasks::templates::{
        key::TemplateKey,
        types::{OwnedTemplateMap, TemplateFile},
    },
    errors::{Error, FailedIoSnafu, Result},
};

/// Collect templates path & content map.
///
/// - `template_root`: meshes parent dir. e.g. `assets/templates`. This means search `asserts/templates/meshes/...`
pub(crate) fn collect_templates(
    template_root: &Path,
    template_names: HashSet<TemplateKey<'static>>,
) -> (OwnedTemplateMap, Vec<Error>) {
    template_names.into_par_iter().partition_map(|key| match read_template(template_root, &key) {
        Ok(file) => Either::Left((key, file)),
        Err(err) => Either::Right(err),
    })
}

/// A name ends with `.bin` in patches (`Nemesis_EngineExt/mod/a/meshes/x.bin/#0029.txt`) and settings. The file
/// has another extension:
///
/// - `<template_root>/meshes/actors/character/behaviors/0_master.hkx`
/// - `<template_root>/meshes/actors/character/behaviors/0_master.xml` if there is no `.hkx`
fn read_template(template_root: &Path, key: &TemplateKey<'_>) -> Result<TemplateFile> {
    let mut path = template_root.join(key.as_meshes_inner_path());
    path.set_extension("hkx");
    if path.is_file() {
        return Ok(TemplateFile::Hkx(std::fs::read(&path).context(FailedIoSnafu { path })?));
    }
    path.set_extension("xml");
    if path.is_file() {
        return Ok(TemplateFile::Xml(std::fs::read_to_string(&path).context(FailedIoSnafu { path })?));
    }
    path.set_extension("hkx");
    Err(Error::NotFoundTemplate { template_name: path.display().to_string() })
}
