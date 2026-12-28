//! The panel under the mod list: the patch button in its middle with the result, and the rest on the left.
//!
//! ```text
//! [Log ▲] [More ▲] [Clear]            [   Patch   ] [Health Result] ✖ 5
//! ```

use std::sync::atomic::Ordering;

use egui_widgets::glass::{Button, Icon, MenuItem};
use gui_shared::{fs::open_existing_dir_or_ancestor, i18n::I18nKey, log::LogLevel};

use super::{PatchView, popups, tabs::tabs};

const BUTTON_SIZE: egui::Vec2 = egui::vec2(110.0, 40.0);
/// Wider than the others: it is the main action of the page.
const PATCH_BUTTON_SIZE: egui::Vec2 = egui::vec2(200.0, 40.0);

impl PatchView<'_> {
    pub(super) fn ui_bottom_panel(&mut self, ui: &mut egui::Ui) {
        let panel = egui::Panel::bottom("bottom_panel").frame(self.ctx.panel_frame);
        panel.show(ui, |ui| {
            ui.horizontal(|ui| {
                let middle = ui.max_rect().center().x;
                self.ui_log_menu(ui);
                self.ui_more_menu(ui);
                self.ui_clear_button(ui);

                // In a narrow window it is next to the others.
                let space = middle - PATCH_BUTTON_SIZE.x / 2.0 - ui.cursor().left();
                ui.add_space(space.max(0.0));
                self.ui_patch_button(ui);
                self.ui_health_result(ui);
            });
        });
    }

    /// Clears the notification under this panel.
    fn ui_clear_button(&mut self, ui: &mut egui::Ui) {
        let label = self.ctx.i18n.t(I18nKey::NotificationClearButton);
        if ui.add(Button::new(label).glyph(Icon::X).min_size(BUTTON_SIZE)).clicked() {
            self.ctx.notify.clear();
        }
    }

    /// Disabled while the mod list is read: the merge would be of an old one.
    fn ui_patch_button(&mut self, ui: &mut egui::Ui) {
        let is_fetching = self.page.fetch.is_fetching();
        // A check is a merge too, and there is one at a time.
        let is_busy = is_fetching || self.page.conflicts.is_scanning() || self.page.run.is_running();

        let label = if is_fetching { I18nKey::PatchFetchingButton } else { I18nKey::PatchButton };
        let button = Button::new(self.ctx.i18n.t(label)).glyph(Icon::Layers).min_size(PATCH_BUTTON_SIZE).primary();
        if ui.add_enabled(!is_busy, button).clicked() {
            let ctx = &mut self.ctx;
            self.page.start_merge(ui.ctx(), ctx.settings, ctx.notify, ctx.i18n, ctx.runtime);
        }
    }

    /// `[Log ▲]`: the log window, the directory and the level.
    fn ui_log_menu(&mut self, ui: &mut egui::Ui) {
        let i18n = self.ctx.i18n;
        let mut is_open = self.page.popups.log;
        let button = Button::selectable(is_open, format!("{} {}", i18n.t(I18nKey::LogButton), popups::ABOVE_MARK))
            .glyph(Icon::Logs)
            .min_size(BUTTON_SIZE);
        let button = ui.add(button);

        let mut is_chosen = false;
        popups::above(&button, &mut is_open, |ui| {
            if ui.add(MenuItem::new(i18n.t(I18nKey::LogButton)).glyph(Icon::Logs)).clicked() {
                self.ctx.show_log_window.fetch_xor(true, Ordering::Relaxed);
                is_chosen = true;
            }
            if ui.add(MenuItem::new(i18n.t(I18nKey::LogDir)).glyph(Icon::FolderOpen)).clicked() {
                if let Err(err) = open_existing_dir_or_ancestor(self.ctx.log.dir_path.as_str()) {
                    self.ctx.notify.error(err);
                }
                is_chosen = true;
            }
            ui.separator();
            self.ui_log_level(ui);
        });
        self.page.popups.log = is_open && !is_chosen;
    }

    /// `[More ▲]`: the templates, and import/export. Each opens its window.
    fn ui_more_menu(&mut self, ui: &mut egui::Ui) {
        let i18n = self.ctx.i18n;
        let mut is_open = self.page.popups.more;
        let button = Button::selectable(is_open, format!("{} {}", i18n.t(I18nKey::MoreButton), popups::ABOVE_MARK))
            .glyph(Icon::Toolbox)
            .min_size(BUTTON_SIZE);
        let button = ui.add(button);

        let mut is_chosen = false;
        popups::above(&button, &mut is_open, |ui| {
            let templates = MenuItem::new(i18n.t(I18nKey::TemplatesDirLabel)).glyph(Icon::FolderSearch);
            let hover = |ui: &mut egui::Ui| {
                ui.label(self.page.templates.shown_dir());
                ui.label(i18n.t(I18nKey::TemplatesDirHover));
            };
            if ui.add(templates).on_hover_ui(hover).clicked() {
                self.page.templates.toggle_window(self.ctx.settings);
                is_chosen = true;
            }
            if ui.add(MenuItem::new(super::settings_ext::transfer_label(i18n)).glyph(Icon::FolderSearch)).clicked() {
                self.page.settings_extra_open ^= true;
                is_chosen = true;
            }
        });
        self.page.popups.more = is_open && !is_chosen;
    }

    /// The log level, which takes effect at once.
    fn ui_log_level(&mut self, ui: &mut egui::Ui) {
        const LEVELS: [LogLevel; 5] =
            [LogLevel::Error, LogLevel::Warn, LogLevel::Info, LogLevel::Debug, LogLevel::Trace];

        ui.label(self.ctx.i18n.t(I18nKey::LogLevelLabel));
        if tabs(ui, &mut self.ctx.log.level, LEVELS.map(|level| (level, level.as_str()))) {
            let _ = tracing_rotation::global::change_level(self.ctx.log.level.as_str());
        }
    }
}
