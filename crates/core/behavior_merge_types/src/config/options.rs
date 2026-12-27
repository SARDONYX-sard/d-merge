use std::{fmt, path::PathBuf};

use crate::config::{HiddenPatches, OutputInspectorFn, PatchInspectorFn, Status, StatusReporterFn};

/// A configuration structure used to specify various directories and a status report callback.
///
/// The `Config` struct holds paths for input resources and output directories, along with optional
/// settings for debugging and compatibility. It is used to control behavior during operations such as
/// patching HKX templates, merging JSON data, and generating final outputs.
#[derive(Default)]
pub struct Config {
    /// The directory containing the HKX templates you want to patch.
    ///
    /// Typically this is a directory like `assets/templates`. The actual patch target directory
    /// should be a subdirectory such as `assets/templates/meshes`.
    pub resource_dir: PathBuf,

    /// The directory where the output files will be saved.
    ///
    /// This directory will also contain `.debug` subdirectory if debug output is enabled.
    pub output_dir: PathBuf,

    /// Generation target
    pub output_target: OutPutTarget,

    /// An optional callback function that reports the current status of the process.
    ///
    /// The callback is invoked with `Status` updates, allowing consumers to track
    /// progress, errors, or other runtime events.
    pub status_report: StatusReporterFn,

    /// Controls how parser input is validated and whether recoverable
    /// inconsistencies are automatically repaired.
    pub parser_mode: ParserMode,

    /// Options controlling the output of debug artifacts.
    pub debug: DebugOptions,

    /// Skyrim data directories glob (required **only when using FNIS mods**).
    ///
    /// This must include all directories containing `animations/<namespace>`, otherwise FNIS
    /// entries will not be detected and the process will fail.
    ///
    /// Skyrim data directories to be searched.
    /// This must include all directories containing `animations/<namespace>` or FNIS will fail.
    /// Examples:
    /// - `"MO2/mods/*"`
    /// - `"steamapps/Skyrim Special Edition/Data"`
    ///
    /// **Important:**
    /// - If this glob does not cover the correct data directories, FNIS entries will not be
    ///   detected and the process will error out.
    /// - In manual mode (outside of VFS), if multiple versions of the same mod exist,
    ///   they share the same namespace and may cause unintended conflicts such as
    ///   duplicate animation registrations and bugs.
    ///
    /// A template that is not in `resource_dir` is read from the hkx files in these directories.
    pub skyrim_data_dir_glob: Option<String>,

    /// If true, generates a FNIS.esp(dummy ESP) file with the correct version and author information.
    pub generate_fnis_esp: bool,

    /// Read each `skeleton.xml` to determine the skeleton's bone count, then extend the corresponding character HKX with the missing bone data.
    ///
    /// ./meshes/actors/character/character assets/skeleton.xml
    /// -> defaultfemale.hkx
    ///
    /// ./meshes/actors/character/character assets female/skeleton.xml
    /// -> defaultmale.hkx
    ///
    /// - Append missing bone indices to `bonePairMap`.
    /// - Append `0.0` / `1.0` weights for the extended bones.
    ///
    /// # Notes
    /// - Equivalent to FNIS's `SKELETON arm fix` for XPMSSE (v5.06).
    pub skeleton_arm_fix: bool,

    /// Operations of the Nemesis mods to leave out, see [`HiddenPatches`].
    ///
    /// A conflict check leaves this empty: it has to see them, to tell what is hidden.
    pub hidden_patches: HiddenPatches,

    /// If set, the patches of every target are shown to it and the run ends there: nothing is merged,
    /// and no file but the error log is written.
    ///
    /// What every mod changes is all a conflict check needs.
    pub patch_inspector: PatchInspectorFn,

    /// If set, it is shown what is written, while that is still in memory. A health check counts what is in the
    /// behaviors with it, and does not have to read them again.
    pub output_inspector: OutputInspectorFn,
}

impl Config {
    /// Calls the status reporting closure with the provided status.
    ///
    /// This method allows us to easily invoke the status callback if it's provided.
    #[inline]
    pub fn on_report_status(&self, status: Status) {
        if let Some(f) = &self.status_report {
            f(status);
        }
    }
}

// Implements `Debug` for the `Config` struct, omitting the closure field as it cannot be debugged.
//
// This is useful for logging or debugging purposes, although the closure cannot be displayed.
//
// The `resource_dir` and `output_dir` fields are displayed, but the `status_report` closure
// is omitted.
impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Options")
            .field("resource_dir", &self.resource_dir)
            .field("output_dir", &self.output_dir)
            // Skip closure
            .finish()
    }
}

/// A group of flags to enable debug output of intermediate files.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts_serde", serde(rename_all = "camelCase"))]
pub struct DebugOptions {
    /// If true, outputs the raw patch JSON to the `.debug` subdirectory under `<output_dir>/.d_merge`.
    ///
    /// This includes:
    /// - `patch.json`: The raw parsed patch data.
    ///   - For `One` patches, it reflects the result of priority-based overwriting.
    ///   - For `Seq` patches, all entries are preserved in a vector (`Vec`) for later conflict resolution.
    pub output_patch_json: bool,

    /// If true, outputs the merged animation data (`animationdatasinglefile`, `animationsetdatasinglefile`)
    /// as JSON to the `.debug` subdirectory under `<output_dir>/.d_merge`.
    ///
    /// This represents the state of the data after all patches have been applied and
    /// conflicts resolved. For behaviors, see [`Self::output_merged_xml`].
    pub output_merged_json: bool,

    /// If true, outputs the intermediate merged XML to the `.debug` subdirectory under `<output_dir>/.d_merge`.
    ///
    /// This is the patched and merged behavior, before the checks and the conversion to `.hkx`.
    /// So it is also there when a check fails, to find the patch that is the cause.
    pub output_merged_xml: bool,
}

impl Default for DebugOptions {
    #[inline]
    fn default() -> Self {
        Self { output_patch_json: true, output_merged_json: true, output_merged_xml: false }
    }
}

impl DebugOptions {
    /// Enable all debug options.
    #[inline]
    pub const fn enable_all() -> Self {
        Self { output_patch_json: true, output_merged_json: true, output_merged_xml: true }
    }
}

/// Output type
///
/// - feature = "ts_serde"
///
///  ```txt
///  SkyrimSE | SkyrimLE
///  ```
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum OutPutTarget {
    /// Amd64
    #[default]
    #[serde(rename = "SkyrimSE")]
    SkyrimSe,

    /// Win32
    #[serde(rename = "SkyrimLE")]
    SkyrimLe,
}

/// Controls how input data is validated and handled when parsing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts_serde", serde(rename_all = "camelCase"))]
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
