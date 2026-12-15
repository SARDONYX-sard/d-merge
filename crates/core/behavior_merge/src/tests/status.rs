use crate::*;

// =======================
// ANSI Color Constants
// =======================
const CYAN: &str = "\x1b[36m";
const MAGENTA: &str = "\x1b[35m";
const YELLOW: &str = "\x1b[33m";
const BLUE: &str = "\x1b[34m";
const GREEN_BOLD: &str = "\x1b[32;1m";
const RED_BOLD: &str = "\x1b[31;1m";
const RESET: &str = "\x1b[0m";
const CLEAR_LINE: &str = "\r\x1b[2K"; // Delete the entire line and move to the beginning of the line.

pub(crate) fn new_color_status_reporter() -> Box<dyn Fn(Status) + Send + Sync> {
    let start = std::time::Instant::now();

    Box::new(move |status| {
        use std::io::{Write, stdout};
        match &status {
            Status::ReadingPatches { .. } => {
                print!("{CLEAR_LINE}{CYAN}{status}{RESET}");
                stdout().flush().ok();
            }
            Status::GeneratingFnisPatches { .. } | Status::ParsingPatches { .. } => {
                print!("{CLEAR_LINE}{MAGENTA}{status}{RESET}");
                stdout().flush().ok();
            }
            Status::ApplyingPatches { .. } => {
                print!("{CLEAR_LINE}{YELLOW}{status}{RESET}");
                stdout().flush().ok();
            }
            Status::GeneratingHkxFiles { .. } => {
                print!("{CLEAR_LINE}{BLUE}{status}{RESET}");
                stdout().flush().ok();
            }
            Status::Done => {
                let elapsed = start.elapsed();
                tracing::info!("Time: {elapsed:.2?}");
                println!("{CLEAR_LINE}{GREEN_BOLD}{status}{RESET} Time: {elapsed:.2?}");
            }
            Status::Error(e) => {
                tracing::info!("Time: {:.2?}", start.elapsed());
                println!("{CLEAR_LINE}{RED_BOLD}{status}{RESET}");
                tracing::error!(e);
            }
        }
    })
}

#[allow(unused)]
pub(crate) fn fastest_config() -> Config {
    Config {
        resource_dir: "../../../resource/assets/templates".into(),
        output_dir: "../../../dummy/behavior_gen/output".into(),
        status_report: None,
        hack_options: Some(HackOptions::enable_all()),
        debug: DebugOptions {
            output_patch_json: false,
            output_merged_json: false,
            output_merged_xml: false,
            patch_json_only: false,
        },
        parser_mode: ParserMode::Strict,
        output_target: OutPutTarget::SkyrimSe,
        skyrim_data_dir_glob: Some("../../../dummy/fnis_test_mods/*".into()),
        generate_fnis_esp: config::FnisEsp::Esp,
        skeleton_arm_fix: true,
        hidden_patches: Default::default(),
    }
}

#[allow(unused)]
pub(crate) fn slow_debug_config() -> Config {
    Config {
        resource_dir: "../../../resource/assets/templates".into(),
        output_dir: "../../../dummy/behavior_gen/output".into(),
        status_report: Some(new_color_status_reporter()), // +2s
        // status_report: None,
        parser_mode: ParserMode::Strict,
        hack_options: Some(HackOptions::enable_all()),
        debug: DebugOptions::enable_all(),
        output_target: OutPutTarget::SkyrimSe,
        skyrim_data_dir_glob: Some("../../../dummy/fnis_test_mods/*".into()),
        generate_fnis_esp: config::FnisEsp::Esp,
        skeleton_arm_fix: true,
        hidden_patches: Default::default(),
    }
}
