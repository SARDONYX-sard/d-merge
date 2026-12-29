//! `cargo xtask gen <what>`: code generated from `test_data/game/` (git submodule) and `xtask/data/`.
//!
//! A separate binary (`xtask-gen`), built only with the `gen` feature; `cargo xtask gen` runs it.
//! Separate, so that building it never has to replace the running `xtask` executable
//! (Windows cannot overwrite a running exe).

mod alt_groups;
mod behavior_table;
mod behaviors;
mod nemesis_indexes;
mod templates;

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

/// Result of a generator. Errors are printed as they are.
type Result<T = (), E = Box<dyn std::error::Error>> = core::result::Result<T, E>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result {
    let ws = workspace_root();
    let (what, rest) = args.split_first().ok_or("usage: cargo xtask gen <what> (see `cargo xtask help gen`)")?;
    match what.as_str() {
        "alt-groups" => alt_groups::run(&ws),
        "behavior-table" => behavior_table::run(),
        "behaviors" => {
            let default = || Path::new(test_data::FNIS_OUTPUT).join("behaviors_table.json");
            let input = rest.first().map_or_else(default, |path| ws.join(path));
            let output = ws.join("crates/core/fnis_patch_gen/src/generated_behaviors.rs");
            behaviors::run(&input, &output)
        }
        "nemesis-indexes" => nemesis_indexes::run(),
        "templates" => templates::run(rest),
        other => Err(format!("unknown `gen {other}` (see `cargo xtask help gen`)").into()),
    }
}

/// Reads a behavior or character of `test_data/game/assets/templates`, with the object ids of hkxcmd.
fn read_template<T>(path: &std::path::Path, f: impl FnOnce(&hkx_io::Document<'_>) -> T) -> Result<T, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    hkx_io::with_document(&bytes, path, |mut document| match hkxcmd_ids::assign_ids(&mut document) {
        Ok(()) => Ok(f(&document)),
        Err(e) => Err(format!("{}: {e}", path.display())),
    })
    .map_err(|e| e.to_string())?
}

/// The names of all objects of a class. e.g. `#0106`
fn names_of(document: &hkx_io::Document<'_>, class: &str) -> Vec<String> {
    let objects = document.objects().filter(|(_, object)| object.class.name == class);
    objects.map(|(id, _)| document.name(id).to_string()).collect()
}

/// The repository root (`xtask/..`).
fn workspace_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir.parent().map_or_else(|| manifest_dir.clone(), PathBuf::from)
}
