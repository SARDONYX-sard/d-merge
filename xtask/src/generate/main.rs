//! `cargo x gen <what>`: code and assets generated from `resource/` (git submodule) and `xtask/data/`.
//!
//! Only `anim-data` writes into the submodule (its committed `.bin` assets).
//!
//! A separate binary (`xtask-gen`), built only with the `gen` feature; `cargo x gen` runs it.
//! Separate, so that building it never has to replace the running `xtask` executable
//! (Windows cannot overwrite a running exe).

mod alt_groups;
mod anim_data;
mod behavior_table;
mod behaviors;
mod nemesis_indexes;

use std::{path::PathBuf, process::ExitCode};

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
    let (what, rest) = args.split_first().ok_or("usage: cargo x gen <what> (see `cargo x help gen`)")?;
    match what.as_str() {
        "anim-data" => anim_data::run(&ws),
        "alt-groups" => alt_groups::run(&ws),
        "behavior-table" => behavior_table::run(&ws),
        "behaviors" => {
            let input = rest.first().map_or_else(|| ws.join("dummy/debug/behaviors_table.json"), |path| ws.join(path));
            let output = ws.join("crates/core/fnis_patch_gen/src/patch_gen/generated_behaviors.rs");
            behaviors::run(&input, &output)
        }
        "nemesis-indexes" => nemesis_indexes::run(&ws),
        other => Err(format!("unknown `gen {other}` (see `cargo x help gen`)").into()),
    }
}

/// Reads a behavior or character of `resource/assets/templates`, with the object ids of hkxcmd.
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
