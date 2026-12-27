//! The behaviors of the game, which patches are applied to, from the archives (`.bsa`) of the user's Skyrim.
//!
//! They are files of Bethesda, so d-merge does not come with them: it makes the templates once, with
//! [`make`].
//!
//! ```text
//! <Skyrim>/Data/Skyrim - Animations.bsa ─┐
//! <Skyrim>/Data/Update.bsa ..           ─┴─> <template_dir>/meshes/actors/character/behaviors/0_master.hkx ..
//!                                            <template_dir>/meshes/animationdatasinglefile.bin ..
//! ```
//! The behaviors are copied as they are, and the two texts of animation data are packed: see
//! [`skyrim_anim_data::packed`].
//!
//! Any edition will do. SE has all of them in one archive, and LE those of the DLC in their own. The numbers in
//! them differ a little, but their objects have the same ids (e.g. `#0106`), which is what patches need. An LE without
//! the DLC lacks some: see [`needs_dlc`].
//!
//! Enderal comes with the same `Skyrim - Animations.bsa`; that of LE lacks the DLC. What it adds is in its
//! `E - Meshes.bsa`, which is not read: those behaviors are output of FNIS, so they are no base for patches. Their
//! source is a FNIS mod in its `Data` (`animations/enderal/fnis_enderal_list.txt`), to be enabled like any other.

mod names;

use std::{
    borrow::Cow,
    fs,
    io::{self, Read as _},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use bsa::Archive;
use rayon::prelude::*;
use skyrim_anim_data::packed::{self, PackError, pack_anim_data, pack_anim_set};
use snafu::{ResultExt as _, Snafu, ensure};

pub use crate::names::NAMES;

/// The archives of the game with behaviors, in the order in which it loads them: a later one wins.
const ARCHIVES: [&str; 5] =
    ["Skyrim - Animations.bsa", "Update.bsa", "Dawnguard.bsa", "HearthFires.bsa", "Dragonborn.bsa"];

/// The animation data. The game has each as a text. e.g. `meshes/animationdatasinglefile.txt`
const ANIM_DATA_PATH: &str = "meshes/animationdatasinglefile.bin";
const ANIM_SET_PATH: &str = "meshes/animationsetdatasinglefile.bin";

/// How many templates there are: [`NAMES`] and the animation data.
pub const COUNT: usize = NAMES.len() + 2;

/// The names of all templates: [`NAMES`] and the animation data.
#[must_use]
pub fn all_names() -> impl IndexedParallelIterator<Item = &'static str> {
    NAMES.into_par_iter().chain([ANIM_DATA_PATH, ANIM_SET_PATH])
}

#[derive(Debug, Snafu)]
pub enum Error {
    #[snafu(display("This is not the `Data` directory of Skyrim (it has no `{}`): {}", ARCHIVES[0], dir.display()))]
    NotSkyrim { dir: PathBuf },

    #[snafu(display("{source}"))]
    Archive { source: bsa::Error },

    #[snafu(display("{name}: {source}"))]
    Anim { name: &'static str, source: PackError },

    #[snafu(display("These are not in the game: {}", names.join(", ")))]
    Missing { names: Vec<&'static str> },

    #[snafu(display("{}: {source}", path.display()))]
    Write { path: PathBuf, source: io::Error },
}

/// Behaviors of Skyrim itself that the DLC changed. In an LE without them, their objects have other ids, so patches
/// would change the wrong ones.
const CHANGED_BY_DLC: [&str; 3] = [
    "meshes/actors/draugr/behaviors/draugrbehavior.hkx",
    "meshes/actors/falmer/behaviors/falmerbehavior.hkx",
    "meshes/actors/falmer/characters/falmer.hkx",
];

/// A file that only the DLC have.
const ONLY_IN_DLC: &str = "meshes/actors/dlc01/chaurusflyer/chaurusflyer.hkx";

/// Is the template only in a game with the DLC? e.g. `meshes/actors/dlc02/netch/netchproject.hkx`
///
/// A game can be without them: an LE, or its Enderal, which does not use their creatures.
#[must_use]
pub fn needs_dlc(name: &str) -> bool {
    ["/dlc01/", "/dlc02/", "/vampirelord/"].iter().any(|dir| name.contains(dir)) || CHANGED_BY_DLC.contains(&name)
}

/// Is it the `Data` directory of a Skyrim?
#[must_use]
pub fn is_data_dir(dir: &Path) -> bool {
    dir.join(ARCHIVES[0]).is_file()
}

/// The archives of a Skyrim.
#[derive(Debug)]
pub struct Game {
    /// The one that wins comes first.
    archives: Vec<Archive>,
}

impl Game {
    /// `dir`: its `Data` directory, or the one that has it. e.g. `D:/Steam/steamapps/common/Skyrim/Data`
    ///
    /// # Errors
    /// There is no Skyrim, or one of its archives cannot be read.
    pub fn open(dir: &Path) -> Result<Self, Error> {
        let in_it = dir.join("Data");
        let data = if is_data_dir(&in_it) { &in_it } else { dir };
        ensure!(is_data_dir(data), NotSkyrimSnafu { dir });

        // NOTE: Not the loose files, nor the archives of mods: those are what mods made of the behaviors.
        let paths = ARCHIVES.iter().rev().map(|name| data.join(name)).filter(|path| path.is_file());
        let archives = paths.map(Archive::open).collect::<Result<_, _>>().context(ArchiveSnafu)?;
        Ok(Self { archives })
    }

    /// The content of a template. None if the game does not have it, or not the version that patches are made for.
    ///
    /// # Errors
    /// The archive is damaged, or the animation data in it.
    pub fn read(&self, name: &'static str) -> Result<Option<Cow<'_, [u8]>>, Error> {
        if CHANGED_BY_DLC.contains(&name) && self.find(ONLY_IN_DLC)?.is_none() {
            return Ok(None);
        }

        let pack = match name {
            ANIM_DATA_PATH => pack_anim_data,
            ANIM_SET_PATH => pack_anim_set,
            _ => return self.find(name),
        };
        let text = self.find(&name.replace(".bin", ".txt"))?;
        let packed = text.map(|text| pack(&String::from_utf8_lossy(&text)).context(AnimSnafu { name }));
        Ok(packed.transpose()?.map(Cow::Owned))
    }

    /// From the first archive that has it.
    fn find(&self, name: &str) -> Result<Option<Cow<'_, [u8]>>, Error> {
        let mut contents = self.archives.iter().map(|archive| archive.read(name).context(ArchiveSnafu));
        contents.find_map(Result::transpose).transpose()
    }
}

/// The templates that are not in `template_dir`.
///
/// - A user can have an `.xml` in place of one: that one is not missing.
/// - Animation data of another format is missing. d-merge came with its own until 3.0.0-alpha.2, in another format
///   but with the same names: they are still there if a later version was extracted over it.
#[must_use]
pub fn missing(template_dir: &Path) -> Vec<&'static str> {
    let is_there = |name: &str| match name {
        ANIM_DATA_PATH | ANIM_SET_PATH => is_packed(&template_dir.join(name)),
        _ => template_dir.join(name).is_file() || is_xml_of_user(template_dir, name),
    };
    all_names().filter(|name| !is_there(name)).collect()
}

/// Is it animation data of this version? Reads only its first bytes, as this is asked at each start.
fn is_packed(path: &Path) -> bool {
    let mut start = [0; packed::MAGIC.len()];
    fs::File::open(path).and_then(|mut file| file.read_exact(&mut start)).is_ok_and(|()| start == *packed::MAGIC)
}

/// The templates that can be made again: all but those that the user has an `.xml` in place of, which a new `.hkx`
/// would hide.
#[must_use]
pub fn remakable(template_dir: &Path) -> Vec<&'static str> {
    let is_made = |name: &str| template_dir.join(name).is_file();
    all_names().filter(|name| is_made(name) || !is_xml_of_user(template_dir, name)).collect()
}

/// e.g. `meshes/actors/cow/a.hkx` -> is there a `<template_dir>/meshes/actors/cow/a.xml`?
fn is_xml_of_user(template_dir: &Path, name: &str) -> bool {
    template_dir.join(name).with_extension("xml").is_file()
}

/// Writes the templates `names` to `template_dir`. `done` counts them. Those [of the DLC](needs_dlc) are left out if
/// the game does not have them.
///
/// # Errors
/// The game does not have one of the others (then nothing is written), or one cannot be written.
pub fn make(game: &Game, names: &[&'static str], template_dir: &Path, done: &AtomicUsize) -> Result<(), Error> {
    let contents: Vec<_> = names.par_iter().map(|name| game.read(name)).collect::<Result<_, _>>()?;

    let is_missing = |(name, content): &(&&str, &Option<_>)| content.is_none() && !needs_dlc(name);
    let missing: Vec<_> = names.iter().zip(&contents).filter(is_missing).map(|(name, _)| *name).collect();
    ensure!(missing.is_empty(), MissingSnafu { names: missing });

    names.par_iter().zip(contents).try_for_each(|(name, content)| {
        let Some(content) = content else { return Ok(()) };
        write(&template_dir.join(name), &content)?;
        done.fetch_add(1, Ordering::Relaxed);
        Ok(())
    })
}

/// The file is there only once it is whole: if d-merge is closed now, the next start makes the rest.
fn write(path: &Path, content: &[u8]) -> Result<(), Error> {
    let unfinished = path.with_extension("tmp");
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&unfinished, content))
        .and_then(|()| fs::rename(&unfinished, path))
        .context(WriteSnafu { path })
}

#[cfg(test)]
mod tests {
    use bsa::{Format, PackFile, pack};

    use super::*;

    #[test]
    fn the_names_are_as_archives_have_them() {
        assert!(NAMES.iter().all(|name| bsa::normalize(name) == *name && name.ends_with(".hkx")));
        assert!(NAMES.is_sorted_by(|a, b| a < b), "sorted, and each once");
    }

    const COW: &str = "meshes/actors/cow/a.hkx";
    const HARE: &str = "meshes/actors/hare/a.hkx";
    const NETCH: &str = "meshes/actors/dlc02/netch/netchproject.hkx";

    /// A directory that is removed at the end.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("d_merge_game_{name}_{}", std::process::id()));
            fs::create_dir_all(dir.join("Data")).unwrap();
            Self(dir)
        }

        /// `files`: name and content.
        fn archive(&self, name: &str, files: &[(&str, &str)]) {
            let files: Vec<_> = files
                .iter()
                .enumerate()
                .map(|(at, (name, content))| {
                    let path = self.0.join(at.to_string());
                    fs::write(&path, content).unwrap();
                    PackFile { name: (*name).to_owned(), path }
                })
                .collect();
            pack(&files, &self.0.join("Data").join(name), Format::SkyrimLe, true, |_| {}).unwrap();
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_archive_loaded_last_wins() {
        let dir = TempDir::new("order");
        dir.archive("Skyrim - Animations.bsa", &[(COW, "old"), (HARE, "hare")]);
        dir.archive("Update.bsa", &[(COW, "new")]);
        dir.archive("A mod.bsa", &[(COW, "of a mod")]);

        // The directory of the game will do too.
        for data in [dir.0.clone(), dir.0.join("Data")] {
            let game = Game::open(&data).unwrap();
            assert_eq!(game.read(COW).unwrap().as_deref(), Some(&b"new"[..]));
            assert_eq!(game.read(HARE).unwrap().as_deref(), Some(&b"hare"[..]));
            assert!(game.read("meshes/none.hkx").unwrap().is_none());
        }
    }

    #[test]
    fn all_are_made_or_none() {
        let dir = TempDir::new("make");
        dir.archive("Skyrim - Animations.bsa", &[(COW, "cow")]);
        let (game, templates, done) = (Game::open(&dir.0).unwrap(), dir.0.join("templates"), AtomicUsize::new(0));

        let error = make(&game, &[COW, HARE], &templates, &done).unwrap_err();
        assert!(matches!(error, Error::Missing { names } if names == [HARE]));
        assert!(!templates.exists());

        make(&game, &[COW, NETCH], &templates, &done).unwrap();
        assert_eq!(fs::read(templates.join(COW)).unwrap(), b"cow");
        assert!(!templates.join(NETCH).exists(), "a game without the DLC");
        assert_eq!(done.into_inner(), 1);
    }

    #[test]
    fn a_behavior_that_the_dlc_changed_is_not_taken_from_a_game_without_them() {
        let [draugr, ..] = CHANGED_BY_DLC;
        let dir = TempDir::new("dlc");
        dir.archive("Skyrim - Animations.bsa", &[(draugr, "old")]);
        assert!(Game::open(&dir.0).unwrap().read(draugr).unwrap().is_none());

        dir.archive("Dawnguard.bsa", &[(draugr, "new"), (ONLY_IN_DLC, "")]);
        assert_eq!(Game::open(&dir.0).unwrap().read(draugr).unwrap().as_deref(), Some(&b"new"[..]));
    }

    #[test]
    fn the_animation_data_is_packed() {
        let dir = TempDir::new("anim_data");
        let text = "1\r\nA.txt\r\n3\r\n1\r\n0\r\n0\r\n";
        dir.archive("Skyrim - Animations.bsa", &[("meshes/animationdatasinglefile.txt", text)]);
        assert!(missing(&dir.0).contains(&ANIM_DATA_PATH));

        make(&Game::open(&dir.0).unwrap(), &[ANIM_DATA_PATH], &dir.0, &AtomicUsize::new(0)).unwrap();
        assert_eq!(fs::read(dir.0.join(ANIM_DATA_PATH)).unwrap(), pack_anim_data(text).unwrap());
        assert!(!missing(&dir.0).contains(&ANIM_DATA_PATH));
    }

    /// The start of the files that 3.0.0-alpha.2 came with.
    #[test]
    fn the_animation_data_of_an_old_version_is_made_again() {
        let dir = TempDir::new("old_anim_data");
        let text = "1\r\nA.txt\r\n3\r\n1\r\n0\r\n0\r\n";
        dir.archive("Skyrim - Animations.bsa", &[("meshes/animationdatasinglefile.txt", text)]);
        fs::create_dir_all(dir.0.join("meshes")).unwrap();
        fs::write(dir.0.join(ANIM_DATA_PATH), b"\xde\x01\xad\xb0ChickenProject~1").unwrap();
        fs::write(dir.0.join(ANIM_SET_PATH), b"\x91\xde\x001\xd9!ChickenProjectData~").unwrap();
        let old = missing(&dir.0);
        assert!(old.contains(&ANIM_DATA_PATH) && old.contains(&ANIM_SET_PATH));

        make(&Game::open(&dir.0).unwrap(), &[ANIM_DATA_PATH], &dir.0, &AtomicUsize::new(0)).unwrap();
        assert!(!missing(&dir.0).contains(&ANIM_DATA_PATH));
    }

    #[test]
    fn an_xml_of_the_user_is_not_missing() {
        let dir = TempDir::new("missing");
        let name = NAMES[0];
        assert!(missing(&dir.0).contains(&name));
        let xml = dir.0.join(name).with_extension("xml");
        fs::create_dir_all(xml.parent().unwrap()).unwrap();
        fs::write(xml, "").unwrap();
        assert!(!missing(&dir.0).contains(&name));
        assert!(!remakable(&dir.0).contains(&name), "the .hkx would hide it");
        assert!(remakable(&dir.0).contains(&NAMES[1]));
    }
}
