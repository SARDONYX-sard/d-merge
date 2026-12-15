//! Behavior-generation options.
//!
//! [`BehaviorSettings`] groups every toggle that controls *what* the patch
//! runner does, as opposed to *where* it reads/writes files or how the UI
//! looks.  All fields are persisted to the settings JSON.

use std::borrow::Cow;

pub use behavior_merge_types::config::FnisEsp;
use skyrim_data_dir::Runtime;

/// Options that control patch-generation behavior.
///
/// # JSON key
/// Serialized under the `"behavior"` key in `settings.json`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct BehaviorSettings {
    /// Execution mode: VFS (MO2) or Manual directory.
    ///
    /// Determines which [`super::ModeSettings`] block is active and how mod
    /// IDs are assigned (bare Nemesis ID vs. full path).
    pub mode: DataMode,

    /// Target Skyrim runtime for behavior generation.
    ///
    /// Controls which HKX format is emitted:
    /// - [`Runtime::Le`] — 32-bit legacy format
    /// - [`Runtime::Se`] / [`Runtime::Vr`] — 64-bit SE/AE/VR format
    pub target_runtime: Runtime,

    /// Enable all mods and run the patch automatically after every mod-list
    /// refresh.
    ///
    /// Intended for CI / automated workflows.  In interactive use this
    /// option can be surprising because it triggers a patch even after a
    /// directory-change that yields a different mod list.
    pub auto_run: bool,

    /// Delete `<output_dir>/meshes` immediately before each patch run.
    ///
    /// Skipped with a warning when `output_dir` equals the Skyrim data
    /// directory, to prevent accidental destruction of installed mods.
    /// See `behavior_merge::cache_remover::is_dangerous_remove`.
    pub auto_remove_meshes: bool,

    /// Write intermediate patch JSON and merged XML files to
    /// `<output_dir>/.d_merge/patches/.debug`.
    ///
    /// Useful when diagnosing incorrect merge output.  Has no effect on the
    /// final HKX files.
    pub enable_debug_output: bool,

    /// Generate a `FNIS.esp` stub with correct version and author metadata.
    ///
    /// Required by some mods that detect FNIS via the ESP rather than the
    /// behavior files.
    pub generate_fnis_esp: FnisEsp,

    /// Read each `skeleton.xml` and use its bone information to apply bone extension patches to `defaultfemale.hkx`.
    ///
    /// ./meshes/actors/character/character assets/skeleton.xml
    /// -> defaultfemale.hkx
    ///
    /// ./meshes/actors/character/character assets female/skeleton.xml
    /// -> defaultfemale.hkx
    ///
    /// This enables arm animations such as guarding while moving to work correctly with XPMSSE(v5.06).
    ///
    /// Notes:
    /// - Equivalent to FNIS's `SKELETON arm fix` feature.
    pub skeleton_arm_fix: bool,

    /// Merge the user patch, what the conflict tool decided, after every mod of the list.
    /// See [`crate::patch::user_patch_output`].
    #[serde(default = "apply_user_patch_default")]
    pub apply_user_patch: bool,

    /// Controls how parser input is validated and whether recoverable
    /// inconsistencies are automatically repaired.
    pub parser_mode: ParserMode,

    /// Directory containing the HKX template files to patch.
    ///
    /// Typically `./assets/templates`.  The actual merge target is the
    /// `meshes/` subdirectory within this directory.
    pub template_dir: Cow<'static, str>,
}

/// What was decided should take effect.
const fn apply_user_patch_default() -> bool {
    true
}

impl Default for BehaviorSettings {
    fn default() -> Self {
        Self {
            mode: DataMode::Vfs,
            target_runtime: Runtime::Se,
            auto_run: false,
            auto_remove_meshes: false,
            enable_debug_output: false,
            generate_fnis_esp: FnisEsp::None,
            skeleton_arm_fix: false,
            apply_user_patch: apply_user_patch_default(),
            parser_mode: ParserMode::Strict,
            template_dir: "./assets/templates".into(),
        }
    }
}

/// Selects how mod directories are discovered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataMode {
    /// Virtual File System mode (MO2, Vortex, etc.).
    ///
    /// The mod list is derived from the VFS root; mod IDs are the bare
    /// Nemesis IDs (e.g. `aaaa`), which are stable across machines.
    Vfs,

    /// Manual directory mode.
    ///
    /// The user points directly at a mods folder.  Because sibling
    /// directories can share a Nemesis ID, the full path up to the ID
    /// segment is used as the key to avoid collisions.
    Manual,
}

/// Controls how input data is validated and handled when parsing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParserMode {
    /// Requires input data to conform to the expected format.
    ///
    /// Invalid lengths, inconsistent values, and other malformed input are
    /// rejected instead of being inferred or corrected.
    #[default]
    Strict,

    /// Allows known recoverable inconsistencies to be automatically repaired.
    ///
    /// The parser may infer the intended value from the actual input when
    /// the intended interpretation is unambiguous. Data that cannot be
    /// safely repaired is still rejected.
    Lenient,
}

#[cfg(test)]
mod fnis_esp_tests {
    use super::*;

    #[test]
    fn legacy_and_current_formats() {
        for (input, expected) in [
            ("false", FnisEsp::None),
            ("true", FnisEsp::Esp),
            (r#""None""#, FnisEsp::None),
            (r#""Esp""#, FnisEsp::Esp),
            (r#""Esl""#, FnisEsp::Esl),
        ] {
            let json = format!(r#"{{"generate_fnis_esp":{input}}}"#);
            let settings: BehaviorSettings = sonic_rs::from_str(&json).unwrap();
            assert_eq!(settings.generate_fnis_esp, expected);
            let serialized = sonic_rs::to_string(&expected).unwrap();
            assert_eq!(serialized, format!("\"{expected:?}\""));
        }
    }
}
