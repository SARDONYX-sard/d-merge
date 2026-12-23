use hkx::{read_bytes, read_xml};
use hkx_patch::Patcher;
use hkxcmd_ids::assign_ids;
use rayon::{iter::Either, prelude::*};
use snafu::ResultExt as _;

use crate::{
    behaviors::tasks::templates::{
        key::TemplateKey,
        types::{OwnedTemplateMap, TemplateFile, TemplateMap},
    },
    errors::{Error, Result, TemplateIdSnafu, TemplateSnafu, TemplateXmlSnafu},
};

/// Parses the templates. All objects have the ids that patches use. e.g. `#0106`
pub(crate) fn collect_templates(templates: &OwnedTemplateMap) -> (TemplateMap<'_>, Vec<Error>) {
    templates.into_par_iter().partition_map(|(key, file)| match parse(key, file) {
        Ok(template) => Either::Left((key.clone(), template)),
        Err(err) => Either::Right(err),
    })
}

fn parse<'a>(key: &TemplateKey<'_>, file: &'a TemplateFile) -> Result<Patcher<'a>> {
    let path = key.as_meshes_inner_path();
    let document = match file {
        TemplateFile::Hkx(bytes) => {
            let mut document = read_bytes(bytes).with_context(|_| TemplateSnafu { path })?;
            assign_ids(&mut document).with_context(|_| TemplateIdSnafu { path })?;
            document
        }
        TemplateFile::Xml(xml) => read_xml(xml).with_context(|_| TemplateXmlSnafu { path })?,
    };
    Ok(Patcher::new(document))
}
