//! One template being patched: its objects, and what the mod changes of them.

use std::{
    borrow::Cow,
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use gui_shared::settings::pages::patch::behavior::ParserMode;
use nemesis_diff::{View, XmlObject, normalize, object_patch, objects, resolve};

use super::{
    ExportFormat,
    locations::{file_name_of, file_stem, joined, meshes_path, nemesis_folder},
    read_dir, read_text,
};

/// One template object, indexed once when the template is loaded.
#[derive(Debug, Clone)]
pub struct TemplateObject {
    pub id: String,
    pub class: String,
    /// Its `name` field, if any (e.g. `GetUpModList`), for the list and the filter.
    pub name: String,
    pub text: String,
}

/// Where a behavior's patches go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// `Nemesis_Engine/mod/<code>/[_1stperson/]<name>/`: only the templates Nemesis knows
    /// (`NEMESIS_*_MAP` of `behavior_merge_types`).
    Nemesis { name: String, first_person: bool },
    /// `Nemesis_EngineExt/mod/<code>/<meshes path>.bin/`: any template.
    Ext,
}

/// The work on one behavior file (e.g. `draugrbehavior`).
#[derive(Debug)]
pub struct Behavior {
    /// Shown on the tab: the template's lowercase file stem (`_1stperson/` prefixed).
    pub name: String,
    pub template_path: PathBuf,
    /// e.g. `meshes/actors/draugr/behaviors/draugrbehavior.bin` (what Nemesis / d-merge key on).
    pub meshes_path: String,
    /// The Nemesis folder, if Nemesis supports this template.
    pub nemesis: Option<(String, bool)>,
    pub objects: Vec<TemplateObject>,
    /// `id` -> index in `objects`. The lookups run for every object in several places, so a scan
    /// of `objects` (a few thousand) each time would be quadratic.
    object_index: fast_hash::HashMap<String, u32>,
    /// Edited template objects: id -> object text.
    pub edits: BTreeMap<String, String>,
    /// New objects: `#code$N` -> object text.
    pub added: BTreeMap<String, String>,
    /// `animationsetdatasinglefile`: the "objects" are anim sets (`Project~Data/file.txt`), patched
    /// as `Nemesis_Engine/mod/<code>/animationsetdatasinglefile/<id>`. No new objects.
    pub(super) asdsf: bool,
    /// `animationdatasinglefile`: the "objects" are clip data files (`DefaultMale~1/Idle~mod$0.txt`),
    /// written as they are to `Nemesis_Engine/mod/<code>/animationdatasinglefile/<id>`.
    /// No template is read: new clips do not need one.
    pub adsf: bool,
    /// The new objects of the referenced mods, by id. Read only, and not written anywhere.
    /// See [`Workspace::ref_mods`].
    pub(super) refs: BTreeMap<String, RefObject>,
    /// The events and variables the referenced mods add.
    pub(crate) ref_events: Vec<String>,
    pub(crate) ref_variables: Vec<String>,
    /// The Pandora patch file of this template, once it was opened: what is exported for Pandora from
    /// then on, as it is. See [`PANDORA_DOC`].
    pub pandora_doc: Option<String>,
    /// The name of that file in the mod it was read from, e.g. `defaultmale~0_master`. Pandora has many
    /// names for a template: under another name, the old file would stay and the patch apply twice.
    pub(super) pandora_file: Option<String>,
    /// The objects `pandora_doc` was last applied for: what an edit of it may take back.
    pub pandora_doc_ids: Vec<String>,
}

/// A new object of a referenced mod. See [`Workspace::ref_mods`].
#[derive(Debug, Clone)]
pub struct RefObject {
    pub class: String,
    /// Shown as its name in the lists, e.g. `ref: amco`.
    label: String,
    pub text: String,
}

/// The id of a behavior's Pandora patch file among its objects: it opens in a tab as they do.
pub const PANDORA_DOC: &str = "pandora_patch.xml";

/// The class of the object holding the event and variable names.
pub const STRING_DATA: &str = "hkbBehaviorGraphStringData";

/// `id` -> position, for [`Behavior::template_object`].
pub fn index_objects(objects: &[TemplateObject]) -> fast_hash::HashMap<String, u32> {
    #[expect(clippy::cast_possible_truncation, reason = "far fewer than 4 billion objects")]
    objects.iter().enumerate().map(|(index, object)| (object.id.clone(), index as u32)).collect()
}

/// One object of [`Behavior::texts`].
#[derive(Debug, Clone, Copy)]
pub struct ObjectText<'a> {
    /// e.g. `#0106`, `#mymod$0`
    pub id: &'a str,
    /// e.g. `hkbClipGenerator`
    pub class: &'a str,
    /// The template's `name` field, e.g. `GetUpModList` (`""` for new objects).
    pub name: &'a str,
    pub text: &'a str,
    pub is_new: bool,
    pub is_edited: bool,
}

/// `<hkobject name="#m$0" class="hkbClipGenerator" ...>` -> `hkbClipGenerator` (`""` if missing).
pub fn class_attribute(text: &str) -> &str {
    text.split_once("class=\"").and_then(|(_, rest)| rest.split('"').next()).unwrap_or_default()
}

/// File stem of the anim set data template (`meshes/animationsetdatasinglefile.bin|txt`).
pub const ASDSF: &str = "animationsetdatasinglefile";

/// File stem of the clip data template (`meshes/animationdatasinglefile.bin|txt`).
pub const ADSF: &str = "animationdatasinglefile";

/// d-merge's `animationsetdatasinglefile.bin` (MessagePack) -> the original txt.
fn asdsf_bin_to_txt(bytes: &[u8]) -> Result<String, String> {
    use skyrim_anim_data::{
        asdsf::alt::{AltAsdsf, ser::serialize_alt_asdsf},
        diff_line::DiffLines,
    };
    let asdsf: AltAsdsf<'_> = rmp_serde::from_slice(bytes).map_err(|e| e.to_string())?;
    serialize_alt_asdsf(asdsf, DiffLines::DEFAULT, Default::default()).map_err(|e| e.to_string())
}

/// Cache file name of an id: `/` (anim set ids) can not be in a file name.
pub fn cache_file(id: &str) -> String {
    format!("{}.xml", id.replace('/', "%2F"))
}

pub(crate) fn index(object: XmlObject<'_>) -> TemplateObject {
    let name = object
        .text
        .split_once("<hkparam name=\"name\">")
        .and_then(|(_, rest)| rest.split_once("</hkparam>"))
        .map(|(name, _)| name.to_string())
        .unwrap_or_default();
    TemplateObject { id: object.id.to_string(), class: object.class.to_string(), name, text: object.text.to_string() }
}

impl Behavior {
    /// Reads and indexes the template (behavior xml, or the anim set data txt).
    /// A `.hkx` (d-merge's shipped template) is converted to XML first, with the ids of hkxcmd.
    ///
    /// # Errors
    /// The template could not be read or parsed.
    pub fn open(template_path: &Path) -> Result<Self, String> {
        if template_path.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(ADSF)) {
            return Ok(Self {
                name: ADSF.to_string(),
                template_path: template_path.to_path_buf(),
                meshes_path: format!("meshes/{ADSF}.bin"),
                nemesis: Some((ADSF.to_string(), false)),
                object_index: fast_hash::HashMap::default(),
                objects: Vec::new(),
                edits: BTreeMap::new(),
                added: BTreeMap::new(),
                asdsf: false,
                adsf: true,
                refs: BTreeMap::new(),
                ref_events: Vec::new(),
                ref_variables: Vec::new(),
                pandora_doc: None,
                pandora_file: None,
                pandora_doc_ids: Vec::new(),
            });
        }
        let bytes = std::fs::read(template_path).map_err(|e| format!("{}: {e}", template_path.display()))?;
        let is_bin = template_path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin"));
        let asdsf = template_path.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(ASDSF));
        let error = |e: String| format!("{}: {e}", template_path.display());
        if asdsf {
            let text = if is_bin {
                asdsf_bin_to_txt(&bytes).map_err(error)?
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            };
            let objects = nemesis_diff::asdsf::anim_sets(&text.replace("\r\n", "\n"))
                .map_err(error)?
                .into_iter()
                .map(|set| TemplateObject { id: set.id(), class: set.project, name: set.file, text: set.text })
                .collect::<Vec<_>>();
            return Ok(Self {
                name: ASDSF.to_string(),
                template_path: template_path.to_path_buf(),
                meshes_path: meshes_path(template_path),
                nemesis: Some((ASDSF.to_string(), false)),
                object_index: index_objects(&objects),
                objects,
                edits: BTreeMap::new(),
                added: BTreeMap::new(),
                asdsf: true,
                adsf: false,
                refs: BTreeMap::new(),
                ref_events: Vec::new(),
                ref_variables: Vec::new(),
                pandora_doc: None,
                pandora_file: None,
                pandora_doc_ids: Vec::new(),
            });
        }
        let xml = if template_path.extension().is_some_and(|e| e.eq_ignore_ascii_case("hkx")) {
            hkx_io::template_xml(&bytes, template_path).map_err(|e| e.to_string())?
        } else {
            String::from_utf8_lossy(&bytes).replace("\r\n", "\n")
        };
        let meshes_path = meshes_path(template_path);
        let nemesis = nemesis_folder(&meshes_path);
        let stem = template_path.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let name = match &nemesis {
            Some((_, true)) => format!("_1stperson/{stem}"),
            _ => stem,
        };
        let objects: Vec<_> = objects(&xml).into_iter().map(index).collect();
        Ok(Self {
            name,
            template_path: template_path.to_path_buf(),
            meshes_path,
            nemesis,
            object_index: index_objects(&objects),
            objects,
            edits: BTreeMap::new(),
            added: BTreeMap::new(),
            asdsf: false,
            adsf: false,
            refs: BTreeMap::new(),
            ref_events: Vec::new(),
            ref_variables: Vec::new(),
            pandora_doc: None,
            pandora_file: None,
            pandora_doc_ids: Vec::new(),
        })
    }

    /// Not a behavior but animation data: plain text, no objects with pointers, no new objects.
    pub const fn is_anim_data(&self) -> bool {
        self.asdsf || self.adsf
    }

    /// Patch file name of `id` (in [`Self::patch_dir`]): `#0106.txt`, or an anim data path as is.
    pub fn patch_file(&self, id: &str) -> String {
        if self.is_anim_data() { id.to_string() } else { format!("{id}.txt") }
    }

    /// d-merge's parser check of a patch, always in `Strict` mode: what is written here should be
    /// right, whatever the patch page lets through.
    ///
    /// # Errors
    /// What the parser rejects in the patch.
    pub fn validate(&self, id: &str, patch: &str) -> Result<(), crate::editor::parser_error::ParserError> {
        if self.adsf {
            crate::anim::patch_file::validate_adsf(id, patch, ParserMode::Strict)
        } else if self.asdsf {
            crate::anim::patch_file::validate_asdsf(id, patch)
        } else {
            nemesis_diff::validate(patch).map_err(Into::into)
        }
    }

    /// `ext`: the work is exported as NemesisExt ([`super::ExportFormat::NemesisExt`]), so even the
    /// templates Nemesis knows go there.
    pub fn target(&self, ext: bool) -> Target {
        match &self.nemesis {
            Some((name, first_person)) if !ext => Target::Nemesis { name: name.clone(), first_person: *first_person },
            _ => Target::Ext,
        }
    }

    /// The patch folder of this behavior under `<output>`. `ext`: see [`Self::target`]. Animation data
    /// is in the code's folder of the engine: `Nemesis_EngineExt` as NemesisExt, which only d-merge
    /// reads (as the user patch), else `Nemesis_Engine`.
    ///
    /// e.g. `Nemesis_Engine/mod/mymod/_1stperson/0_master`,
    /// `Nemesis_EngineExt/mod/mymod/meshes/actors/troll/behaviors/trollbehavior.bin`,
    /// `Nemesis_EngineExt/mod/mymod/animationdatasinglefile` (`ext`)
    pub fn patch_dir(&self, code: &str, ext: bool) -> PathBuf {
        let (nemesis, nemesis_ext) = (ExportFormat::Nemesis.to_static_str(), ExportFormat::NemesisExt.to_static_str());
        let (nemesis, anim_engine) = (Path::new(nemesis), Path::new(if ext { nemesis_ext } else { nemesis }));
        if self.asdsf {
            return joined(anim_engine, &["mod", code, ASDSF]);
        }
        if self.adsf {
            return joined(anim_engine, &["mod", code, ADSF]);
        }
        match self.target(ext) {
            Target::Nemesis { name, first_person: true } => joined(nemesis, &["mod", code, "_1stperson", &name]),
            Target::Nemesis { name, first_person: false } => joined(nemesis, &["mod", code, &name]),
            Target::Ext => joined(Path::new(nemesis_ext), &["mod", code, &self.meshes_path]),
        }
    }

    /// Cache folder name: unique per template (`0_master` exists in 1st and 3rd person).
    pub(super) fn cache_name(&self) -> String {
        self.meshes_path.replace(['/', '\\'], "~")
    }

    /// The id of the first template object of `class` (e.g. the `hkbBehaviorGraphStringData`).
    pub fn object_of_class(&self, class: &str) -> Option<&str> {
        self.objects.iter().find(|o| o.class == class).map(|o| o.id.as_str())
    }

    /// The class of object `id` (a template object or a new one).
    pub fn class_of(&self, id: &str) -> Option<&str> {
        if let Some(text) = self.added.get(id) {
            return Some(class_attribute(text));
        }
        self.template_object(id)
            .map(|o| o.class.as_str())
            .or_else(|| self.refs.get(id).map(|object| object.class.as_str()))
    }

    /// Has `id` a patch preview? Not a new object (written as is), an object of a referenced mod, nor
    /// the Pandora document.
    pub fn has_preview(&self, id: &str) -> bool {
        !self.added.contains_key(id) && !self.is_ref(id) && id != PANDORA_DOC
    }

    /// A file `id` of the animation data, read from a mod: a patch (with `MOD_CODE` blocks, e.g.
    /// `$header$/$header$.txt`) is the template's object (its original side) and its edit (the mod's
    /// side), as an XML object is: the editor has the text as the mod makes it, the markers are the
    /// preview's. A file without blocks is a new one, written as is.
    pub(crate) fn add_anim_file(&mut self, id: String, text: String) {
        if !text.contains("<!-- MOD_CODE") {
            self.added.insert(id, text);
            return;
        }
        self.read_anim_patch(id, &text);
    }

    /// An animation data patch `text` of `id` (with `MOD_CODE` blocks) as its edit: of the template's
    /// object if it has one (a set of the anim set data), else of one made of the patch's original
    /// side. See [`Self::add_anim_file`].
    pub(crate) fn read_anim_patch(&mut self, id: String, text: &str) {
        let edited = resolve(text, View::Mod).into_owned();
        if self.template_object(&id).is_some() {
            self.set_text(&id, &edited);
            return;
        }
        let original = resolve(text, View::Original).into_owned();
        #[expect(clippy::cast_possible_truncation, reason = "far fewer than 4 billion objects")]
        self.object_index.insert(id.clone(), self.objects.len() as u32);
        let object = TemplateObject { id: id.clone(), class: String::new(), name: String::new(), text: original };
        self.objects.push(object);
        self.set_text(&id, &edited);
    }

    /// Is `id` an object of a referenced mod, which can be looked at but not changed?
    pub fn is_ref(&self, id: &str) -> bool {
        self.refs.contains_key(id) && !self.added.contains_key(id)
    }

    /// The folders of `mod_dir` that could hold patches of this template.
    ///
    /// e.g. `<mod_dir>/_1stperson/0_master`, `<mod_dir>/meshes/actors/x/behaviors/x.bin`
    pub fn patch_folders_in(&self, mod_dir: &Path) -> Vec<PathBuf> {
        let mut folders = vec![mod_dir.join(&self.meshes_path)];
        if let Some((name, first_person)) = &self.nemesis {
            let folder = if *first_person { joined(mod_dir, &["_1stperson", name]) } else { mod_dir.join(name) };
            folders.push(folder);
        }
        folders
    }

    /// Takes in what the referenced mod at `mod_dir` adds to this template: its new objects, and the
    /// events and variables in its patch of the names object. Its edits of template objects are
    /// not: those are its own business, and it is merged with this mod anyway.
    ///
    /// Its names object is kept too, as `#0083@amco` (see [`Self::ref_names_objects`]): where its
    /// events and variables are defined, for `$eventID[x]$` to go to.
    ///
    /// `done` counts the files read.
    pub fn read_ref(&mut self, mod_dir: &Path, done: &std::sync::atomic::AtomicUsize) {
        if self.is_anim_data() {
            return;
        }
        let code = file_name_of(mod_dir);
        let files: Vec<PathBuf> = self
            .patch_folders_in(mod_dir)
            .iter()
            .filter_map(|folder| read_dir(folder).ok())
            .flatten()
            .filter(|path| file_stem(path).starts_with('#'))
            .collect();
        for file in files {
            done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Ok(text) = read_text(&file) else { continue };
            let id = file_stem(&file);
            if self.template_object(&id).is_some_and(|object| object.class == STRING_DATA) {
                let names = resolve(&text, View::Mod);
                self.read_ref_names(&names);
                let ref_id = format!("{id}@{code}");
                // Its own id in its text: nothing takes it for the template's object it patches.
                let text = names.replacen(&format!("name=\"{id}\""), &format!("name=\"{ref_id}\""), 1);
                let object = RefObject { class: STRING_DATA.to_owned(), label: format!("ref: {code}"), text };
                self.refs.insert(ref_id, object);
            } else if self.template_object(&id).is_none() {
                let (class, label) = (class_attribute(&text).to_owned(), format!("ref: {code}"));
                self.refs.insert(id, RefObject { class, label, text });
            }
        }
    }

    /// The names in `text` (the names object, as a referenced mod has it) that the template does not
    /// have.
    fn read_ref_names(&mut self, text: &str) {
        let Some(id) = self.object_of_class(STRING_DATA) else { return };
        let template = self.template_object(id).map_or("", |object| &object.text);
        let new_names = |field: &str| {
            let known = nemesis_diff::vars::names(template, field);
            let names = nemesis_diff::vars::names(text, field);
            names.into_iter().filter(|name| !known.contains(name)).map(str::to_owned).collect::<Vec<String>>()
        };
        let (events, variables) = (new_names("eventNames"), new_names("variableNames"));
        self.ref_events.extend(events);
        self.ref_variables.extend(variables);
    }

    /// The names objects of the referenced mods, `(id, text)`: where the events and variables they add
    /// are defined. e.g. `("#0083@amco", "<hkobject name=\"#0083@amco\" ...")`
    pub fn ref_names_objects(&self) -> impl Iterator<Item = (&str, &str)> {
        let names = self.refs.iter().filter(|(_, object)| object.class == STRING_DATA);
        names.map(|(id, object)| (id.as_str(), object.text.as_str()))
    }

    /// One object with its current text, if it exists.
    pub fn object_text(&self, id: &str) -> Option<ObjectText<'_>> {
        if let Some((id, text)) = self.added.get_key_value(id) {
            return Some(ObjectText {
                id,
                class: class_attribute(text),
                name: "",
                text,
                is_new: true,
                is_edited: false,
            });
        }
        let Some(object) = self.template_object(id) else {
            let (id, object) = self.refs.get_key_value(id)?;
            return Some(Self::ref_text(id, object));
        };
        let edit = self.edits.get(id);
        Some(ObjectText {
            id: &object.id,
            class: &object.class,
            name: &object.name,
            text: edit.unwrap_or(&object.text),
            is_new: false,
            is_edited: edit.is_some(),
        })
    }

    /// `object` of a referenced mod as the lists see it: like an object of the template.
    pub fn ref_text<'a>(id: &'a str, object: &'a RefObject) -> ObjectText<'a> {
        ObjectText {
            id,
            class: &object.class,
            name: &object.label,
            text: &object.text,
            is_new: false,
            is_edited: false,
        }
    }

    /// Every object with its current text: the new ones first, then the template's.
    pub fn texts(&self) -> impl Iterator<Item = ObjectText<'_>> {
        let new = self.added.iter().map(|(id, text)| ObjectText {
            id,
            class: class_attribute(text),
            name: "",
            text,
            is_new: true,
            is_edited: false,
        });
        let template = self.objects.iter().map(|o| ObjectText {
            id: &o.id,
            class: &o.class,
            name: &o.name,
            text: self.edits.get(&o.id).unwrap_or(&o.text),
            is_new: false,
            is_edited: self.edits.contains_key(&o.id),
        });
        let refs = self.refs.iter().filter(|(id, _)| !self.added.contains_key(*id));
        new.chain(template).chain(refs.map(|(id, object)| Self::ref_text(id, object)))
    }

    pub fn template_object(&self, id: &str) -> Option<&TemplateObject> {
        self.object_index.get(id).map(|&index| &self.objects[index as usize])
    }

    /// The current text of `id`: its edit, a new object, or the template object.
    pub fn text(&self, id: &str) -> Option<&str> {
        if id == PANDORA_DOC {
            return self.pandora_doc.as_deref();
        }
        self.edits
            .get(id)
            .or_else(|| self.added.get(id))
            .map(String::as_str)
            .or_else(|| self.template_object(id).map(|o| o.text.as_str()))
            .or_else(|| self.refs.get(id).map(|object| object.text.as_str()))
    }

    /// Stores `text` as the new text of `id` (an edit back to the template removes the edit).
    pub fn set_text(&mut self, id: &str, text: &str) {
        if id == PANDORA_DOC {
            self.pandora_doc = Some(text.to_owned());
        } else if let Some(added) = self.added.get_mut(id) {
            text.clone_into(added);
        } else if self.template_object(id).is_some_and(|o| normalize(&o.text) == normalize(text)) {
            self.edits.remove(id);
        } else if let Some(edited) = self.edits.get_mut(id) {
            text.clone_into(edited);
        } else {
            self.edits.insert(id.to_owned(), text.to_owned());
        }
    }

    /// The `#XXXX.txt` contents of an edited object, or the new object's text.
    pub fn patch(&self, code: &str, id: &str) -> Option<Cow<'_, str>> {
        if let Some(text) = self.added.get(id) {
            // Animation data has lines, not XML: nothing to normalize.
            return Some(if self.is_anim_data() { Cow::Borrowed(text) } else { normalize(text) });
        }
        object_patch(code, &self.template_object(id)?.text, self.edits.get(id)?).map(Cow::Owned)
    }

    /// `#code$N` with the next free `N`.
    pub fn next_id(&self, code: &str) -> String {
        let prefix = format!("#{code}$");
        let next = self
            .added
            .keys()
            .filter_map(|id| id.strip_prefix(&prefix)?.parse::<usize>().ok())
            .max()
            .map_or(0, |n| n + 1);
        format!("{prefix}{next}")
    }

    /// Adds a new object of `class` with every field at its default (see [`nemesis_diff::schema::skeleton`]).
    pub fn add_class(&mut self, code: &str, class: &str) -> Option<String> {
        let id = self.next_id(code);
        let text = nemesis_diff::schema::skeleton(class, &id)?;
        self.added.insert(id.clone(), text);
        Some(id)
    }

    /// Adds a copy of `from` (or an empty object) as `#code$N`, with the next free `N`.
    pub fn add_object(&mut self, code: &str, from: Option<&str>) -> String {
        let id = self.next_id(code);
        let text = match from.and_then(|from| Some((from, self.text(from)?))) {
            Some((from, text)) => text.replacen(&format!("name=\"{from}\""), &format!("name=\"{id}\""), 1),
            None => {
                format!("\t\t<hkobject name=\"{id}\" class=\"\" signature=\"\">\n\t\t</hkobject>\n")
            }
        };
        self.added.insert(id.clone(), text);
        id
    }
}

#[cfg(test)]
mod preview_tests {
    use std::path::Path;

    use super::Behavior;
    /// A file of the animation data with `MOD_CODE` blocks (a header the mod adds to) is the
    /// template's and its edit: the editor has no marker, the preview has them again, of the work's
    /// code. One without blocks is written as is.
    #[test]
    fn an_anim_patch_is_a_template_and_its_edit() {
        let mut adsf = Behavior::open(Path::new("meshes/animationdatasinglefile.bin")).unwrap();
        let header = "$header$/$header$.txt";
        let blocks = "A.txt\n<!-- MOD_CODE ~m~ OPEN -->\nNew.txt\n<!-- CLOSE -->\n";
        adsf.add_anim_file(header.to_owned(), blocks.to_owned());
        adsf.add_anim_file("D~1/Slide~slide$0.txt".to_owned(), "Slide\n".to_owned());

        assert_eq!(adsf.text(header), Some("A.txt\nNew.txt\n"), "the editor's: no marker");
        assert_eq!(adsf.patch("m", header).as_deref(), Some(blocks), "the preview's: the blocks again");
        assert!(adsf.has_preview(header));
        assert!(!adsf.has_preview("D~1/Slide~slide$0.txt"), "new, written as is");
    }
}
