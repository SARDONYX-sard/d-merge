//! Repository tasks, run with `cargo xtask <task>` (alias in `.cargo/config.toml`).
//!
//! `cargo xtask help` lists the tasks; `cargo xtask help <task>` shows the options of one.
//!
//! # Adding a task
//! Add a module with `run(args)`, then a row to [`TASKS`].

// The gen dependencies belong to the xtask-gen binary.
#![cfg_attr(feature = "gen", allow(unused_crate_dependencies))]

mod cmd;
mod license_tree;
mod pr;
mod release;
mod tag;
mod version;

use std::{path::PathBuf, process::ExitCode};

/// Result of a task. Errors are printed as they are, so they are plain messages.
type Result<T = (), E = Box<dyn std::error::Error>> = core::result::Result<T, E>;

struct Task {
    name: &'static str,
    usage: &'static str,
    help: &'static str,
    run: fn(&[String]) -> Result,
}

const TASKS: &[Task] = &[
    Task { name: "release", usage: release::USAGE, help: release::HELP, run: release::run },
    Task { name: "pr", usage: pr::USAGE, help: pr::HELP, run: pr::run },
    Task { name: "tag", usage: tag::USAGE, help: tag::HELP, run: tag::run },
    Task { name: "gen", usage: GEN_USAGE, help: GEN_HELP, run: run_gen },
    Task { name: "license-tree", usage: license_tree::USAGE, help: license_tree::HELP, run: license_tree::run },
];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (name, args) = match args.split_first() {
        Some((name, args)) => (name.as_str(), args),
        None => ("help", &[][..]),
    };

    if matches!(name, "help" | "-h" | "--help") {
        return match help(args.first().map(String::as_str)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => fail(&err.to_string()),
        };
    }

    let Some(task) = TASKS.iter().find(|task| task.name == name) else {
        return fail(&format!("unknown task `{name}` (see `cargo xtask help`)"));
    };
    match (task.run)(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => fail(&err.to_string()),
    }
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("error: {msg}");
    ExitCode::FAILURE
}

fn help(name: Option<&str>) -> Result {
    let tasks: Vec<&Task> = match name {
        Some(name) => {
            vec![TASKS.iter().find(|task| task.name == name).ok_or_else(|| format!("unknown task `{name}`"))?]
        }
        None => TASKS.iter().collect(),
    };
    println!("usage: cargo xtask <task> [options]\n");
    for task in tasks {
        println!("{} {}\n  {}\n", task.name, task.usage, task.help.replace('\n', "\n  "));
    }
    Ok(())
}

/// The repository root (the parent of `xtask/`).
fn workspace_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir.parent().map_or_else(|| manifest_dir.clone(), PathBuf::from)
}

// ── gen ──────────────────────────────────────────────────────────────────────

const GEN_USAGE: &str = "<what> [options]";
const GEN_HELP: &str = "\
Generates code from the resources (builds the heavy crates on first use).
  alt-groups                      xtask/data/Alternate_AnimationGroups.json -> fnis_patch_gen generated_group_table.rs
  behavior-table                  test_data/local/fnis_output/fnis_table.json + templates
                                  -> test_data/local/output/behaviors_table.json
  behaviors [<json>]              behaviors table json -> fnis_patch_gen generated_behaviors.rs
                                  (default: test_data/local/fnis_output/behaviors_table.json)
  nemesis-indexes                 3rd person template indexes -> test_data/local/output/extracted_indexes.json
  templates [--check] [<Data>]    the .bsa of Skyrim SE -> test_data/game/assets/templates (not in git)
                                  (names: crates/core/game_templates/src/names.rs; default: the installed
                                  Skyrim SE)
                                  --check: writes nothing, fails if a template differs from the game";

/// `gen` needs heavy crates (`behavior_merge`, ...), so it is a separate binary built with the
/// `gen` feature: `cargo xtask release` stays fast and `cargo xtask gen` still just works.
fn run_gen(args: &[String]) -> Result {
    let mut cargo_args = vec!["run", "-q", "-p", "xtask", "--bin", "xtask-gen", "--features", "gen", "--"];
    cargo_args.extend(args.iter().map(String::as_str));
    cmd::run("cargo", &cargo_args)
}
