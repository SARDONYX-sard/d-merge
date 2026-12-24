//! The mods that the user patch was made with, but that are off in the mod list now.
//!
//! The user patch keeps what was decided while those mods were on. It is not written again when the check
//! marks change, so it may use events that only those mods add: the merge fails then. This is told next to the
//! mod list as soon as a check mark is taken off, before anything is merged.
//!
//! ```text
//! info.ini of the user patch: deps=tudm,zcbe
//! mod list:                   [ ] tudm  [x] zcbe   -> `tudm` is off
//! ```

use std::{path::Path, time::SystemTime};

use gui_shared::{
    patch::user_patch_mod_dir,
    settings::pages::patch::{PatchSettings, mod_item::ModItem},
};
use mod_info::ModType;

/// `deps` of the user patch, read again only when its file or the output directory changes.
#[derive(Debug, Default)]
pub(crate) struct UserPatchDeps {
    output: String,
    /// When `info.ini` was written. `None`: there is none.
    written: Option<SystemTime>,
    /// Mod codes. e.g. `tudm`, `zcbe`
    codes: Vec<String>,
}

impl UserPatchDeps {
    /// Reads `deps` again if needed. Runs every frame, and only asks for the time of the file then.
    ///
    /// None if the user patch is not merged.
    pub(crate) fn refresh(&mut self, settings: &PatchSettings) {
        if !crate::run::uses_user_patch(settings) {
            *self = Self::default();
            return;
        }

        let output = settings.current_output_dir();
        let dir = user_patch_mod_dir(output);
        let written = dir.join("info.ini").metadata().and_then(|file| file.modified()).ok();
        if self.output == output && self.written == written {
            return;
        }
        *self = Self { output: output.to_owned(), written, codes: mod_info::read_deps(&dir) };
    }

    /// The mods that are off, or not in the list at all.
    pub(crate) fn off<'a>(&'a self, list: &'a [ModItem]) -> impl Iterator<Item = OffMod<'a>> {
        self.codes.iter().filter_map(|code| {
            let mut same = list.iter().filter(|item| is_of_code(item, code)).peekable();
            let name = same.peek().map(|item| item.name.as_str());
            // Manual mode can list a mod of one code twice: one that is on is enough.
            (!same.any(|item| item.enabled)).then_some(OffMod { code, name })
        })
    }
}

/// A mod that the user patch was made with, and that is not merged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OffMod<'a> {
    /// e.g. `tudm`
    pub(crate) code: &'a str,
    /// e.g. `The Ultimate Dodge Mod`. `None`: it is not in the list.
    pub(crate) name: Option<&'a str>,
}

/// e.g. the id `tudm` (VFS) or `D:/mods/a/Nemesis_Engine/mod/tudm` (manual) with `tudm` -> `true`
fn is_of_code(item: &ModItem, code: &str) -> bool {
    item.mod_type != ModType::Fnis
        && Path::new(&item.id).file_name().is_some_and(|name| name.eq_ignore_ascii_case(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, enabled: bool) -> ModItem {
        ModItem { id: id.to_owned(), name: format!("name of {id}"), enabled, ..ModItem::default() }
    }

    fn deps(codes: &[&str]) -> UserPatchDeps {
        UserPatchDeps { codes: codes.iter().map(|code| (*code).to_owned()).collect(), ..UserPatchDeps::default() }
    }

    #[test]
    fn a_mod_is_told_once_its_check_mark_is_off() {
        let deps = deps(&["tudm", "zcbe"]);
        let mut list = [item("TUDM", true), item("zcbe", true), item("other", false)];
        assert_eq!(deps.off(&list).count(), 0);

        list[0].enabled = false;
        let off: Vec<_> = deps.off(&list).collect();
        assert_eq!(off, [OffMod { code: "tudm", name: Some("name of TUDM") }]);
    }

    #[test]
    fn a_mod_that_is_not_in_the_list_is_off() {
        let fnis = ModItem { mod_type: ModType::Fnis, ..item("tudm", true) };
        assert_eq!(deps(&["tudm"]).off(&[fnis]).collect::<Vec<_>>(), [OffMod { code: "tudm", name: None }]);
    }

    #[test]
    fn one_of_two_mods_of_a_code_is_enough() {
        let list = [item("D:/mods/a/Nemesis_Engine/mod/tudm", false), item("D:/mods/b/Nemesis_Engine/mod/tudm", true)];
        assert_eq!(deps(&["tudm"]).off(&list).count(), 0);
    }

    #[test]
    fn deps_follow_the_file_and_the_switch() {
        let output = std::env::temp_dir().join(format!("d_merge_user_patch_deps_{}", std::process::id()));
        let mut settings = PatchSettings::default();
        *settings.current_output_dir_mut() = output.display().to_string();
        settings.behavior.apply_user_patch = true;
        let mut deps = UserPatchDeps::default();
        deps.refresh(&settings);
        assert!(deps.codes.is_empty(), "it was not written yet");

        let dir = user_patch_mod_dir(settings.current_output_dir());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("info.ini"), "name=a\nauthor=\nsite=\nauto=null\ndeps=tudm,zcbe>=1.0").unwrap();
        deps.refresh(&settings);
        assert_eq!(deps.codes, ["tudm", "zcbe"]);

        settings.behavior.apply_user_patch = false;
        deps.refresh(&settings);
        assert!(deps.codes.is_empty(), "it is not merged");
        std::fs::remove_dir_all(&output).unwrap();
    }
}
