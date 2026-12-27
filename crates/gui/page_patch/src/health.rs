//! The health check: counts what a merge makes against the limits of the game. See [`behavior_health`].
//!
//! ```text
//! start ─> Merging ── the merge ended ──> Counting ── on another thread ──> report
//!          shows each file it writes      reads the rest of the behaviors
//! ```
//! It is a part of the merge, not a run of its own: the output directory can have been changed by hand since.
use std::sync::{Arc, mpsc};

use behavior_health::{Collector, Report, Sources};
use gui_shared::settings::pages::patch::PatchSettings;

#[derive(Debug, Default)]
pub(crate) struct HealthCheck {
    state: State,
    /// Of the last merge, if that was checked.
    report: Option<Report>,
    /// The window with the result.
    pub(crate) is_open: bool,
}

#[derive(Debug, Default)]
enum State {
    #[default]
    Idle,
    Merging(Arc<Collector>, Sources),
    Counting(mpsc::Receiver<Report>),
}

impl HealthCheck {
    /// A merge is about to start: what it writes is to be shown to the inspector returned, if the check is on.
    /// The last result is gone, as it is not of what is there after this merge.
    pub(crate) fn start(&mut self, settings: &PatchSettings) -> behavior_merge::OutputInspectorFn {
        *self = Self::default();
        if !settings.behavior.health_check {
            return None;
        }

        let collector = Arc::new(Collector::default());
        let sources = Sources {
            template_dir: settings.behavior.template_dir.to_string().into(),
            data_dir: settings.current_skyrim_data_dir().to_owned(),
            mods: crate::run::patch_mods(settings),
            target: crate::run::output_target(settings),
        };
        self.state = State::Merging(Arc::clone(&collector), sources);
        Some(Box::new(move |output| collector.inspect(output)))
    }

    /// Counts in the background, if this merge was to be checked. Also after errors: what fits was written.
    pub(crate) fn on_merge_ended(&mut self, ctx: &egui::Context) {
        let (collector, sources) = match std::mem::take(&mut self.state) {
            State::Merging(collector, sources) => (collector, sources),
            other => {
                self.state = other; // The merge was a conflict check.
                return;
            }
        };

        let (sender, receiver) = mpsc::channel();
        self.state = State::Counting(receiver);
        let ctx = ctx.clone();
        rayon::spawn(move || {
            let report = collector.finish(&sources);
            tracing::info!("{report}");
            let _ = sender.send(report); // No one waits for it: another merge was started.
            ctx.request_repaint();
        });
    }

    /// Takes in the result. Call once per frame.
    pub(crate) fn poll(&mut self) {
        let State::Counting(receiver) = &self.state else { return };
        match receiver.try_recv() {
            Ok(report) => {
                self.report = Some(report);
                self.state = State::Idle;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.state = State::Idle,
        }
    }

    #[inline]
    pub(crate) const fn is_counting(&self) -> bool {
        matches!(self.state, State::Counting(_))
    }

    #[inline]
    pub(crate) const fn report(&self) -> Option<&Report> {
        self.report.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_merge_is_checked_only_if_the_option_is_on() {
        let mut settings = PatchSettings::default();
        let mut health = HealthCheck { report: Some(Report::default()), ..Default::default() };

        assert!(health.start(&settings).is_none());
        assert!(health.report().is_none(), "the last result is of an older merge");

        settings.behavior.health_check = true;
        assert!(health.start(&settings).is_some());
    }

    /// Merges the mods of a settings file into a temporary directory, and prints the result.
    ///
    /// `HEALTH_SETTINGS=<..>/d_merge_settings.json cargo test -p page_patch health_of_a_real_setup -- --ignored --nocapture`
    #[test]
    #[ignore = "local only: needs real mods"]
    fn health_of_a_real_setup() {
        #[derive(serde::Deserialize)]
        struct File {
            pages: Pages,
        }
        #[derive(serde::Deserialize)]
        struct Pages {
            patch: PatchSettings,
        }
        let json = std::fs::read_to_string(std::env::var("HEALTH_SETTINGS").unwrap()).unwrap();
        let File { pages: Pages { patch: mut settings } } = sonic_rs::from_str(&json).unwrap();
        let is_vfs = settings.behavior.mode == gui_shared::settings::pages::patch::behavior::DataMode::Vfs;
        let mods = mod_info::get_all(settings.current_skyrim_data_dir(), is_vfs).unwrap(); // As the app does at the start.
        let mods = gui_shared::settings::pages::patch::mod_item::inherit_reorder_cast(settings.mod_list(), mods);
        for item in mods.iter().filter(|item| item.mod_type == mod_info::ModType::Fnis) {
            println!("FNIS: {} on: {} {} `{}`", item.priority, item.enabled, item.name, item.id);
        }
        *settings.mod_list_mut() = mods;
        let output = std::env::temp_dir().join(format!("d_merge_health_{}", std::process::id()));
        settings.vfs.output_dir = output.display().to_string();
        settings.manual.output_dir = output.display().to_string();
        settings.behavior.auto_remove_meshes = false;
        settings.behavior.enable_debug_output = false;
        settings.behavior.template_dir =
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../../resource/assets/templates").into();

        let (ctx, i18n) = (egui::Context::default(), gui_shared::i18n::I18nMap::default());
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let mut notify = egui_widgets::notify::Notification::default();
        for is_checked in [false, true, false, true] {
            settings.behavior.health_check = is_checked;
            let (mut run, mut health) = (crate::run::PatchRun::default(), HealthCheck::default());

            let start = std::time::Instant::now();
            let inspector = health.start(&settings);
            run.start(&ctx, &settings, &mut notify, &i18n, &runtime, inspector);
            while !run.poll(&mut notify, &i18n) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let merged = start.elapsed();
            health.on_merge_ended(&ctx);
            while health.is_counting() {
                std::thread::sleep(std::time::Duration::from_millis(5));
                health.poll();
            }
            println!("checked: {is_checked}, merge: {merged:?}, with the count: {:?}", start.elapsed());
            if let Some(report) = health.report() {
                println!("{report}");
            }
        }
        std::fs::remove_dir_all(&output).unwrap();
    }

    #[test]
    fn a_conflict_check_does_not_count() {
        let mut health = HealthCheck::default();
        health.on_merge_ended(&egui::Context::default());
        assert!(!health.is_counting());
    }
}
