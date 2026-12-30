//! Application-level state types.
//!
//! This module contains lightweight, cloneable types that represent the
//! *current phase* of long-running background operations (fetching mod info,
//! running a patch) as well as the user-facing execution mode setting.
//!
//! # Design notes
//! - All types here are pure data — no egui, no I/O.
//! - [`FetchState`] is written by the background fetch thread and read by the
//!   UI thread via `Arc<RwLock<FetchState>>`. The UI always uses `try_read` to
//!   avoid blocking the frame loop.
//! - [`DataMode`] is persisted as part of [`AppSettings`] via serde.

use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

use crate::i18n::I18nKey;

/// Values of [`PatchProgress::phase`].
///
/// Progress phases are numbered in execution order, so they are also used as `[n/STEPS]`.
pub mod phase {
    pub const IDLE: u8 = 0;
    pub const GENERATING_FNIS_PATCHES: u8 = 1;
    pub const READING_PATCHES: u8 = 2;
    pub const PARSING_PATCHES: u8 = 3;
    pub const GENERATING_HKX_FILES: u8 = 4;
    pub const DONE: u8 = 5;
    pub const ERROR: u8 = 6;

    /// Number of steps shown as `[n/STEPS]`.
    pub(crate) const STEPS: u8 = DONE;
}

#[derive(Debug, Default)]
pub struct PatchProgress {
    /// Current phase. See [`phase`].
    pub phase: AtomicU8,

    /// Current item index within the phase.
    pub index: AtomicUsize,

    /// Total item count within the phase.
    pub total: AtomicUsize,

    /// The files read so far: only of [`phase::READING_PATCHES`], whose items (mod dirs) can take
    /// seconds each.
    pub files: AtomicUsize,

    /// Terminal error state.
    ///
    /// Rarely written/read, so a lock is acceptable.
    pub error: parking_lot::RwLock<Option<String>>,
}

impl PatchProgress {
    /// Resets the entire patch-progress state back to idle.
    ///
    /// Must be called before starting a new patch-generation task.
    ///
    /// Clears:
    /// - phase
    /// - index
    /// - total
    /// - files
    /// - done flag
    /// - terminal error
    ///
    /// This operation is intentionally lock-free except for the rare
    /// `error` field.
    #[inline]
    pub fn clear(&self) {
        self.phase.store(phase::IDLE, Ordering::Relaxed);
        self.index.store(0, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
        self.files.store(0, Ordering::Relaxed);
        *self.error.write() = None;
    }

    /// Returns a lightweight snapshot of the current progress state.
    ///
    /// Intended for UI polling from the egui frame loop.
    #[inline]
    pub fn snapshot(&self) -> PatchProgressSnapshot {
        PatchProgressSnapshot {
            phase: self.phase.load(Ordering::Relaxed),
            index: self.index.load(Ordering::Relaxed),
            total: self.total.load(Ordering::Relaxed),
            files: self.files.load(Ordering::Relaxed),
        }
    }

    /// Converts the current progress state into localized UI text.
    ///
    /// Mirrors the old `status_to_text` behavior while avoiding the need to
    /// continuously allocate and synchronize full `Status` values.
    ///
    /// `error` is passed separately because terminal errors are intentionally
    /// stored outside the atomic hot path.
    pub fn text(&self, i18n: &crate::i18n::I18nMap, start_time: std::time::Instant) -> String {
        let snapshot = self.snapshot();
        let steps = phase::STEPS;

        let progress_key = match snapshot.phase {
            phase::GENERATING_FNIS_PATCHES => Some(I18nKey::StatusGeneratingFnisPatches),
            phase::READING_PATCHES => Some(I18nKey::StatusReadingPatches),
            phase::PARSING_PATCHES => Some(I18nKey::StatusParsingPatches),
            phase::GENERATING_HKX_FILES => Some(I18nKey::StatusGeneratingHkxFiles),
            _ => None,
        };
        if let Some(key) = progress_key {
            let (step, label, index, total) = (snapshot.phase, i18n.t(key), snapshot.index, snapshot.total);
            // e.g. `[2/5] Reading templates and patches... (12/69, files: 8421)`
            if step == phase::READING_PATCHES {
                let files = i18n.t(I18nKey::StatusReadFilesLabel);
                return format!("[{step}/{steps}] {label} ({index}/{total}, {files} {})", snapshot.files);
            }
            return format!("[{step}/{steps}] {label} ({index}/{total})");
        }

        match snapshot.phase {
            phase::DONE => {
                let elapsed = start_time.elapsed().as_secs_f32();
                format!("[{steps}/{steps}] {} ({elapsed:.2}s)", i18n.t(I18nKey::StatusDone))
            }

            phase::ERROR => {
                let elapsed = start_time.elapsed().as_secs_f32();
                format!(
                    "[Error] {} ({elapsed:.2}s) {}",
                    i18n.t(I18nKey::StatusError),
                    self.error.read().as_deref().unwrap_or("Unknown error"),
                )
            }

            _ => String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PatchProgressSnapshot {
    pub phase: u8,
    pub index: usize,
    pub total: usize,
    /// See [`PatchProgress::files`].
    pub files: usize,
}

/// The mod code of the user patch: what the conflict tool writes, and what loads last.
pub const USER_PATCH_CODE: &str = "upatch";

/// What the conflict check names the user patch by. It is not in the mod list, which can be reordered
/// and is saved: a switch turns it on, and it always loads last. See `apply_user_patch` of the settings.
pub const USER_PATCH_ID: &str = "user_patch";

/// Where the user patch is written, in the patch page's output directory: each profile has its own
/// output, and its own conflicts. Not among the mods, like MO2's overwrite.
///
/// e.g. `D:/out` -> `D:/out/.d_merge/user_patch`
#[inline]
pub fn user_patch_output(output_dir: &str) -> std::path::PathBuf {
    stdx::path::joined(std::path::Path::new(output_dir), &[".d_merge", "user_patch"])
}

/// The user patch's patch directory, which the merge reads as a mod.
///
/// d-merge always writes and reads it as NemesisExt (`Workspace::use_user_patch_format` of the Patch
/// Editor): its own place, for no other tool. Writing it for another patching tool is the Patch
/// Editor's "Export as mod".
///
/// e.g. `D:/out` -> `D:/out/.d_merge/user_patch/Nemesis_EngineExt/mod/upatch`
#[inline]
pub fn user_patch_mod_dir(output_dir: &str) -> std::path::PathBuf {
    stdx::path::joined(
        std::path::Path::new(output_dir),
        &[".d_merge", "user_patch", "Nemesis_EngineExt", "mod", USER_PATCH_CODE],
    )
}

/// What the patch page asks of the user patch's window, which is the Patch Editor's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserPatchAsk {
    /// Open it, or close it.
    Toggle,
    /// Open it with the list of its problems, e.g. the events of mods that are off.
    ShowProblems,
}

/// A conflict's value to keep, from the patch page to the Patch Editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveRequest {
    /// What is patched, e.g. `meshes/actors/character/behaviors/0_master.hkx`
    pub target: String,
    /// The change, e.g. `#0106/hkbModifierList/enable`
    pub path: String,
    /// The directory of the mod whose value is kept, e.g. `D:/mods/a/Nemesis_Engine/mod/a`
    pub mod_dir: String,
    /// `false`: the value goes in at once (`Use this`). `true`: to the editor as well, to change it.
    pub edit: bool,
    /// When editing: every mod with a value there, to make the result from. e.g., of an array, where the
    /// elements of several mods are wanted. With `keep_all_events`, the mods whose events are kept.
    pub sides: Vec<ResolveSide>,
    /// Keep the events of every mod of `sides`, instead of one mod's value. Only for a conflict that
    /// [`is_event_array_conflict`].
    pub keep_all_events: bool,
}

/// Is the conflict at `path` one of `enterNotifyEvents` / `exitNotifyEvents`?
///
/// Each mod points it to an array of events of its own (`hkbStateMachineEventPropertyArray`), and all
/// the events can be kept, instead of one mod's.
///
/// e.g. `#1821/hkbStateMachineStateInfo/enterNotifyEvents`: yes. `#0106/hkbModifierList/enable`: no.
#[must_use]
pub fn is_event_array_conflict(path: &str) -> bool {
    path.rsplit('/').next().is_some_and(|field| matches!(field, "enterNotifyEvents" | "exitNotifyEvents"))
}

/// A conflict that is decided without picking one mod's value, so that all of its kind can be decided
/// at once (in the user patch's window).
///
/// e.g. `0_master  #1821/hkbStateMachineStateInfo/enterNotifyEvents`, Flinching and Impact: the events
/// of both are kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkResolution {
    pub kind: BulkKind,
    /// What it does: carried out as `Use this` is.
    pub request: ResolveRequest,
    /// The user patch decides it already.
    pub resolved: bool,
}

/// How a [`BulkResolution`] decides its conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BulkKind {
    /// The events of every mod are kept: see [`is_event_array_conflict`].
    KeepAllEvents,
}

impl BulkKind {
    /// The kind a conflict at `path` can be decided by, if any.
    ///
    /// e.g. `#1821/hkbStateMachineStateInfo/enterNotifyEvents` -> `KeepAllEvents`
    #[must_use]
    pub fn of(path: &str) -> Option<Self> {
        is_event_array_conflict(path).then_some(Self::KeepAllEvents)
    }
}

/// A template as Nemesis names it. The 1st person's has the same file name as the 3rd person's.
///
/// e.g. `meshes/actors/character/behaviors/0_master.hkx` -> `0_master`,
/// `meshes/actors/character/_1stperson/behaviors/0_master.hkx` -> `_1stperson/0_master`
#[must_use]
pub fn template_name(target: &str) -> String {
    let file = target.rsplit('/').next().unwrap_or(target);
    let name = file.rsplit_once('.').map_or(file, |(name, _)| name);
    if target.contains("/_1stperson/") { format!("_1stperson/{name}") } else { name.to_owned() }
}

/// A mod with a value at a conflict. See [`ResolveRequest::sides`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveSide {
    /// What it is shown as, e.g. `Paraglider`
    pub name: String,
    /// e.g. `D:/mods/a/Nemesis_Engine/mod/a`
    pub mod_dir: String,
}

#[cfg(test)]
mod event_array_tests {
    use super::*;

    #[test]
    fn tells_an_event_array_conflict() {
        assert!(is_event_array_conflict("#1821/hkbStateMachineStateInfo/enterNotifyEvents"));
        assert!(is_event_array_conflict("#1821/hkbStateMachineStateInfo/exitNotifyEvents"));
        assert!(!is_event_array_conflict("#0106/hkbModifierList/enable"));
    }
}

#[cfg(test)]
mod user_patch_tests {
    use super::*;

    /// Where the Patch Editor writes it (NemesisExt) is where the merge reads it.
    #[test]
    fn its_folder_is_the_one_it_is_written_to() {
        let dir = user_patch_mod_dir("D:/out").display().to_string().replace('\\', "/");
        assert_eq!(dir, "D:/out/.d_merge/user_patch/Nemesis_EngineExt/mod/upatch");
    }
}
