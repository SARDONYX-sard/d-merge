//! The panel under the mod list: log controls and the patch button.

use egui_widgets::glass::{Button, ComboBox, Icon};
use gui_shared::{fs::open_existing_dir_or_ancestor, i18n::I18nKey, log::LogLevel};

use super::PatchView;

impl PatchView<'_> {
    /// Renders the main bottom panel (log controls, patch button).
    ///
    /// The patch button is disabled while a fetch is in progress to prevent
    /// launching a patch against a stale mod list.
    pub(super) fn ui_bottom_panel(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        let panel = egui::Panel::bottom("bottom_panel").frame(self.ctx.panel_frame);

        panel.show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                self.ui_log_level_box(ui);

                self.add_button(ui, ctx, I18nKey::LogDir, |app, _| {
                    if let Err(err) = open_existing_dir_or_ancestor(app.ctx.log.dir_path.as_str()) {
                        app.ctx.notify.error(err);
                    }
                });
                self.add_button(ui, ctx, I18nKey::LogButton, |app, _| {
                    use std::sync::atomic::Ordering;
                    app.ctx.show_log_window.fetch_xor(true, Ordering::Relaxed);
                });
                self.add_button(ui, ctx, I18nKey::NotificationClearButton, |app, _| {
                    app.ctx.notify.clear();
                });

                let is_fetching = self.page.fetch.is_fetching();
                let busy = is_fetching || self.page.conflicts.is_scanning() || self.page.run.is_running();

                // A check is a merge too, and there is one at a time.
                ui.add_enabled_ui(!busy, |ui| {
                    let label = if is_fetching {
                        self.ctx.i18n.t(I18nKey::PatchFetchingButton)
                    } else {
                        self.ctx.i18n.t(I18nKey::PatchButton)
                    };
                    if ui
                        .add(Button::new(label).glyph(Icon::Layers).min_size(egui::vec2(120.0, 40.0)).primary())
                        .clicked()
                    {
                        self.page.start_merge(
                            ui.ctx(),
                            self.ctx.settings,
                            self.ctx.notify,
                            self.ctx.i18n,
                            self.ctx.runtime,
                        );
                    }
                });
                self.ui_health_result(ui);
                self.ui_right_buttons(ui);
            });
        });
    }

    /// `[Templates] [Import/Export]`, at the right end. Each opens its window.
    fn ui_right_buttons(&mut self, ui: &mut egui::Ui) {
        let transfer = self.settings_extra_button();
        let templates = Button::new(self.ctx.i18n.t(I18nKey::TemplatesDirLabel))
            .glyph(Icon::FolderSearch)
            .min_size(egui::vec2(120.0, 40.0));

        let width = transfer.desired_size(ui).x + ui.spacing().item_spacing.x + templates.desired_size(ui).x;
        if ui.available_size_before_wrap().x < width {
            ui.end_row();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(transfer).clicked() {
                self.page.settings_extra_open ^= true;
            }

            let hover = |ui: &mut egui::Ui| {
                ui.label(self.page.templates.shown_dir());
                ui.label(self.ctx.i18n.t(I18nKey::TemplatesDirHover));
            };
            if ui.add(templates).on_hover_ui(hover).clicked() {
                self.page.templates.toggle_window(self.ctx.settings);
            }
        });
    }

    /// Convenience helper: renders a button with a minimum size and calls `f` on click.
    ///
    /// Reduces boilerplate in [`ui_bottom_panel`] where every button follows
    /// the same `add` + `clicked` + closure pattern.
    fn add_button<F>(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, key: I18nKey, f: F)
    where
        F: FnOnce(&mut Self, &egui::Context),
    {
        if ui.add(Button::new(self.ctx.i18n.t(key)).glyph(Icon::Logs).min_size(egui::vec2(120.0, 40.0))).clicked() {
            f(self, ctx);
        }
    }

    /// Renders the log-level combo box.
    ///
    /// Changing the level takes effect immediately by calling
    /// `tracing_rotation::global::change_level`.
    fn ui_log_level_box(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            ui.label(self.ctx.i18n.t(I18nKey::LogLevelLabel));

            const LEVELS: [(LogLevel, &str); 5] = [
                (LogLevel::Error, LogLevel::Error.as_str()),
                (LogLevel::Warn, LogLevel::Warn.as_str()),
                (LogLevel::Info, LogLevel::Info.as_str()),
                (LogLevel::Debug, LogLevel::Debug.as_str()),
                (LogLevel::Trace, LogLevel::Trace.as_str()),
            ];

            let mut index = LEVELS.iter().position(|(level, _)| *level == self.ctx.log.level).unwrap_or(0);
            if ComboBox::from_id_salt("log_level")
                .width(120.0)
                .show_index(ui, &mut index, LEVELS.len(), |i| LEVELS[i].1)
                .changed()
            {
                self.ctx.log.level = LEVELS[index].0;
                let _ = tracing_rotation::global::change_level(self.ctx.log.level.as_str());
            }
        });
    }
}
