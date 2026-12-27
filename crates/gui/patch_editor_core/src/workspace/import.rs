//! Reading a mod's patches into a work: only their blocks go on the templates.

use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicUsize,
};

use nemesis_diff::{View, apply_to_template, resolve};
use rayon::prelude::*;

use super::{
    ExportFormat, TemplateScope, Workspace,
    behavior::{ANIM_DATA, ANIM_SET, Behavior},
    dirs_in,
    export::owned_key,
    files_in,
    locations::{
        anim_template_path, code_dirs, code_of, file_name_of, file_stem, meshes_path_of_folder, mod_root_of,
        pandora_dir, patch_folders,
    },
    mod_info::{pandora_info, parse_info},
    read_dir, read_texts,
};

/// The files of an animation data directory, and their ids: `<dir>/DefaultMale~1/Idle~m$0.txt` ->
/// `DefaultMale~1/Idle~m$0.txt`
fn read_anim_files(dir: &Path) -> Result<impl Iterator<Item = (String, Result<String, String>)> + use<>, String> {
    let mut files = Vec::new();
    for project in dirs_in(dir)? {
        files.extend(files_in(&project)?);
    }

    let texts = read_texts(&files, &AtomicUsize::new(0));
    let id_of = |file: PathBuf| {
        let project = file.parent().map(file_name_of).unwrap_or_default();
        format!("{project}/{}", file_name_of(&file))
    };
    Ok(files.into_iter().map(id_of).zip(texts))
}

/// `<mod>/animationdatasinglefile/<project>/<file>.txt` -> the clip data "behavior" (or `None`).
/// Files are kept as they are; see [`Behavior::anim_data`].
pub(crate) fn import_anim_data(mod_dir: &Path, template_root: &Path) -> Result<Option<Behavior>, String> {
    let dir = mod_dir.join(ANIM_DATA);
    if !dir.is_dir() {
        return Ok(None);
    }
    let mut behavior = Behavior::open(&anim_template_path(template_root, ANIM_DATA))?;
    for (id, text) in read_anim_files(&dir)? {
        behavior.add_anim_file(id, text?);
    }
    Ok(Some(behavior))
}

/// `<mod>/animationsetdatasinglefile/<project>/<file>.txt` -> an anim set "behavior" (or `None`).
///
/// An edit of a set of the template is read as the edited set. Every other file (`tkuc$New.txt`,
/// `$header$.txt`, a project the template does not have) is kept as it is: the export replaces the
/// files read, so what is not kept would be lost.
pub(super) fn import_anim_set(
    mod_dir: &Path,
    template_root: &Path,
    skipped: &mut Vec<String>,
) -> Result<Option<Behavior>, String> {
    let dir = mod_dir.join(ANIM_SET);
    if !dir.is_dir() {
        return Ok(None);
    }
    let template = anim_template_path(template_root, ANIM_SET);
    if !template.is_file() {
        skipped.push(ANIM_SET.to_string());
        return Ok(None);
    }
    let mut behavior = Behavior::open(&template)?;
    for (wanted, patch) in read_anim_files(&dir)? {
        let patch = patch?;
        // Folder / file names are case-insensitive.
        let set = behavior.template.iter().find(|set| set.id.eq_ignore_ascii_case(&wanted));
        match set.map(|set| (set.id.to_owned(), apply_to_template(&patch, set.text))) {
            Some((id, text)) => behavior.set_text(&id, &text),
            None => behavior.add_anim_file(wanted, patch),
        }
    }
    Ok(Some(behavior))
}

/// The id of the object a patch file patches: the `name` of its first `<hkobject>`, which is what
/// Nemesis and d-merge go by, not the file's name. `None`: the file has none (e.g. animation data).
///
/// e.g. BFCO's `1hm_behavior/#3018.txt` patches `#3108`: its name has the digits swapped, but the
/// patch is right, and must be read as `#3108`'s, or its blocks would go on another object.
fn patched_id(patch: &str) -> Option<&str> {
    let head = patch.lines().find(|line| line.trim_start().starts_with("<hkobject"))?;
    let (_, rest) = head.split_once("name=\"")?;
    rest.split('"').next().filter(|id| id.starts_with('#'))
}

/// The id and the text of the object of `behavior` that `patch`, the contents of `file`, makes.
fn patched_object(behavior: &Behavior, file: &Path, patch: &str) -> (String, String) {
    let id = patched_id(patch).map_or_else(|| file_stem(file), str::to_owned);
    let text = match behavior.template_object(&id) {
        Some(template) => apply_to_template(patch, template.text),
        None => resolve(patch, View::Mod).into_owned(),
    };
    (id, text)
}

/// A patch folder of a mod whose template is there.
struct PatchFolder {
    path: PathBuf,
    /// To the mod's directory. e.g. `_1stperson/0_master`
    relative: String,
    /// e.g. `meshes/actors/character/_1stperson/behaviors/0_master.bin`
    meshes_path: String,
    template: PathBuf,
}

/// The patch folders in `mod_dir`. The ones without a template go to `skipped`.
fn known_folders(mod_dir: &Path, template_root: &Path, skipped: &mut Vec<String>) -> Vec<PatchFolder> {
    let mut folders = Vec::new();
    for path in patch_folders(mod_dir) {
        let relative = path.strip_prefix(mod_dir).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        let Some(meshes_path) = meshes_path_of_folder(&relative) else {
            skipped.push(relative);
            continue;
        };

        // `.hkx` (generated templates) or `.xml` (a template_dir of xml files).
        let mut template = template_root.join(&meshes_path);
        let is_there = ["hkx", "xml"].iter().any(|ext| {
            template.set_extension(ext);
            template.is_file()
        });
        if is_there {
            folders.push(PatchFolder { path, relative, meshes_path, template });
        } else {
            skipped.push(relative);
        }
    }
    folders
}

impl Workspace {
    /// Imports a mod. `selected` is its root (see [`mod_dir_of`]) or
    /// `.../Nemesis_Engine/mod/<code>` or `.../Nemesis_EngineExt/mod/<code>`.
    ///
    /// Each patch folder is resolved to a template xml under `template_root`:
    /// - `<name>/`, `_1stperson/<name>/`: by Nemesis' template table
    /// - `meshes/.../<x>.bin/` (NemesisExt): by that path (`.bin` -> `.xml`)
    ///
    /// Returns `(workspace, code, folders without a template)`.
    ///
    /// # Errors
    /// `selected` is not a mod, or a patch could not be read.
    pub fn import(selected: &Path, template_root: &Path) -> Result<(Self, String, Vec<String>), String> {
        Self::import_counted(selected, template_root, &AtomicUsize::new(0))
    }

    /// [`Self::import`], counting the patch files read in `done`: a big mod has thousands, and the
    /// editor shows how far it is (see `tool::job`).
    ///
    /// # Errors
    /// See [`Self::import`].
    pub fn import_counted(
        selected: &Path,
        template_root: &Path,
        done: &AtomicUsize,
    ) -> Result<(Self, String, Vec<String>), String> {
        let code = code_of(selected);
        let root = mod_root_of(selected);
        // A mod has its patches for templates Nemesis does not know in the other engine's directory.
        // Reading one of them would lose the other's at the next export to the same place.
        let dirs = root.as_ref().map_or_else(|| vec![selected.to_path_buf()], |root| code_dirs(root, &code));
        let pandora = root.as_ref().and_then(|root| pandora_dir(root, &code));
        let info = dirs.iter().find_map(|dir| std::fs::read_to_string(dir.join("info.ini")).ok());
        let info = info
            .map(|info| parse_info(&info))
            .or_else(|| pandora.as_deref().and_then(pandora_info))
            .unwrap_or_default();
        let mut workspace = Self { info, ..Self::default() };
        let mut skipped = Vec::new();
        for dir in &dirs {
            workspace.read_patch_dir(dir, root.as_deref(), template_root, &mut skipped, done)?;
        }
        if let Some(pandora) = &pandora {
            workspace.read_pandora_dir(pandora, template_root, &mut skipped)?;
        }
        // A mod of Nemesis only: its work shows only the templates Nemesis knows.
        workspace.scope = TemplateScope::of(&workspace);
        Ok((workspace, code, skipped))
    }

    /// Reads a `Nemesis_Engine/mod/<code>`-like directory into the work. `root`: the mod's root, what
    /// [`Self::owned`] is relative to.
    pub(super) fn read_patch_dir(
        &mut self,
        mod_dir: &Path,
        root: Option<&Path>,
        template_root: &Path,
        skipped: &mut Vec<String>,
        done: &AtomicUsize,
    ) -> Result<(), String> {
        let folders = known_folders(mod_dir, template_root, skipped);
        // Each one reads and indexes a whole template: at the same time, and then `open_behavior` finds them open.
        let _opened: Vec<_> = folders.par_iter().map(|folder| Behavior::open(&folder.template)).collect();

        for PatchFolder { path, relative, meshes_path, template } in folders {
            let at = self.open_behavior(&template, &meshes_path)?;
            let behavior = &mut self.behaviors[at];
            // A template Nemesis knows, patched in `Nemesis_EngineExt`: the mod is written as NemesisExt.
            if relative.to_ascii_lowercase().starts_with("meshes/") && behavior.nemesis.is_some() {
                self.export_format = ExportFormat::NemesisExt;
            }

            let files: Vec<_> = read_dir(&path)?.filter(|p| p.extension().is_some_and(|e| e == "txt")).collect();
            let to_object = |(file, patch): (&PathBuf, Result<String, String>)| {
                patch.map(|patch| patched_object(behavior, file, &patch))
            };
            let objects: Vec<_> = files.par_iter().zip(read_texts(&files, done)).map(to_object).collect();
            for (file, object) in files.iter().zip(objects) {
                let (id, text) = object?;
                if behavior.template_object(&id).is_some() {
                    behavior.set_text(&id, &text);
                } else {
                    behavior.added.insert(id, text);
                }
                self.owned.extend(root.and_then(|root| file.strip_prefix(root).ok()).map(owned_key));
            }
        }
        if !self.behaviors.iter().any(|behavior| behavior.anim_set)
            && let Some(anim_set) = import_anim_set(mod_dir, template_root, skipped)?
        {
            self.behaviors.push(anim_set);
            self.own_anim_files(&mod_dir.join(ANIM_SET), root);
        }
        if !self.behaviors.iter().any(|behavior| behavior.anim_data)
            && let Some(anim_data) = import_anim_data(mod_dir, template_root)?
        {
            self.behaviors.push(anim_data);
            self.own_anim_files(&mod_dir.join(ANIM_DATA), root);
        }
        Ok(())
    }

    /// The files read from an animation data directory: `<dir>/<project>/<file>`.
    fn own_anim_files(&mut self, dir: &Path, root: Option<&Path>) {
        let Some(root) = root else { return };
        let Ok(projects) = dirs_in(dir) else { return };
        for project in projects {
            let Ok(files) = files_in(&project) else { continue };
            self.owned.extend(files.filter_map(|file| file.strip_prefix(root).ok().map(owned_key)));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{super::read_text, *};

    /// The shipped templates of the repository.
    fn template_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../resource/assets/templates")
    }

    /// On all the mods in a folder (`PATCH_EDITOR_MODS`, e.g. MO2's `mods`): a behavior patch that
    /// d-merge's parser accepts as the mod has it is still accepted once read and written again.
    ///
    /// e.g., `Combat Gameplay Overhaul` deletes elements of `#0521` with blank lines. They were read as
    /// lines, and the written patch had a block adding blank lines, which the parser rejects.
    ///
    /// `PATCH_EDITOR_ONLY`: only the mods whose folder name contains it, with the patches that break
    /// printed whole.
    /// A file is read as the patch of the object it names, not of its file name.
    #[test]
    fn a_patch_is_of_the_object_it_names() {
        let patch = "		<hkobject name=\"#3108\" class=\"hkbClipTriggerArray\" signature=\"0x59c23a0f\">
";
        assert_eq!(patched_id(patch), Some("#3108"));
        assert_eq!(
            patched_id(
                "V3
1
"
            ),
            None,
            "animation data"
        );
    }

    #[test]
    #[ignore = "needs real mods"]
    fn a_patch_read_and_written_again_still_parses() {
        let mods = std::env::var("PATCH_EDITOR_MODS").unwrap();
        let only = std::env::var("PATCH_EDITOR_ONLY").ok();
        let (mut total, mut broken) = (0, 0);
        let mod_dirs = std::fs::read_dir(&mods).unwrap().flatten().map(|entry| entry.path());
        let mod_dirs = mod_dirs.filter(|dir| only.as_deref().is_none_or(|only| dir.to_string_lossy().contains(only)));
        for mod_dir in mod_dirs {
            let Ok(codes) = std::fs::read_dir(mod_dir.join("Nemesis_Engine").join("mod")) else { continue };
            for code_dir in codes.flatten().map(|entry| entry.path()).filter(|dir| dir.is_dir()) {
                let Ok((workspace, code, _)) = Workspace::import(&code_dir, &template_root()) else { continue };
                for behavior in workspace.behaviors.iter().filter(|behavior| !behavior.is_anim()) {
                    for id in behavior.edits.keys() {
                        // By the object it patches: e.g. BFCO's `#3018.txt` is `#3108`'s.
                        let files =
                            behavior.patch_folders_in(&code_dir).into_iter().filter_map(|dir| read_dir(&dir).ok());
                        let mut texts = files.flatten().filter_map(|path| read_text(&path).ok());
                        let Some(original) = texts.find(|text| patched_id(text) == Some(id.as_str())) else { continue };
                        if nemesis_diff::validate(&original).is_err() {
                            continue; // d-merge rejects it as well: not ours to fix.
                        }
                        total += 1;
                        let written = behavior.patch(&code, id).unwrap_or_default();
                        if let Err(err) = nemesis_diff::validate(&written) {
                            broken += 1;
                            let err = err.to_string();
                            let first = err.lines().next().unwrap_or_default();
                            println!("{} {}/{id}: {first}", code_dir.display(), behavior.name);
                            if only.is_some() {
                                println!("--- original\n{original}\n--- written\n{written}\n--- error\n{err}");
                            }
                        }
                    }
                }
            }
        }
        println!("{broken} of {total} patches broken by writing them again");
        assert_eq!(broken, 0);
    }
}
