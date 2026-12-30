//! The files that tests and `cargo xtask gen` read and write, and the only place that knows where they are.
//!
//! ```text
//! test_data/
//! ├── game/              git submodule
//! │   └── xml/templates/     behaviors and characters (.xml), and the animation data of the game (.txt)
//! └── local/             only on the computer of a developer: the one directory that git ignores
//!     ├── templates/         the templates of the game (.hkx, .bin): `cargo xtask gen templates`
//!     ├── mods/fnis/         mods with animations for FNIS, one directory each
//!     ├── mods/nemesis/      mods with patches for Nemesis, one directory each
//!     ├── fnis_output/       what the original FNIS wrote, to compare with. It cannot be made again from here
//!     ├── misc/              anything else to keep. Nothing reads it
//!     └── output/            what tests and xtask write. It can always be deleted
//! ```
//! Only as a dev-dependency, or of `xtask`: the app must not read these files.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// `test_data/<path>`, absolute: tests run in the directory of their crate, and the app in any.
macro_rules! path {
    ($path:literal) => {
        concat!(env!("CARGO_MANIFEST_DIR"), "/", $path)
    };
}

/// The templates of the game (`.hkx`, `.bin`). The settings of an app under development can point here too, so that there
/// is only one copy. See [`template`] for a file of it.
///
/// They are not there on CI, so a test that needs them is ignored: prefer [`XML_TEMPLATES`].
pub const TEMPLATES: &str = path!("local/templates");

/// Behaviors and characters as XML, with the object ids of hkxcmd: those of SOBA, of Nemesis Creature Behaviour
/// Compatibility, and what neither has of Pandora. See `readme.md` there. Only what tests read is there.
///
/// They are there on CI. See [`xml_template`] for a file of it.
pub const XML_TEMPLATES: &str = path!("game/xml/templates");

/// A glob of the mods for FNIS, as MO2's `mods/*`.
pub const FNIS_MODS_GLOB: &str = path!("local/mods/fnis/*");

/// See the crate docs. e.g. for `FNIS Flyer SE 7.0/Meshes`
pub const FNIS_MODS: &str = path!("local/mods/fnis");

pub const FNIS_OUTPUT: &str = path!("local/fnis_output");

/// To write a file there, use [`write_output`].
pub const OUTPUT: &str = path!("local/output");

/// A template of the game.
///
/// e.g. `meshes/actors/character/behaviors/0_master.hkx`
#[must_use]
pub fn template(name: &str) -> PathBuf {
    Path::new(TEMPLATES).join(name)
}

/// A template as XML, or the animation data of the game as text.
///
/// e.g. `meshes/actors/character/behaviors/0_master.xml`, `meshes/animationdatasinglefile.txt`
#[must_use]
pub fn xml_template(name: &str) -> PathBuf {
    Path::new(XML_TEMPLATES).join(name)
}

/// Writes a file to [`OUTPUT`], to look at after a test. e.g. `mods_info.log`
///
/// # Errors
/// It could not be written.
pub fn write_output(name: &str, contents: impl AsRef<[u8]>) -> io::Result<()> {
    fs::create_dir_all(OUTPUT)?;
    fs::write(Path::new(OUTPUT).join(name), contents)
}
