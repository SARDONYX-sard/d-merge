//! The files of a work in its cache directory, and which of them changed since the last save.
//!
//! ```text
//! <cache>/<code>/info.ini, workspace.json, view.json, history.json, resolutions.json      Place { dir: "", .. }
//! <cache>/<code>/meshes~actors~..~0_master.bin/template.path, pandora_file, #0106.xml ..  Place { dir: "meshes~..", .. }
//! ```
//! A save runs on the UI thread after each edit, and a work has thousands of objects and a history of megabytes. So
//! [`for_each_file`] lends what is to be kept, and only the hash of it is taken. A path or a text is made just for a
//! file that is written.

use std::{
    borrow::Cow,
    hash::BuildHasher as _,
    path::{Path, PathBuf},
};

use fast_hash::HashMap;

use super::{
    Behavior, PANDORA_DOC, Workspace, WorkspaceFile, behavior::cache_file, history::History, mod_info::info_ini, write,
};

pub(super) const WORKSPACE_FILE: &str = "workspace.json";
pub(super) const VIEW_FILE: &str = "view.json";
/// See [`super::history`].
pub(super) const HISTORY_FILE: &str = "history.json";
/// See [`Workspace::resolutions`].
pub(super) const RESOLUTIONS_FILE: &str = "resolutions.json";

/// Where a file is in the cache directory of a work.
#[derive(Debug, Clone, Copy)]
pub(super) struct Place<'a> {
    /// That of a behavior ([`Behavior::cache_name`]). Empty: the directory of the work itself.
    dir: &'a str,
    name: Name<'a>,
}

#[derive(Debug, Clone, Copy)]
enum Name<'a> {
    /// e.g. `template.path`
    File(&'a str),
    /// The object with this id. e.g. `#0106`, whose file is `#0106.xml`
    Object(&'a str),
}

impl<'a> Place<'a> {
    const fn top(name: &'a str) -> Self {
        Self { dir: "", name: Name::File(name) }
    }

    /// e.g. `<root>/meshes~actors~cow~cow.bin/#0106.xml`
    fn path(self, root: &Path) -> PathBuf {
        let dir = if self.dir.is_empty() { root.to_path_buf() } else { root.join(self.dir) };
        match self.name {
            Name::File(name) => dir.join(name),
            Name::Object(id) => dir.join(cache_file(id)),
        }
    }
}

/// What a file is to hold.
#[derive(Debug)]
pub(super) enum Content<'a> {
    Text(Cow<'a, str>),
    History(&'a History),
    /// An edit of the animation data. It is kept as its patch, as the mod has it: its original side is not in the
    /// template (see [`Behavior::add_anim_file`]), and is read back from it.
    AnimEdit {
        behavior: &'a Behavior,
        id: &'a str,
        text: &'a str,
    },
}

impl<'a> Content<'a> {
    fn hash(&self, hasher: &fast_hash::RandomState) -> u64 {
        match self {
            Self::Text(text) => hasher.hash_one(text),
            Self::History(history) => hasher.hash_one(history),
            Self::AnimEdit { text, .. } => hasher.hash_one(text),
        }
    }

    /// `code`: that of the work.
    fn into_text(self, code: &str) -> Result<Cow<'a, str>, String> {
        match self {
            Self::Text(text) => Ok(text),
            Self::History(history) => sonic_rs::to_string(history).map(Cow::Owned).map_err(|e| e.to_string()),
            Self::AnimEdit { behavior, id, text } => Ok(behavior.patch(code, id).unwrap_or(Cow::Borrowed(text))),
        }
    }
}

/// Lends each file that the work is to have in its cache directory to `f`.
pub(super) fn for_each_file(
    workspace: &Workspace,
    mut f: impl FnMut(Place<'_>, Content<'_>) -> Result<(), String>,
) -> Result<(), String> {
    let mut owned = |name, text| f(Place::top(name), Content::Text(Cow::Owned(text)));
    owned("info.ini", info_ini(&workspace.info))?;
    owned(WORKSPACE_FILE, to_json(&WorkspaceFile::of(workspace))?)?;
    if let Some(view) = &workspace.view {
        owned(VIEW_FILE, to_json(view)?)?;
    }
    if !workspace.resolutions.is_empty() {
        owned(RESOLUTIONS_FILE, sonic_rs::to_string(&workspace.resolutions).map_err(|e| e.to_string())?)?;
    }
    if !workspace.history.revisions.is_empty() {
        f(Place::top(HISTORY_FILE), Content::History(&workspace.history))?;
    }

    for behavior in &workspace.behaviors {
        for_each_file_of(behavior, &mut f)?;
    }
    Ok(())
}

fn for_each_file_of(
    behavior: &Behavior,
    f: &mut impl FnMut(Place<'_>, Content<'_>) -> Result<(), String>,
) -> Result<(), String> {
    let dir = &behavior.cache_name();
    let mut file = |name, text| f(Place { dir, name: Name::File(name) }, Content::Text(text));
    file("template.path", behavior.template_path.to_string_lossy())?;
    if let Some(name) = &behavior.pandora_file {
        file("pandora_file", Cow::Borrowed(name))?;
    }

    let mut object = |id, content| f(Place { dir, name: Name::Object(id) }, content);
    for (id, text) in &behavior.edits {
        let content = if behavior.is_anim_data() {
            Content::AnimEdit { behavior, id, text }
        } else {
            Content::Text(Cow::Borrowed(text))
        };
        object(id, content)?;
    }
    for (id, text) in &behavior.added {
        object(id, Content::Text(Cow::Borrowed(text)))?;
    }
    if let Some(doc) = &behavior.pandora_doc {
        object(PANDORA_DOC, Content::Text(Cow::Borrowed(doc)))?;
    }
    Ok(())
}

pub(super) fn to_json(value: &impl serde::Serialize) -> Result<String, String> {
    sonic_rs::to_string_pretty(value).map_err(|e| e.to_string())
}

/// What a cache directory holds, as of the last save or load. See [`Workspace::save`].
#[derive(Debug, Default)]
pub(super) struct SavedFiles {
    /// That of the work.
    pub(super) root: PathBuf,
    dirs: HashMap<Box<str>, SavedDir>,
    /// The number of the save.
    round: u32,
    hasher: fast_hash::RandomState,
}

/// The files of a [`Place::dir`], by their name or the id of their object.
#[derive(Debug, Default)]
struct SavedDir {
    files: HashMap<Box<str>, Saved>,
    objects: HashMap<Box<str>, Saved>,
}

#[derive(Debug, Clone, Copy)]
struct Saved {
    /// Of its [`Content`].
    hash: u64,
    /// The last save that had it. An older one: the file is no longer part of the work.
    round: u32,
}

impl SavedFiles {
    /// Of an empty cache directory.
    pub(super) fn new(root: PathBuf) -> Self {
        Self { root, ..Self::default() }
    }

    /// The file is there with this content. Returns whether it was not before.
    pub(super) fn note(&mut self, place: Place<'_>, content: &Content<'_>) -> bool {
        let now = Saved { hash: content.hash(&self.hasher), round: self.round };
        if !self.dirs.contains_key(place.dir) {
            self.dirs.insert(place.dir.into(), SavedDir::default());
        }
        let Some(dir) = self.dirs.get_mut(place.dir) else { return true };
        let (files, name) = match place.name {
            Name::File(name) => (&mut dir.files, name),
            Name::Object(id) => (&mut dir.objects, id),
        };

        if let Some(saved) = files.get_mut(name) {
            std::mem::replace(saved, now).hash != now.hash
        } else {
            files.insert(name.into(), now);
            true
        }
    }

    /// Writes the view alone, if it changed.
    pub(super) fn save_view(&mut self, json: String) -> Result<(), String> {
        self.save(Place::top(VIEW_FILE), Content::Text(Cow::Owned(json)), "")
    }

    /// Writes the file, if it changed. `code`: that of the work.
    fn save(&mut self, place: Place<'_>, content: Content<'_>, code: &str) -> Result<(), String> {
        if self.note(place, &content) { write(&place.path(&self.root), &content.into_text(code)?) } else { Ok(()) }
    }

    /// Writes what changed in `workspace`, and removes what is gone from it.
    pub(super) fn save_all(&mut self, workspace: &Workspace, code: &str) -> Result<(), String> {
        self.round = self.round.wrapping_add(1);
        for_each_file(workspace, |place, content| self.save(place, content, code))?;

        let Self { root, dirs, round, .. } = self;
        let is_gone = |saved: &Saved| saved.round != *round;
        for (dir, SavedDir { files, objects }) in &mut *dirs {
            for (name, _) in files.extract_if(|_, saved| is_gone(saved)) {
                remove(&Place { dir, name: Name::File(&name) }.path(root), root)?;
            }
            for (id, _) in objects.extract_if(|_, saved| is_gone(saved)) {
                remove(&Place { dir, name: Name::Object(&id) }.path(root), root)?;
            }
        }
        dirs.retain(|_, SavedDir { files, objects }| !(files.is_empty() && objects.is_empty()));
        Ok(())
    }
}

/// Removes a file of the cache directory `root`, and the directory of a behavior this leaves empty.
pub(super) fn remove(file: &Path, root: &Path) -> Result<(), String> {
    match std::fs::remove_file(file) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(format!("{}: {err}", file.display())),
    }
    if let Some(parent) = file.parent().filter(|parent| *parent != root) {
        let _not_empty = std::fs::remove_dir(parent);
    }
    Ok(())
}
