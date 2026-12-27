//! The window of the templates: where they are, and from which Skyrim to make them. The logic is in
//! [`crate::templates`].

use egui_widgets::{
    PathRow,
    glass::{Button, GlassWindow, Icon},
};
use gui_shared::i18n::I18nKey;

use super::{
    PatchView,
    options::{PATH_ACTIONS, auto_detect_button},
};

/// At first. The width shows the hint on one line and long paths in full; a smaller viewport limits it.
const WINDOW_SIZE: [f32; 2] = [1190.0, 300.0];

impl PatchView<'_> {
    /// It shows up by itself if no Skyrim was found at the first start.
    ///
    /// ```text
    /// The templates are made from the behaviors of the game ..
    /// [Templates]  [./assets/templates           ]        [Select]
    /// [Skyrim Dir] [D:\Steam\..\Data            ] [Auto] [Select]
    /// This is not the `Data` directory of Skyrim ..               <- why it failed
    /// [Make]
    /// ```
    pub(super) fn ui_templates_window(&mut self, ctx: &egui::Context) {
        if self.page.templates.is_working() {
            return;
        }
        let mut is_open = self.page.templates.window.is_open;
        let window = GlassWindow::new("templates", self.ctx.i18n.t(I18nKey::TemplatesSelectLabel));
        let [width, height] = WINDOW_SIZE;
        let make = window.size(width, height).show(ctx, &mut is_open, |ui| self.templates_form(ui));

        self.page.templates.window.is_open = is_open;
        if make == Some(true) {
            self.page.templates.remake(self.ctx.settings);
        }
    }

    /// Returns whether to make them.
    fn templates_form(&mut self, ui: &mut egui::Ui) -> bool {
        let i18n = self.ctx.i18n;
        ui.label(i18n.t(I18nKey::TemplatesSelectHint));
        ui.add_space(8.0);
        self.template_dir_row(ui);
        ui.add_space(3.0);
        self.game_dir_row(ui);
        ui.add_space(8.0);

        let window = &self.page.templates.window;
        if !window.error.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &window.error);
            ui.add_space(8.0);
        }

        // Not while something reads them.
        let is_read = self.page.run.is_running() || self.page.conflicts.is_scanning();
        let button = Button::new(i18n.t(I18nKey::TemplatesMakeButton)).glyph(Icon::Layers).primary();
        ui.add_enabled(!is_read && !window.data_dir.trim().is_empty(), button).clicked()
    }

    /// Where they are. A directory being typed is used after `Enter`, or to make them.
    fn template_dir_row(&mut self, ui: &mut egui::Ui) {
        let i18n = self.ctx.i18n;
        let window = &mut self.page.templates.window;
        let row = PathRow::new(i18n.t(I18nKey::TemplatesDirLabel), i18n.t(I18nKey::SelectButton), PATH_ACTIONS)
            .open_hover(i18n.t(I18nKey::OpenSelectedPathHover))
            .hint(Some("./assets/templates"))
            .show_with(ui, &mut window.template_dir, |ui| {
                auto_detect_button(ui, false, i18n);
            });

        if let Some(error) = row.open_error {
            self.ctx.notify.error(error);
        }
        if row.picked || row.submitted {
            window.apply_template_dir(self.ctx.settings);
        }
    }

    /// The Skyrim to make them from. To choose one makes nothing yet.
    fn game_dir_row(&mut self, ui: &mut egui::Ui) {
        let i18n = self.ctx.i18n;
        let window = &mut self.page.templates.window;
        let mut auto = false;
        let row = PathRow::new(i18n.t(I18nKey::SkyrimDataDirLabel), i18n.t(I18nKey::SelectButton), PATH_ACTIONS)
            .open_hover(i18n.t(I18nKey::OpenSelectedPathHover))
            .show_with(ui, &mut window.data_dir, |ui| auto = auto_detect_button(ui, true, i18n));

        if let Some(error) = row.open_error {
            self.ctx.notify.error(error);
        }
        if auto && !window.detect(self.ctx.settings) {
            self.ctx.notify.error(i18n.t(I18nKey::NotifyErrWindowsRegistryNotFound).to_owned());
        }
    }
}
