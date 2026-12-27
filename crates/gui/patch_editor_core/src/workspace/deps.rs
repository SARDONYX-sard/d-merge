//! The mods a work depends on (`deps` of its `info.ini`), and whether the referenced ones are of the
//! versions it works with. See [`mod_info::deps`] for the syntax.
//!
//! ```text
//! References: [Flinching (flinch) ✖] [>=1.2.0] ⚠    <- `flinch` says `1.1.0`
//!                                     ^^^^^^^^ `Workspace::ref_req_mut`
//! export:     deps=flinch>=1.2.0                     <- `Workspace::deps`
//! ```
//!
//! A mod depends on all it references: its author chose them. The user patch references each mod of each conflict it
//! decided, and most of those only gave it a value, so it depends only on what it uses: see [`Workspace::unused_refs`].
//!
//! What does not meet a constraint is only told, in the editor and the user patch: nothing stops.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use ::mod_info::deps::{VersionCheck, check};
use gui_shared::patch::USER_PATCH_CODE;

use super::{
    Workspace,
    mod_info::{DepEntry, parse_info},
};
use crate::editor::used_names::mods_used;

/// The version the referenced mod at `dir` (its patch directory) says, in its `info.ini`. Empty: it
/// says none (a mod of Nemesis, of Pandora), or it can't be read.
///
/// e.g. `D:/mods/a/Nemesis_EngineExt/mod/amco` -> `1.2.0`
pub(super) fn ref_version(dir: &Path) -> String {
    let ini = std::fs::read_to_string(dir.join("info.ini")).unwrap_or_default();
    parse_info(&ini).version
}

/// The mod code of a referenced mod, its patch directory's name. e.g. `D:/mods/a/Nemesis_Engine/mod/amco` -> `amco`
fn code_of_ref(dir: &str) -> Option<&str> {
    Path::new(dir).file_name()?.to_str()
}

impl Workspace {
    /// Is the referenced mod `at` of [`Self::ref_mods`] to go by itself? `unused`: [`Self::unused_refs`].
    ///
    /// Not one picked or given versions by hand, which may be used later.
    pub fn is_ref_going(&self, at: usize, unused: &BTreeSet<impl std::borrow::Borrow<str> + Ord>) -> bool {
        let Some(code) = self.ref_mods.get(at).and_then(|dir| code_of_ref(dir)) else { return false };
        let has_req =
            self.info.deps.iter().any(|dep| dep.code.eq_ignore_ascii_case(code) && !dep.req.trim().is_empty());
        !self.keep_unused_refs && unused.contains(code) && !self.pinned_refs.contains(code) && !has_req
    }

    /// Removes the references nothing uses, see [`Self::is_ref_going`]. Returns whether there were any.
    ///
    /// The behaviors still have what was read of them: reading all the others again would take long.
    pub fn remove_unused_refs(&mut self) -> bool {
        let going: Vec<String> = {
            let unused = self.unused_refs();
            let going = (0..self.ref_mods.len()).filter(|&at| self.is_ref_going(at, &unused));
            going.map(|at| self.ref_mods[at].clone()).collect()
        };
        for dir in &going {
            let Some(at) = self.ref_mods.iter().position(|known| known == dir) else { continue };
            self.ref_mods.remove(at);
            if at < self.ref_versions.len() {
                self.ref_versions.remove(at);
            }
            if let Some(code) = code_of_ref(dir) {
                self.info.deps.retain(|dep| !dep.code.eq_ignore_ascii_case(code));
            }
        }
        !going.is_empty()
    }

    /// The reference at `dir` was picked by hand: it stays though nothing uses it yet.
    pub fn pin_ref(&mut self, dir: &Path) {
        self.pinned_refs.extend(dir.to_str().and_then(code_of_ref).map(str::to_owned));
    }

    /// What `deps` says, each mod once by its code: what it said when it was read, and the mods it
    /// refers to, with the versions of them it works with (empty: any). `own_code`, this mod, is left
    /// out.
    ///
    /// e.g. read `bfco`, references `amco` (set to `>=1.2.0`) -> `[(amco, >=1.2.0), (bfco, "")]`
    pub(super) fn deps(&self, own_code: &str) -> Vec<(&str, &str)> {
        let mut deps: BTreeMap<&str, &str> = BTreeMap::new();
        for dep in &self.info.deps {
            deps.insert(&dep.code, dep.req.trim());
        }
        for code in self.ref_codes() {
            deps.entry(code).or_default();
        }
        deps.remove(own_code);

        if own_code.eq_ignore_ascii_case(USER_PATCH_CODE) {
            // One with versions was asked for by hand.
            let unused = self.unused_refs();
            deps.retain(|code, req| !req.is_empty() || !unused.contains(code));
        }
        deps.into_iter().collect()
    }

    /// The codes of the referenced mods that no edit uses: without them, all is merged as well.
    ///
    /// One whose directory is gone is not among them: what it added, and so what is used of it, is not known.
    ///
    /// Reads every edit: not for every frame.
    pub fn unused_refs(&self) -> BTreeSet<&str> {
        let used: BTreeSet<&str> = self.behaviors.iter().flat_map(mods_used).collect();
        let is_used = |code: &str| used.iter().any(|used| used.eq_ignore_ascii_case(code));
        let there = self.ref_mods.iter().filter(|dir| Path::new(dir).is_dir());
        there.filter_map(|dir| code_of_ref(dir)).filter(|code| !is_used(code)).collect()
    }

    /// The mod codes of [`Self::ref_mods`]. e.g. `amco`, `bfco`
    pub fn ref_codes(&self) -> impl Iterator<Item = &str> {
        self.ref_mods.iter().filter_map(|dir| code_of_ref(dir))
    }

    /// The versions of the referenced mod `at` of [`Self::ref_mods`] this one works with, to be
    /// edited. Empty: any.
    ///
    /// e.g. `>=1.2.0`
    pub fn ref_req_mut(&mut self, at: usize) -> Option<&mut String> {
        let code = code_of_ref(self.ref_mods.get(at)?)?;
        let known = self.info.deps.iter().position(|dep| dep.code.eq_ignore_ascii_case(code));
        let index = known.unwrap_or_else(|| {
            self.info.deps.push(DepEntry { code: code.to_owned(), req: String::new() });
            self.info.deps.len().saturating_sub(1)
        });
        Some(&mut self.info.deps[index].req)
    }

    /// Is the referenced mod `at` of [`Self::ref_mods`] of the versions this one works with? With
    /// what it says it is. `None`: any version works.
    ///
    /// e.g. `>=1.2.0` and `amco` says `1.1.0` -> `(Unmet, "1.1.0")`
    pub fn ref_check(&self, at: usize) -> Option<(VersionCheck, &str)> {
        let code = code_of_ref(self.ref_mods.get(at)?)?;
        let dep = self.info.deps.iter().find(|dep| dep.code.eq_ignore_ascii_case(code))?;
        if dep.req.trim().is_empty() {
            return None;
        }
        let version = self.ref_versions.get(at).map_or("", String::as_str);
        Some((check(&dep.req, version), version))
    }

    /// No longer depends on the referenced mod `at` of [`Self::ref_mods`]: it is not read, nor in
    /// `deps`.
    pub fn remove_ref(&mut self, at: usize) {
        if at >= self.ref_mods.len() {
            return;
        }
        let dir = self.ref_mods.remove(at);
        if let Some(code) = code_of_ref(&dir) {
            self.pinned_refs.remove(code);
            self.info.deps.retain(|dep| !dep.code.eq_ignore_ascii_case(code));
        }
        self.reload_refs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work_with_refs(dirs: &[&str]) -> Workspace {
        Workspace {
            ref_mods: dirs.iter().map(|dir| (*dir).to_owned()).collect(),
            ref_versions: vec![String::new(); dirs.len()],
            ..Workspace::default()
        }
    }

    #[test]
    fn a_referenced_mod_is_checked_once_a_version_is_asked() {
        let mut workspace = work_with_refs(&["D:/mods/a/Nemesis_EngineExt/mod/amco"]);
        workspace.ref_versions[0] = "1.1".to_owned();
        assert_eq!(workspace.ref_check(0), None, "any version");

        *workspace.ref_req_mut(0).unwrap() = ">=1.2.0".to_owned();
        assert_eq!(workspace.ref_check(0), Some((VersionCheck::Unmet, "1.1")));
        workspace.ref_versions[0] = "1.2".to_owned();
        assert_eq!(workspace.ref_check(0), Some((VersionCheck::Met, "1.2")));
        workspace.ref_versions[0].clear();
        assert_eq!(workspace.ref_check(0), Some((VersionCheck::NoVersion, "")));
        assert_eq!(workspace.ref_check(1), None, "no such reference");
    }

    #[test]
    fn deps_has_each_mod_once_with_its_versions() {
        let mut workspace = work_with_refs(&["D:/mods/a/Nemesis_Engine/mod/amco", "D:/mods/m/Nemesis_Engine/mod/mine"]);
        workspace.info.deps = vec![DepEntry { code: "bfco".into(), req: String::new() }];
        *workspace.ref_req_mut(0).unwrap() = " >=1.2.0 ".to_owned();

        let expected = [("amco", ">=1.2.0"), ("bfco", "")];
        assert_eq!(workspace.deps("mine"), expected);

        workspace.remove_ref(0);
        assert_eq!(workspace.deps("mine"), expected[1..], "removed: no longer a dependency");
    }

    /// The user patch took a value of `amco` and an object of `bfco`, and `colis` was given versions by hand.
    #[test]
    fn the_user_patch_depends_on_what_it_uses() {
        let root = std::env::temp_dir().join(format!("d_merge_used_refs_{}", std::process::id()));
        let dirs = ["amco", "BFCO", "colis", "gone"].map(|code| root.join(code).display().to_string());
        for dir in &dirs[..3] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let mut workspace = work_with_refs(&dirs.each_ref().map(String::as_str));
        *workspace.ref_req_mut(2).unwrap() = ">=1".to_owned();
        let clips = Path::new("meshes").join(format!("{}.bin", crate::workspace::ANIM_DATA));
        let mut behavior = crate::workspace::Behavior::open(&clips).unwrap();
        behavior.added.insert("Male~1/Idle~upatch$0.txt".to_owned(), "Idle\nbfco$3\n1.5\n".to_owned());
        workspace.behaviors.push(behavior);

        assert_eq!(workspace.unused_refs(), BTreeSet::from(["amco", "colis"]));
        assert_eq!(workspace.deps(USER_PATCH_CODE), [("BFCO", ""), ("colis", ">=1"), ("gone", "")]);
        assert_eq!(workspace.deps("mine").len(), 4, "a mod depends on all of them");

        workspace.pin_ref(Path::new(&dirs[0]));
        assert!(!workspace.remove_unused_refs(), "picked, used, given versions, not known");
        workspace.pinned_refs.clear();
        workspace.keep_unused_refs = true;
        assert!(!workspace.remove_unused_refs());
        workspace.keep_unused_refs = false;
        assert!(workspace.remove_unused_refs());
        assert_eq!(workspace.ref_mods, dirs[1..]);

        workspace.behaviors.clear();
        assert_eq!(workspace.deps(USER_PATCH_CODE), [("colis", ">=1"), ("gone", "")], "taken back");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_referenced_mod_says_its_version_in_its_info() {
        let dir = std::env::temp_dir().join(format!("d_merge_ref_version_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(ref_version(&dir), "", "no info.ini");
        std::fs::write(dir.join("info.ini"), "name=a\nversion=1.2.0\n").unwrap();
        assert_eq!(ref_version(&dir), "1.2.0");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
