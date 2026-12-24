//! `cargo xtask gen templates`: the archives of Skyrim SE -> `resource/assets/templates`, for tests and for running
//! d-merge from the repository: the behaviors (`.hkx`) and the animation data (`.bin`). The app does it for its users.
//! See [`game_templates`].
//!
//! To add a template, add its name to `crates/core/game_templates/src/names.rs` and run this.

use std::{
    borrow::Cow,
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::AtomicUsize,
};

use game_templates::Game;
use rayon::iter::ParallelIterator as _;

use crate::Result;

pub(crate) fn run(ws: &Path, args: &[String]) -> Result {
    let Options { check, data_dir } = Options::parse(args)?;
    let templates_dir = ws.join("resource/assets/templates");
    let data_dir = data_dir.map_or_else(installed_data_dir, Ok)?;
    println!("from {}", data_dir.display());
    let game = Game::open(&data_dir)?;

    let changed = changed_templates(&templates_dir, &game)?;
    for name in &changed {
        println!("changed: {name}");
    }
    let unlisted = unlisted_templates(&templates_dir)?;
    for name in &unlisted {
        println!("not in names.rs: {name}");
    }

    if !check {
        game_templates::make(&game, &changed, &templates_dir, &AtomicUsize::new(0))?;
    }
    println!("{} templates, {} changed, {} not listed", game_templates::COUNT, changed.len(), unlisted.len());

    if check && !(changed.is_empty() && unlisted.is_empty()) {
        return Err("the templates are not those of the game (update: `cargo xtask gen templates`)".into());
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
struct Options {
    /// Compares only.
    check: bool,
    /// e.g. `D:/Steam/steamapps/common/Skyrim Special Edition/Data`. `None`: the installed one.
    data_dir: Option<PathBuf>,
}

impl Options {
    fn parse(args: &[String]) -> Result<Self> {
        let mut options = Self { check: false, data_dir: None };
        for arg in args {
            match arg.as_str() {
                "--check" => options.check = true,
                flag if flag.starts_with('-') => return Err(format!("unknown option `{flag}`").into()),
                _ if options.data_dir.is_some() => return Err(format!("more than one directory: `{arg}`").into()),
                dir => options.data_dir = Some(PathBuf::from(dir)),
            }
        }
        Ok(options)
    }
}

fn installed_data_dir() -> Result<PathBuf> {
    skyrim_data_dir::get_skyrim_data_dir(skyrim_data_dir::Runtime::Se)
        .map_err(|e| format!("no installed Skyrim SE found, give its Data directory: {e}").into())
}

/// The header of a binary hkx: 8 bytes of magic, .., the size of a pointer at 16 (LE: 4, SE: 8).
fn is_hkx_of_se(bytes: &[u8]) -> bool {
    const MAGIC: [u8; 8] = [0x57, 0xE0, 0xE0, 0x57, 0x10, 0xC0, 0xC0, 0x10];
    bytes.starts_with(&MAGIC) && bytes.get(16) == Some(&8)
}

/// Those that are new, or differ from the file in `templates_dir`.
fn changed_templates(templates_dir: &Path, game: &Game) -> Result<Vec<&'static str>> {
    let mut changed = Vec::new();
    for name in game_templates::all_names().collect::<Vec<_>>() {
        let bytes = game.read(name)?;
        let is_right = |bytes: &[u8]| !name.ends_with(".hkx") || is_hkx_of_se(bytes);
        if !bytes.as_deref().is_some_and(is_right) {
            return Err(format!("{name}: no such file of Skyrim SE (is this the Data of LE?)").into());
        }

        let path = templates_dir.join(name);
        match fs::read(&path) {
            Ok(current) if Some(Cow::Borrowed(&*current)) == bytes => {}
            Ok(_) => changed.push(name),
            Err(e) if e.kind() == io::ErrorKind::NotFound => changed.push(name),
            Err(e) => return Err(format!("{}: {e}", path.display()).into()),
        }
    }
    Ok(changed)
}

/// The `.hkx` files in `templates_dir` that are not in the list. They are only reported, never removed.
fn unlisted_templates(templates_dir: &Path) -> Result<Vec<String>> {
    let names: BTreeSet<&str> = game_templates::NAMES.into_iter().collect();
    let mut unlisted = Vec::new();
    let mut dirs = vec![templates_dir.to_path_buf()];

    while let Some(dir) = dirs.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue, // no template yet
            Err(e) => return Err(format!("{}: {e}", dir.display()).into()),
        };
        for entry in entries {
            let path = entry?.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|extension| extension == "hkx") {
                let name = path.strip_prefix(templates_dir)?.to_string_lossy().replace('\\', "/").to_lowercase();
                if !names.contains(name.as_str()) {
                    unlisted.push(name);
                }
            }
        }
    }

    unlisted.sort_unstable();
    Ok(unlisted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options> {
        Options::parse(&args.iter().map(ToString::to_string).collect::<Vec<_>>())
    }

    #[test]
    fn options_come_in_any_order() {
        let expected = Options { check: true, data_dir: Some(PathBuf::from("Skyrim/Data")) };
        assert_eq!(parse(&["--check", "Skyrim/Data"]).unwrap(), expected);
        assert_eq!(parse(&["Skyrim/Data", "--check"]).unwrap(), expected);
        assert_eq!(parse(&[]).unwrap(), Options { check: false, data_dir: None });
    }

    #[test]
    fn a_mistyped_option_never_writes() {
        assert!(parse(&["--chek"]).is_err());
        assert!(parse(&["a", "b"]).is_err());
    }
}
