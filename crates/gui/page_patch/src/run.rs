//! Runs the merge (`behavior_merge::behavior_gen`) on the async runtime and reports its progress.
//!
//! The merge calls `status_report` from its own threads. That writes into [`PatchProgress`]
//! (atomics, so the UI never waits for a lock), and [`PatchRun::poll`] shows it every frame.

use std::sync::{Arc, atomic::Ordering};

use behavior_health::{PatchMod, PatchSource};
use behavior_merge::PatchMaps;
use egui_widgets::notify::{Notification, NotificationColor};
use gui_shared::{
    i18n::{I18nKey, I18nMap},
    patch::{PatchProgress, phase, user_patch_mod_dir},
    settings::pages::patch::{
        PatchSettings,
        behavior::{BehaviorSettings, DataMode, ParserMode},
        mod_item::ModItem,
    },
};
use mod_info::ModType;
use rayon::{iter::Either, prelude::*};
use skyrim_data_dir::Runtime;

use crate::conflicts::Collector;

/// One merge at a time; see the module docs.
#[derive(Debug, Default)]
pub(crate) struct PatchRun {
    /// When the current merge started. `None` when none is running.
    started: Option<std::time::Instant>,
    progress: Arc<PatchProgress>,
    /// It only looks at what each mod changes: its end is no "patched" for the user.
    is_scan: bool,
    /// A check nobody asked for, in the background: it says nothing.
    is_quiet: bool,
}

impl PatchRun {
    /// Starts a merge of the enabled mods of the current mode. `output_inspector` is shown what it writes.
    pub(crate) fn start(
        &mut self,
        ctx: &egui::Context,
        settings: &PatchSettings,
        notify: &mut Notification,
        i18n: &I18nMap,
        runtime: &tokio::runtime::Runtime,
        output_inspector: behavior_merge::OutputInspectorFn,
    ) {
        self.started = Some(std::time::Instant::now());
        self.is_scan = false;
        self.is_quiet = false;
        self.progress.clear();

        if settings.behavior.auto_remove_meshes {
            remove_meshes_dir_all(settings, notify, i18n);
        }
        let enable_debug_output = settings.behavior.enable_debug_output;
        self.spawn(
            ctx,
            settings,
            runtime,
            behavior_merge::DebugOptions {
                output_patch_json: enable_debug_output,
                output_merged_json: enable_debug_output,
                output_merged_xml: enable_debug_output,
            },
            Inspectors { patches: None, output: output_inspector },
        );
    }

    /// Runs the merge only up to knowing what each mod changes, which it shows to `collector`, for the
    /// conflict check.
    pub(crate) fn start_check(
        &mut self,
        ctx: &egui::Context,
        settings: &PatchSettings,
        runtime: &tokio::runtime::Runtime,
        quiet: bool,
        collector: Arc<Collector>,
    ) {
        self.started = Some(std::time::Instant::now());
        self.is_scan = true;
        self.is_quiet = quiet;
        self.progress.clear();
        self.spawn(
            ctx,
            settings,
            runtime,
            behavior_merge::DebugOptions {
                output_patch_json: false,
                output_merged_json: false,
                output_merged_xml: false,
            },
            Inspectors { patches: Some(Box::new(move |patches| collector.inspect(patches))), output: None },
        );
    }

    /// Whether a merge is running.
    pub(crate) const fn is_running(&self) -> bool {
        self.started.is_some()
    }

    fn spawn(
        &self,
        ctx: &egui::Context,
        settings: &PatchSettings,
        runtime: &tokio::runtime::Runtime,
        debug: behavior_merge::DebugOptions,
        inspectors: Inspectors,
    ) {
        let (skyrim_data_dir, is_vfs, mod_list) = match settings.behavior.mode {
            DataMode::Vfs => (&settings.vfs.skyrim_data_dir, true, &settings.vfs.mod_list),
            DataMode::Manual => (&settings.manual.skyrim_data_dir, false, &settings.manual.mod_list),
        };
        let mut patches = to_patches(skyrim_data_dir, is_vfs, mod_list);
        if uses_user_patch(settings) {
            let dir = user_patch_mod_dir(settings.current_output_dir()).display().to_string();
            patches.nemesis_entries.insert(dir, user_patch_priority(mod_list));
        }

        let BehaviorSettings { generate_fnis_esp, skeleton_arm_fix, template_dir, parser_mode, .. } =
            &settings.behavior;
        let progress = Arc::clone(&self.progress);
        let ctx = ctx.clone();
        let config = behavior_merge::Config {
            resource_dir: template_dir.to_string().into(),
            output_dir: settings.current_output_dir().to_owned().into(),
            output_target: output_target(settings),
            status_report: Some(Box::new(move |status| progress.apply(status, &ctx))),
            parser_mode: to_nemesis_parser_mode(*parser_mode),
            debug,
            skyrim_data_dir_glob: Some(skyrim_data_dir.clone()),
            generate_fnis_esp: *generate_fnis_esp,
            skeleton_arm_fix: *skeleton_arm_fix,
            // A conflict check sees them, to tell what is hidden.
            hidden_patches: if settings.behavior.apply_user_patch && inspectors.patches.is_none() {
                crate::hidden::load(settings.current_output_dir())
            } else {
                behavior_merge::HiddenPatches::default()
            },
            patch_inspector: inspectors.patches,
            output_inspector: inspectors.output,
        };

        runtime.spawn(behavior_merge::behavior_gen(patches, config));
    }

    /// Shows the progress in the notification bar. Call once per frame.
    /// With no merge running, it only checks an `Option`. Returns whether a merge just ended.
    pub(crate) fn poll(&mut self, notify: &mut Notification, i18n: &I18nMap) -> bool {
        let Some(started) = self.started else { return false };

        let phase_now = self.progress.phase.load(Ordering::Relaxed);
        let text = self.progress.text(i18n, started);
        if !self.is_quiet && !text.is_empty() && !(self.is_scan && phase_now == phase::DONE) {
            notify.set(text, self.progress.color());
        }
        if matches!(phase_now, phase::DONE | phase::ERROR) {
            self.progress.phase.store(phase::IDLE, Ordering::Relaxed);
            self.started = None;
            return true;
        }
        false
    }
}

/// Who looks at a merge.
struct Inspectors {
    patches: behavior_merge::PatchInspectorFn,
    output: behavior_merge::OutputInspectorFn,
}

/// `auto_remove_meshes`: deletes the old output, unless it is the game's own data directory.
fn remove_meshes_dir_all(settings: &PatchSettings, notify: &mut Notification, i18n: &I18nMap) {
    let output_dir = settings.current_output_dir();

    if behavior_merge::cache_remover::is_dangerous_remove(output_dir, settings.current_skyrim_data_dir()) {
        tracing::warn!(
            "0/6: `auto remove meshes` is enabled but output dir equals the Skyrim data \
             directory — skipping to avoid destroying installed mods."
        );
        return;
    }

    notify.info(format!("0/6: {} `{output_dir}/meshes`", i18n.t(I18nKey::RemovingMeshesMessage)));
    behavior_merge::cache_remover::remove_meshes_dir_all(output_dir);
}

trait EguiDisplay {
    fn apply(&self, status: behavior_merge::Status, ctx: &egui::Context);
    fn color(&self) -> egui::Color32;
}

impl EguiDisplay for Arc<gui_shared::patch::PatchProgress> {
    /// Applies a new patch-generation status emitted by
    /// `behavior_merge::behavior_gen`.
    ///
    /// High-frequency progress updates are written into atomics so the egui
    /// render loop can poll them without lock contention.
    ///
    /// Terminal states:
    /// - `Done`
    /// - `Error`
    ///
    /// are stored separately because they occur rarely compared to normal
    /// progress updates.
    fn apply(&self, status: behavior_merge::Status, ctx: &egui::Context) {
        let old_phase = self.phase.load(Ordering::Relaxed);

        let new_phase = match &status {
            behavior_merge::Status::GeneratingFnisPatches { .. } => phase::GENERATING_FNIS_PATCHES,
            behavior_merge::Status::ReadingPatches { .. } => phase::READING_PATCHES,
            behavior_merge::Status::ParsingPatches { .. } => phase::PARSING_PATCHES,
            behavior_merge::Status::GeneratingHkxFiles { .. } => phase::GENERATING_HKX_FILES,
            behavior_merge::Status::Done => phase::DONE,
            behavior_merge::Status::Error(_) => phase::ERROR,
        };

        self.phase.store(new_phase, Ordering::Relaxed);

        match status {
            behavior_merge::Status::ReadingPatches { index, total, files } => {
                self.index.store(index, Ordering::Relaxed);
                self.total.store(total, Ordering::Relaxed);
                self.files.store(files, Ordering::Relaxed);
            }
            behavior_merge::Status::GeneratingFnisPatches { index, total }
            | behavior_merge::Status::ParsingPatches { index, total }
            | behavior_merge::Status::GeneratingHkxFiles { index, total } => {
                self.index.store(index, Ordering::Relaxed);
                self.total.store(total, Ordering::Relaxed);
            }

            behavior_merge::Status::Done => {}
            behavior_merge::Status::Error(err) => *self.error.write() = Some(err),
        }

        // NOTE: Request a UI repaint when the phase changes or reaches a terminal state.
        // - If we do not do this, notifications that the patch has been applied may be significantly delayed.
        // - Comparing the status with the `old` phase is also important; without this, the UI will freeze.
        if old_phase != new_phase || matches!(new_phase, phase::DONE | phase::ERROR) {
            ctx.request_repaint();
        }
    }

    /// Returns the current UI color associated with the active patch phase.
    fn color(&self) -> egui::Color32 {
        let snapshot = self.snapshot();

        match snapshot.phase {
            phase::GENERATING_FNIS_PATCHES => egui::Color32::from_rgb(120, 170, 255),
            phase::READING_PATCHES => NotificationColor::RIGHT_BLUE,
            phase::PARSING_PATCHES => egui::Color32::from_rgb(140, 200, 255),
            phase::GENERATING_HKX_FILES => egui::Color32::from_rgb(200, 140, 255),
            phase::DONE => egui::Color32::GREEN,
            phase::ERROR => egui::Color32::RED,
            _ => egui::Color32::WHITE,
        }
    }
}

/// Settings enum -> `behavior_merge` enum.
///
/// Lives here (not in `gui_shared`) so that the settings crate does not depend on
/// the heavy `behavior_merge`.
const fn to_nemesis_parser_mode(mode: ParserMode) -> behavior_merge::ParserMode {
    match mode {
        ParserMode::Strict => behavior_merge::ParserMode::Strict,
        ParserMode::Lenient => behavior_merge::ParserMode::Lenient,
    }
}

/// The user patch is merged: it is on, and has been written.
pub(crate) fn uses_user_patch(settings: &PatchSettings) -> bool {
    let output = settings.current_output_dir();
    settings.behavior.apply_user_patch && !output.trim().is_empty() && user_patch_mod_dir(output).is_dir()
}

/// After every mod of the list, on or off: it loads last, so what it says wins.
pub(crate) fn user_patch_priority(mods: &[ModItem]) -> usize {
    mods.iter().map(|item| item.priority).max().map_or(0, |last| last.saturating_add(1))
}

/// Converts the enabled mods into `behavior_merge`'s input.
///
/// IDs become what `behavior_merge` expects:
/// - Nemesis (manual): the id, which is the path
/// - Nemesis (vfs): e.g. `<skyrim data dir>/Nemesis_Engine/mod/aaaa`
/// - FNIS (manual): the id. e.g. `<data dir>/meshes/actors/bear/animations/cccc`
/// - FNIS (vfs): e.g. `<skyrim data dir>/meshes/actors/character/animations/cccc`
fn to_patches(skyrim_data_dir: &str, is_vfs: bool, mod_infos: &[ModItem]) -> PatchMaps {
    let (nemesis_entries, fnis_entries) = mod_infos.par_iter().filter(|item| item.enabled).partition_map(|mod_item| {
        let ModItem { id, priority, mod_type, .. } = mod_item;
        let priority = *priority;

        match mod_type {
            ModType::Nemesis | ModType::NemesisExt => {
                Either::Left((nemesis_dir(skyrim_data_dir, is_vfs, mod_item), priority))
            }
            ModType::Fnis => Either::Right((fnis_dir(skyrim_data_dir, is_vfs, id), priority)),
        }
    });
    PatchMaps { nemesis_entries, fnis_entries }
}

/// The format of the hkx files that the game reads.
pub(crate) const fn output_target(settings: &PatchSettings) -> behavior_merge::OutPutTarget {
    match settings.behavior.target_runtime {
        Runtime::Le | Runtime::Enderal => behavior_merge::OutPutTarget::SkyrimLe,
        Runtime::Se | Runtime::EnderalSe | Runtime::Vr => behavior_merge::OutPutTarget::SkyrimSe,
    }
}

/// The directory with the patches of a Nemesis mod.
fn nemesis_dir(skyrim_data_dir: &str, is_vfs: bool, ModItem { id, mod_type, .. }: &ModItem) -> String {
    if !is_vfs {
        return id.clone(); // It is the path.
    }
    let engine = if matches!(mod_type, ModType::NemesisExt) { "Nemesis_EngineExt" } else { "Nemesis_Engine" };
    format!("{skyrim_data_dir}/{engine}/mod/{id}")
}

/// `character` is as good as any: only the data directory and the namespace count, see `PatchMaps::fnis_entries`.
fn fnis_dir(skyrim_data_dir: &str, is_vfs: bool, id: &str) -> String {
    if is_vfs { format!("{skyrim_data_dir}/meshes/actors/character/animations/{id}") } else { id.to_owned() }
}

/// The enabled mods as the health check wants them, to tell which refer to what is not there.
pub(crate) fn patch_mods(settings: &PatchSettings) -> Vec<PatchMod> {
    let is_vfs = settings.behavior.mode == DataMode::Vfs;
    let data_dir = settings.current_skyrim_data_dir();
    let mod_list = if is_vfs { &settings.vfs.mod_list } else { &settings.manual.mod_list };

    let mods = mod_list.iter().filter(|item| item.enabled).map(|item| {
        let source = match item.mod_type {
            ModType::Fnis => PatchSource::Fnis(code_of(&item.id).to_owned()),
            ModType::Nemesis | ModType::NemesisExt => PatchSource::Nemesis(nemesis_dir(data_dir, is_vfs, item).into()),
        };
        PatchMod { label: mod_label(item), source }
    });
    let user_patch = uses_user_patch(settings).then(|| PatchMod {
        label: "User Patch".to_owned(),
        source: PatchSource::Nemesis(user_patch_mod_dir(settings.current_output_dir())),
    });
    mods.chain(user_patch).collect()
}

/// The name and the code, by which it is found in the mod list. e.g. `Character Behaviors Enhanced (zcbe)`
fn mod_label(ModItem { id, name, .. }: &ModItem) -> String {
    let code = code_of(id);
    match name.trim() {
        "" => code.to_owned(),
        name => format!("{name} ({code})"),
    }
}

/// The mod code, or the namespace of a FNIS mod.
///
/// e.g. `zcbe` or `D:/mods/a/Nemesis_Engine/mod/zcbe` -> `zcbe`
fn code_of(id: &str) -> &str {
    id.rsplit(['/', '\\']).next().unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, mod_type: ModType, enabled: bool) -> ModItem {
        ModItem { enabled, id: id.to_owned(), name: String::new(), mod_type, site: String::new(), priority: 1 }
    }

    #[test]
    fn the_user_patch_loads_after_every_mod() {
        let mut mods = [item("a", ModType::Nemesis, true), item("b", ModType::Nemesis, false)];
        mods[0].priority = 3;
        mods[1].priority = 7;
        assert_eq!(user_patch_priority(&mods), 8);
        assert_eq!(user_patch_priority(&[]), 0);
    }

    #[test]
    fn a_mod_is_told_by_its_name_and_code() {
        let mut nemesis = item("D:/mods/Nemesis/Nemesis_Engine/mod/zcbe", ModType::Nemesis, true);
        assert_eq!(mod_label(&nemesis), "zcbe");
        nemesis.name = "Character Behaviors Enhanced".to_owned();
        assert_eq!(mod_label(&nemesis), "Character Behaviors Enhanced (zcbe)");
    }

    #[test]
    fn only_enabled_mods_are_merged_with_the_ids_the_merger_expects() {
        let mods = [
            item("aaaa", ModType::Nemesis, true),
            item("bbbb", ModType::NemesisExt, true),
            item("cccc", ModType::Fnis, true),
            item("off", ModType::Nemesis, false),
        ];

        let vfs = format!("{:?}", to_patches("D:/Data", true, &mods));
        assert!(vfs.contains("D:/Data/Nemesis_Engine/mod/aaaa"), "{vfs}");
        assert!(vfs.contains("D:/Data/Nemesis_EngineExt/mod/bbbb"), "{vfs}");
        assert!(!vfs.contains("off"), "{vfs}");
        assert!(vfs.contains("D:/Data/meshes/actors/character/animations/cccc"), "{vfs}");

        let manual = format!("{:?}", to_patches("D:/Data", false, &mods));
        assert!(!manual.contains("D:/Data"), "{manual}");
    }
}
