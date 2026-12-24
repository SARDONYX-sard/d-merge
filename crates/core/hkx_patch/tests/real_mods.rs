//! Reads every Nemesis patch of real mods.
//!
//! ```text
//! $env:NEMESIS_PATCHES = "D:/mods"; cargo test -p hkx_patch --test real_mods -- --ignored --nocapture
//! ```
#![expect(clippy::unwrap_used, clippy::print_stdout, reason = "a test")]
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The files `Nemesis_Engine/mod/<mod>/**/#*.txt` in `dir`.
fn patches(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            patches(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "txt")
            && path.file_name().is_some_and(|name| name.to_string_lossy().starts_with('#'))
        {
            found.push(path);
        }
    }
}

#[test]
#[ignore = "needs mods: see the module docs"]
fn every_patch_can_be_read() {
    let mods = std::env::var("NEMESIS_PATCHES").unwrap();
    let mut found = Vec::new();
    for entry in fs::read_dir(mods).unwrap().flatten() {
        let engine = entry.path().join("Nemesis_Engine/mod");
        if engine.is_dir() {
            patches(&engine, &mut found);
        }
    }

    let (mut edits, mut errors) = (0_usize, 0_usize);
    for path in &found {
        let text = String::from_utf8_lossy(&fs::read(path).unwrap()).into_owned();
        match hkx_patch::parse_nemesis(&text) {
            Ok(patch) => edits += patch.edits.len(),
            Err(error) => {
                errors += 1;
                println!("{}\n{error}\n", path.display());
            }
        }
    }
    println!("{} files, {edits} edits, {errors} errors", found.len());
    assert_eq!(errors, 0);
}
