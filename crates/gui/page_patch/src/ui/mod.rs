//! Drawing of the patch page. The logic is in the modules next to this directory.

mod bottom_panel;
mod conflicts;
mod label_ext;
mod mod_list;
mod options;
mod settings_ext;
mod table_body;

use crate::{PatchPage, PatchPageCtx};

/// The page and what it borrowed for this frame, for the panels to draw from.
struct PatchView<'a> {
    page: &'a mut PatchPage,
    ctx: PatchPageCtx<'a>,
}

impl PatchPage {
    /// Draws the page into the router's page area.
    ///
    /// Panel order matters (egui lays panels out in registration order):
    /// top panels -> bottom panel -> central mod list.
    pub fn ui(&mut self, ui: &mut egui::Ui, ctx: PatchPageCtx<'_>) {
        // Here, not in `poll`: the shortcut must not fire while typing on another page.
        if ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::R)) {
            self.fetch_mods(ctx.settings);
        }

        let mut view = PatchView { page: self, ctx };
        view.ui_top_options(ui);
        view.ui_paths(ui);
        view.ui_bottom_panel(ui);
        view.ui_mod_list(ui); // the central panel must be the last one
        view.ui_conflict_window(ui.ctx());
        view.ui_settings_extra_window(ui.ctx());
        view.page.first_frame = false;
    }
}

#[cfg(test)]
mod tests {
    use gui_shared::{
        i18n::{I18nKey as K, I18nMap},
        settings::DataMode,
    };

    use super::*;

    #[test]
    fn patch_controls_are_reachable_without_eliding_labels() {
        let i18n = I18nMap::new();
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let import_export = format!("{}/{}", i18n.t(K::PandoraImportLabel), i18n.t(K::PandoraExportLabel));
        let labels = [
            i18n.t(K::VfsMode),
            i18n.t(K::ManualMode),
            i18n.t(K::AutoRun),
            i18n.t(K::UserPatchApply),
            i18n.t(K::NormalizeButton),
            i18n.t(K::ConflictScan),
            i18n.t(K::UserPatchTitle),
            &import_export,
        ];
        for width in [1280.0, 1400.0, 1024.0, 880.0] {
            let ctx = egui::Context::default();
            let p = egui_glass::Palette::dark();
            egui_glass::Palette::install(&ctx, p, p, 1.0);
            let mut page = PatchPage { first_frame: false, ..Default::default() };
            page.list_message.info("No mods found (0.01 s)");
            let mut settings = gui_shared::settings::pages::patch::PatchSettings::default();
            settings.behavior.mode = DataMode::Vfs;
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 800.0));
            let mut seen = Vec::new();
            let mut first_y = None;
            let mut last_y = None;
            for frame in 0..8 {
                let mut input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
                input.events.push(egui::Event::PointerMoved(egui::pos2(100.0, 16.0)));
                if frame == 4 {
                    input.events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(-width, 0.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let mut output = ctx.run_ui(input, |ui| {
                    page.ui(
                        ui,
                        PatchPageCtx {
                            panel_frame: egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 2)),
                            settings: &mut settings,
                            i18n: &i18n,
                            runtime: &runtime,
                            log: &mut Default::default(),
                            notify: &mut Default::default(),
                            show_log_window: &Default::default(),
                        },
                    );
                });
                output.textures_delta.clear();
                // Check the settled layout at both ends of the single options row.
                if frame != 3 && frame != 7 {
                    continue;
                }
                for clipped in output.shapes {
                    if let egui::Shape::Text(t) = clipped.shape
                        && !t.galley.elided
                        && clipped.clip_rect.expand(1.0).contains_rect(t.visual_bounding_rect())
                    {
                        let label = t.galley.text();
                        if label == i18n.t(K::VfsMode) {
                            first_y = Some(t.visual_bounding_rect().center().y);
                        } else if label == i18n.t(K::AutoRun) {
                            last_y = Some(t.visual_bounding_rect().center().y);
                        }
                        seen.push(label.to_owned());
                    }
                }
            }
            for label in labels {
                assert!(seen.iter().any(|text| text == label), "{width}: {label} missing or clipped: {seen:?}");
            }
            assert!((first_y.unwrap() - last_y.unwrap()).abs() < 5.0, "{width}: options wrapped");
            if cfg!(target_os = "windows") {
                assert!(seen.iter().any(|text| text == i18n.t(K::AutoDetectButton)), "{width}: Auto Detect");
            }
        }
    }
}
