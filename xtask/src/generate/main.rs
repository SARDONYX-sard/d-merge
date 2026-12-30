//! `cargo xtask gen <what>`: code generated from `test_data/game/` (git submodule) and `xtask/data/`.
//!
//! A separate binary (`xtask-gen`), built only with the `gen` feature; `cargo xtask gen` runs it.
//! Separate, so that building it never has to replace the running `xtask` executable
//! (Windows cannot overwrite a running exe).

mod alt_groups;
mod templates;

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
    let (what, rest) = args.split_first().ok_or("usage: cargo xtask gen <what> (see `cargo xtask help gen`)")?;
    match what.as_str() {
        "alt-groups" => alt_groups::run(&ws),
        "templates" => templates::run(rest),
        other => Err(format!("unknown `gen {other}` (see `cargo xtask help gen`)").into()),
    }
}

/// The repository root (`xtask/..`).
fn workspace_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir.parent().map_or_else(|| manifest_dir.clone(), PathBuf::from)
}
