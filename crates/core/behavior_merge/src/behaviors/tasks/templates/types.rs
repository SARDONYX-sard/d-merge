use dashmap::DashMap;
use fast_hash::HashMap;
use hkx_patch::Patcher;

use crate::behaviors::tasks::templates::key::TemplateKey;

/// A template file as it was read.
#[derive(Debug)]
pub(crate) enum TemplateFile {
    /// The hkx file of the game.
    Hkx(Vec<u8>),
    /// A template of the user. It has the object ids of `hkxcmd`, as all XML.
    Xml(String),
}

/// - key: template name
/// - value: content
pub(crate) type OwnedTemplateMap = HashMap<TemplateKey<'static>, TemplateFile>;

/// - key: template name (e.g. `meshes/actors/character/behaviors/0_master.bin`)
/// - value: the template to patch
pub(crate) type TemplateMap<'a> = DashMap<TemplateKey<'static>, Patcher<'a>, fast_hash::RandomState>;
