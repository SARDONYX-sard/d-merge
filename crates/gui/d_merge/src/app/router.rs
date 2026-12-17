//! Instant page switching. Page state lives in App.

use gui_shared::{i18n::I18nKey, settings::ui::Page};

use crate::{
    app::App,
    ui::glass::{Button, Icon},
};

/// The eframe entry point for navigation and shared windows.
pub(crate) struct Root {
    app: App,
}

impl Root {
    pub(crate) const fn new(app: App) -> Self {
        Self { app }
    }

    fn ui_page_nav(&mut self, ui: &mut egui::Ui) {
        let panel = egui::Panel::top("page_nav").frame(App::panel_frame());
        panel.show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.set_row_height(34.0);
                for page in Page::ALL {
                    let label = self.app.i18n.t(match page {
                        Page::Patch => I18nKey::PagePatch,
                        Page::Convert => I18nKey::PageConvert,
                        Page::Hkanno => I18nKey::PageHkanno,
                        Page::PatchEditor => I18nKey::PagePatchEditor,
                    });
                    let tab =
                        Button::selectable(self.app.settings.ui.page == page, label).min_size(egui::vec2(58.0, 34.0));
                    if ui.add(tab).clicked() {
                        self.app.settings.ui.page = page;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let settings = Button::new(self.app.i18n.t(I18nKey::SettingsButton))
                        .glyph(Icon::Settings)
                        .min_size(egui::vec2(0.0, 32.0));
                    if ui.add(settings).clicked() {
                        self.app.show_settings ^= true;
                    }
                    self.app.ui_theme_box(ui);
                });
            });
        });
    }
}

impl eframe::App for Root {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        self.app.apply_backdrop(&ctx, frame);
        self.app.frame_begin(&ctx);

        self.ui_page_nav(ui);
        // NOTE: Bottom panels must be registered before the central area.
        self.app.ui_notification(ui);

        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| match self.app.settings.ui.page {
            Page::Patch => self.app.ui_patch_page(ui),
            Page::PatchEditor => self.app.ui_patch_editor_page(ui),
            Page::Hkanno => self.app.ui_hkanno_page(ui),
            Page::Convert => self.app.ui_convert_page(ui),
        });
        self.app.ui_user_patch_window(&ctx);
        if let Some(page) = self.app.pending_page.take() {
            self.app.settings.ui.page = page;
        }

        self.app.frame_end(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.app.transparent { [0.0; 4] } else { [0.0, 0.0, 0.0, 1.0] }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.app.on_exit();
    }
}
