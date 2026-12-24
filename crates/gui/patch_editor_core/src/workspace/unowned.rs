//! Files in the directory of a mod that its work knows nothing of.
//!
//! The directory of the user patch is for the editor only, and every file in it is merged. But the
//! export removes only what the work wrote ([`Workspace::owned`]), so a file it does not know of
//! (e.g. written before the editor noted what it writes) would be merged forever, unseen:
//!
//! ```text
//! work                          user_patch/Nemesis_EngineExt/mod/upatch/meshes/.../1hm_behavior.bin
//! `#upatch$0` was deleted       `#2867.txt` -> `#upatch$0`   "the object `#upatch$0` does not exist"
//! ```
//!
//! So they are taken into the work when it is loaded: they are shown, their problems are found, and
//! deleting them there deletes the files.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::atomic::AtomicUsize,
};

use super::{Behavior, ExportFormat, Workspace, dirs_in, export::owned_key, files_in, locations::joined};

/// What [`Workspace::take_in_unowned`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct TakenIn {
    /// The objects now in the work. e.g. `1hm_behavior/#2867`
    pub objects: Vec<String>,
    /// The patch folders without a template, which stay as they are. e.g. `meshes/actors/x/behaviors/x.bin`
    pub skipped: Vec<String>,
}

/// The directory of the mod `code` of NemesisExt. e.g. `<root>/Nemesis_EngineExt/mod/upatch`
fn ext_dir(root: &Path, code: &str) -> PathBuf {
    joined(root, &[ExportFormat::NemesisExt.to_static_str(), "mod", code])
}

/// The patch files anywhere in `dir`, as [`Workspace::owned`] has them: relative to `root`.
fn patch_files(dir: &Path, root: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        stack.extend(dirs_in(&dir).into_iter().flatten());

        let files = files_in(&dir).into_iter().flatten();
        let patches = files.filter(|file| file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("txt")));
        found.extend(patches.filter_map(|file| file.strip_prefix(root).ok().map(owned_key)));
    }
    found
}

impl Workspace {
    /// Takes in the NemesisExt patches of `code` in the mod at `root` that this work neither wrote nor
    /// has. What the work has of an object stays. See the module docs.
    ///
    /// # Errors
    /// A patch could not be read.
    pub fn take_in_unowned(&mut self, root: &Path, code: &str, template_root: &Path) -> Result<TakenIn, String> {
        let dir = ext_dir(root, code);
        let mut unowned = patch_files(&dir, root);
        unowned.retain(|file| !self.owned.contains(file));
        if unowned.is_empty() {
            return Ok(TakenIn::default());
        }

        let mut taken = TakenIn::default();
        let mut on_disk = Self::default();
        on_disk.read_patch_dir(&dir, Some(root), template_root, &mut taken.skipped, &AtomicUsize::new(0))?;

        let opened = self.behaviors.len();
        for behavior in on_disk.behaviors {
            self.take_in_behavior(behavior, code, &mut taken.objects);
        }
        self.reload_refs_from(opened);

        // Read, so the next export replaces them. The files of a skipped folder are not.
        self.owned.extend(unowned.into_iter().filter(|file| on_disk.owned.contains(file)));
        Ok(taken)
    }

    /// Takes in the objects of `from`, but those the work wrote or has. The names go to `taken`.
    fn take_in_behavior(&mut self, mut from: Behavior, code: &str, taken: &mut Vec<String>) {
        let at = self.behaviors.iter().position(|own| own.meshes_path == from.meshes_path);

        let dir = from.patch_dir(code, true);
        let is_new = |id: &str| {
            let is_owned = self.owned.contains(&owned_key(&dir.join(from.patch_file(id))));
            let has = at.is_some_and(|at| {
                let own = &self.behaviors[at];
                own.edits.contains_key(id) || own.added.contains_key(id)
            });
            !is_owned && !has
        };
        let new: BTreeSet<String> =
            from.edits.keys().chain(from.added.keys()).filter(|id| is_new(id)).cloned().collect();
        if new.is_empty() {
            return;
        }

        taken.extend(new.iter().map(|id| format!("{}/{id}", from.name)));
        from.edits.retain(|id, _| new.contains(id));
        from.added.retain(|id, _| new.contains(id));
        match at {
            Some(at) => {
                self.behaviors[at].edits.append(&mut from.edits);
                self.behaviors[at].added.append(&mut from.added);
            }
            None => self.behaviors.push(from),
        }
    }

    /// The next export removes every NemesisExt patch file of `code` in the mod at `root` that the work
    /// does not write: "Delete all" leaves nothing to be merged.
    pub fn own_all(&mut self, root: &Path, code: &str) {
        self.owned.append(&mut patch_files(&ext_dir(root, code), root));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MESHES_PATH: &str = "meshes/actors/character/behaviors/1hm_behavior";
    const CODE: &str = "upatch";

    /// `object("#0100", "#0101")`: a modifier list whose `variableBindingSet` is `#0101`.
    fn object(id: &str, pointer: &str) -> String {
        format!(
            "\t\t<hkobject name=\"{id}\" class=\"hkbModifierList\" signature=\"0xa4180ca1\">\n\t\t\t<hkparam name=\"variableBindingSet\">{pointer}</hkparam>\n\t\t</hkobject>\n"
        )
    }

    struct Dirs {
        base: PathBuf,
        templates: PathBuf,
        root: PathBuf,
    }

    impl Dirs {
        fn new(name: &str) -> Self {
            let base = std::env::temp_dir().join(format!("d_merge_unowned_{name}_{}", std::process::id()));
            let (templates, root) = (base.join("templates"), base.join("user_patch"));
            let template = templates.join(format!("{MESHES_PATH}.xml"));
            std::fs::create_dir_all(template.parent().unwrap()).unwrap();
            let objects = [object("#0100", "null"), object("#0101", "null")].concat();
            std::fs::write(template, format!("<hkpackfile>\n{objects}</hkpackfile>\n")).unwrap();
            Self { base, templates, root }
        }

        fn patch(&self, id: &str) -> PathBuf {
            ext_dir(&self.root, CODE).join(format!("{MESHES_PATH}.bin/{id}.txt"))
        }

        /// The user patch as it was exported: `#0100` -> `#upatch$0`.
        fn exported(&self) -> Workspace {
            let mut work = Workspace::default();
            work.use_user_patch_format();
            let mut behavior = Behavior::open(&self.templates.join(format!("{MESHES_PATH}.xml"))).unwrap();
            behavior.set_text("#0100", &object("#0100", "#upatch$0"));
            behavior.added.insert("#upatch$0".to_owned(), object("#upatch$0", "null"));
            work.behaviors.push(behavior);
            work.export(&self.root, CODE).unwrap();
            work
        }
    }

    impl Drop for Dirs {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    /// The case of the module docs: seen again, and gone once it is deleted in the work.
    #[test]
    fn a_file_the_work_lost_comes_back_to_it() {
        let dirs = Dirs::new("lost");
        let mut work = dirs.exported();
        work.owned.retain(|file| !file.ends_with("#0100.txt"));
        work.behaviors.clear();
        work.export(&dirs.root, CODE).unwrap();
        assert!(dirs.patch("#0100").is_file(), "left behind");
        assert!(!dirs.patch("#upatch$0").is_file());

        let taken = work.take_in_unowned(&dirs.root, CODE, &dirs.templates).unwrap();
        assert_eq!(taken, TakenIn { objects: vec!["1hm_behavior/#0100".to_owned()], skipped: Vec::new() });
        assert!(work.behaviors[0].edits["#0100"].contains("#upatch$0"));
        let again = work.take_in_unowned(&dirs.root, CODE, &dirs.templates).unwrap();
        assert_eq!(again, TakenIn::default());

        work.behaviors.clear();
        work.export(&dirs.root, CODE).unwrap();
        assert!(!dirs.patch("#0100").exists());
    }

    #[test]
    fn what_the_work_has_or_wrote_stays() {
        let dirs = Dirs::new("kept");
        let mut work = dirs.exported();
        assert_eq!(work.take_in_unowned(&dirs.root, CODE, &dirs.templates).unwrap(), TakenIn::default());

        // Not noted as written, and edited since; the other was deleted since.
        work.owned.retain(|file| !file.ends_with("#0100.txt"));
        work.behaviors[0].set_text("#0100", &object("#0100", "#0101"));
        work.behaviors[0].added.clear();
        assert_eq!(work.take_in_unowned(&dirs.root, CODE, &dirs.templates).unwrap(), TakenIn::default());
        assert!(work.behaviors[0].edits["#0100"].contains("#0101"));
        assert!(work.behaviors[0].added.is_empty());
    }

    #[test]
    fn delete_all_leaves_no_patch() {
        let dirs = Dirs::new("all");
        let mut work = dirs.exported();
        let unknown = ext_dir(&dirs.root, CODE).join("meshes/no_template.bin/#0001.txt");
        std::fs::create_dir_all(unknown.parent().unwrap()).unwrap();
        std::fs::write(&unknown, "").unwrap();
        let taken = work.take_in_unowned(&dirs.root, CODE, &dirs.templates).unwrap();
        assert_eq!(taken.skipped, ["meshes/no_template.bin"]);

        work.behaviors.clear();
        work.own_all(&dirs.root, CODE);
        work.export(&dirs.root, CODE).unwrap();
        assert!(patch_files(&dirs.root, &dirs.root).is_empty());
    }
}
