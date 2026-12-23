//! The hkx files of mods as templates, for behaviors that d-merge has no template of: e.g. those of a new creature.
//!
//! ```text
//! Nemesis_EngineExt/mod/abc/meshes/actors/wyvern/behaviors/wyvern.bin/#0029.txt   a patch, and no template
//! D:/MO2/mods/Wyvern/meshes/actors/wyvern/behaviors/wyvern.hkx                    -> this file is patched
//! ```
//! They are only held in memory while they are patched.
use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
};

use jwalk_glob::glob_dirs;

pub(crate) struct ModTemplates<'a> {
    /// The directories with `meshes`, sorted. Looked for when the first template is missing: most runs need none.
    data_dirs: LazyLock<Vec<PathBuf>, Box<dyn FnOnce() -> Vec<PathBuf> + Send + 'a>>,
    output_dir: &'a Path,
}

impl<'a> ModTemplates<'a> {
    /// `data_dir_glob`: `skyrim_data_dir_glob` of the config. e.g. `D:/MO2/mods/*`, or the `Data` of the game.
    pub(crate) fn new(data_dir_glob: Option<&'a str>, output_dir: &'a Path) -> Self {
        let data_dirs = move || {
            let mut dirs = data_dir_glob.map(glob_dirs).unwrap_or_default();
            dirs.sort_unstable();
            dirs
        };
        Self { data_dirs: LazyLock::new(Box::new(data_dirs)), output_dir }
    }

    /// The hkx file `name`, e.g. `meshes/actors/wyvern/behaviors/wyvern.hkx`. If more than one mod has it, the last
    /// directory wins.
    ///
    /// NOTE: Not what an earlier run wrote (`output_dir` can be one of the mods, or be seen through `Data` by the
    /// VFS of MO2): the patches would be applied twice.
    pub(crate) fn read(&self, name: &Path) -> Option<Vec<u8>> {
        let mut files = self.data_dirs.iter().rev().filter_map(|dir| std::fs::read(dir.join(name)).ok()).peekable();
        files.peek()?;

        let written = std::fs::read(self.output_dir.join(name)).ok();
        files.find(|bytes| written.as_ref() != Some(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_of_a_mod_is_read_but_not_the_output() {
        let root = std::env::temp_dir().join(format!("behavior_merge_mods_{}", std::process::id()));
        let name = Path::new("meshes/actors/wyvern/behaviors/wyvern.hkx");
        let write = |a_mod: &str, content: &str| {
            let path = root.join(a_mod).join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        };
        let glob = format!("{}/*", root.to_string_lossy().replace('\\', "/"));
        let output_dir = root.join("z_output");
        let read = || ModTemplates::new(Some(&glob), &output_dir).read(name);

        write("z_output", "patched");
        assert_eq!(read(), None);
        write("a", "of a");
        assert_eq!(read().as_deref(), Some(&b"of a"[..]));
        write("b", "of b");
        assert_eq!(read().as_deref(), Some(&b"of b"[..]));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
