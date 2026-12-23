//! A template file, and the behavior in it.
use std::path::Path;

use hkx::{read_bytes, read_xml};
use hkx_patch::Patcher;
use hkxcmd_ids::assign_ids;
use snafu::ResultExt as _;

use crate::{
    behaviors::tasks::templates::key::TemplateKey,
    errors::{Error, FailedIoSnafu, Result, TemplateIdSnafu, TemplateSnafu, TemplateXmlSnafu},
};

/// A template file as it was read.
#[derive(Debug)]
pub(crate) enum TemplateFile {
    /// The hkx file of the game.
    Hkx(Vec<u8>),
    /// A template of the user. It has the object ids of `hkxcmd`, as all XML.
    Xml(String),
}

impl TemplateFile {
    /// A name ends with `.bin` in patches (`Nemesis_EngineExt/mod/a/meshes/x.bin/#0029.txt`) and settings. The
    /// file has another extension:
    ///
    /// - `<template_root>/meshes/actors/character/behaviors/0_master.hkx`
    /// - `<template_root>/meshes/actors/character/behaviors/0_master.xml` if there is no `.hkx`
    ///
    /// `template_root`: the parent of `meshes`. e.g. `assets/templates`
    ///
    /// # Errors
    /// There is no such file, or it cannot be read.
    pub(crate) fn read(template_root: &Path, key: &TemplateKey<'_>) -> Result<Self> {
        let mut path = template_root.join(key.as_meshes_inner_path());
        path.set_extension("hkx");
        if path.is_file() {
            return Ok(Self::Hkx(std::fs::read(&path).context(FailedIoSnafu { path })?));
        }
        path.set_extension("xml");
        if path.is_file() {
            return Ok(Self::Xml(std::fs::read_to_string(&path).context(FailedIoSnafu { path })?));
        }
        path.set_extension("hkx");
        Err(Error::NotFoundTemplate { template_name: path.display().to_string() })
    }

    /// All objects have the ids that patches use. e.g. `#0106`
    ///
    /// # Errors
    /// The content is wrong, or its objects cannot be numbered.
    pub(crate) fn parse(&self, key: &TemplateKey<'_>) -> Result<Patcher<'_>> {
        let path = key.as_meshes_inner_path();
        let document = match self {
            Self::Hkx(bytes) => {
                let mut document = read_bytes(bytes).with_context(|_| TemplateSnafu { path })?;
                assign_ids(&mut document).with_context(|_| TemplateIdSnafu { path })?;
                document
            }
            Self::Xml(xml) => read_xml(xml).with_context(|_| TemplateXmlSnafu { path })?,
        };
        Ok(Patcher::new(document))
    }
}
