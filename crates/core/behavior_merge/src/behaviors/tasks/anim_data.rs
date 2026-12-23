//! What the patches of `animationdatasinglefile.txt` and `animationsetdatasinglefile.txt` have in common.

use std::path::{Path, PathBuf};

use array_patch::OutOfRange;
use fast_hash::{HashMap, RandomState};
use indexmap::IndexMap;
use rayon::{iter::Either, prelude::*};
use skyrim_anim_data::{Counts, Str};
use snafu::ResultExt as _;
use stdx::path::joined;

use crate::{
    Config, ParserMode,
    behaviors::tasks::hkx::generate::write_patched_json,
    errors::{Error, FailedIoSnafu},
};

/// A file of a mod.
#[derive(Debug)]
pub(crate) struct OwnedAnimPatch {
    pub path: PathBuf,
    pub text: String,
    pub priority: usize,
}

/// Parses the files of the mods: the lowest priority first, and always in the same order.
pub(super) fn parse_patches<'a, T: Send>(
    patches: &'a mut [OwnedAnimPatch],
    parse: impl Fn(&'a OwnedAnimPatch) -> Result<T, Error> + Sync,
) -> (Vec<T>, Vec<Error>) {
    patches.par_sort_unstable_by(|a, b| (a.priority, &a.path).cmp(&(b.priority, &b.path)));
    let patches: &'a [OwnedAnimPatch] = patches;
    patches.par_iter().partition_map(|patch| match parse(patch) {
        Ok(patch) => Either::Left(patch),
        Err(error) => Either::Right(error),
    })
}

/// One of the two files of the game.
///
/// The inner path is the key of its patches, as `TemplateKey` is that of a behavior. e.g.
/// `meshes/animationdatasinglefile.bin`
#[derive(Debug, Clone, Copy)]
pub(super) struct AnimFile<'c> {
    pub key: &'static str,
    pub config: &'c Config,
}

impl AnimFile<'_> {
    pub(super) const fn counts(self) -> Counts {
        match self.config.parser_mode {
            ParserMode::Strict => Counts::Exact,
            ParserMode::Lenient => Counts::Ignored,
        }
    }

    /// Did the user hide this file of a mod? See `HiddenPatches`.
    ///
    /// - `id`: a mod code, or the path up to it.
    /// - `file`: None if it only adds.
    pub(super) fn is_hidden(self, id: &str, target: &str, file: Option<&str>) -> bool {
        let code = id.rsplit(['/', '\\']).next().unwrap_or(id);
        let rules = self.config.hidden_patches.rules_of(code, self.key);
        file.is_some_and(|file| rules.is_some_and(|rules| rules.hides_file(target, file)))
    }

    pub(super) fn template_path(self) -> PathBuf {
        self.config.resource_dir.join(self.key).with_extension("txt")
    }

    /// Reads the file of the game.
    pub(super) fn read_template(self) -> Result<String, Error> {
        let path = self.template_path();
        std::fs::read_to_string(&path).context(FailedIoSnafu { path })
    }

    /// Writes the file for the game.
    pub(super) fn write(self, text: &str) -> Result<(), Error> {
        let path = self.config.output_dir.join(self.key).with_extension("txt");
        create_parent(&path)?;
        std::fs::write(&path, text).with_context(|_| FailedIoSnafu { path: path.clone() })?;
        #[cfg(feature = "tracing")]
        tracing::info!("Generated: {}", path.display());
        Ok(())
    }

    /// Writes what the mods change, if the user wants that.
    pub(super) fn write_debug_patches<T: serde::Serialize + core::fmt::Debug>(self, patches: &[T]) {
        if self.config.debug.output_patch_json && !patches.is_empty() {
            self.write_debug(&[".d_merge", ".debug", "patches", self.key], "patch.json", patches);
        }
    }

    /// Writes the patched data, if the user wants that.
    pub(super) fn write_debug_merged(self, merged: impl serde::Serialize + core::fmt::Debug) {
        if self.config.debug.output_merged_json {
            self.write_debug(&[".d_merge", ".debug", self.key], "json", merged);
        }
    }

    fn write_debug(self, path: &[&str], extension: &str, value: impl serde::Serialize + core::fmt::Debug) {
        let path = joined(&self.config.output_dir, path).with_extension(extension);
        if let Err(_error) = write_patched_json(&path, value) {
            #[cfg(feature = "tracing")]
            tracing::error!("{_error}");
        }
    }
}

/// Which mod made an edit, for the errors: edits only know its priority.
pub(super) type ModIds<'a> = HashMap<usize, &'a str>;

/// The errors of the edits of one thing.
///
/// `name`: e.g. `Jump~42`
pub(super) fn out_of_range(target: &str, name: &str, found: Vec<OutOfRange>, mods: &ModIds<'_>) -> Vec<Error> {
    let error = |source: OutOfRange| Error::AnimPatchOutOfRange {
        mod_id: mods.get(&source.priority).copied().unwrap_or_default().to_owned(),
        target: target.to_owned(),
        name: name.to_owned(),
        source,
    };
    found.into_iter().map(error).collect()
}

/// The entry that the file or folder `name` of a mod is for: Windows does not tell the case of these apart.
/// e.g. `fullcharacter.txt` is `FullCharacter.txt`
pub(super) fn find<V>(entries: &IndexMap<Str<'_>, V, RandomState>, name: &str) -> Option<usize> {
    let ignoring_case = || entries.keys().position(|key| key.eq_ignore_ascii_case(name));
    entries.get_index_of(name).or_else(ignoring_case)
}

/// The project of a mod's folder. A new one, if there is none.
pub(super) fn project_index<'a, V: Default>(
    projects: &mut IndexMap<Str<'a>, V, RandomState>,
    target: &'a str,
) -> usize {
    find(projects, target).unwrap_or_else(|| projects.insert_full(target.into(), V::default()).0)
}

fn create_parent(path: &Path) -> Result<(), Error> {
    path.parent().map_or(Ok(()), |parent| std::fs::create_dir_all(parent).context(FailedIoSnafu { path: parent }))
}
