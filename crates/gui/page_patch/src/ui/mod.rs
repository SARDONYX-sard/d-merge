//! Drawing of the patch page. The logic is in the modules next to this directory.

mod bottom_panel;
mod conflicts;
mod health;
mod label_ext;
mod mod_list;
mod options;
pub(crate) mod popups;
mod settings_ext;
mod table_body;
mod tabs;
mod templates;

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
        view.ui_bottom_panel(ui);
        view.ui_mod_list(ui); // the central panel must be the last one
        view.ui_conflict_window(ui.ctx());
        view.ui_settings_extra_window(ui.ctx());
        view.ui_templates_window(ui.ctx());
        view.ui_health_window(ui.ctx());
        view.page.first_frame = false;
    }
}

#[cfg(test)]
mod tests {
    use egui::{Rect, pos2, vec2};
    use gui_shared::{
        i18n::I18nMap,
        settings::pages::patch::{OptionsView, PatchSettings},
    };

    use super::*;

    struct Shown {
        ctx: egui::Context,
        runtime: tokio::runtime::Runtime,
        page: PatchPage,
        settings: PatchSettings,
        size: egui::Vec2,
    }

    impl Shown {
        fn new(size: egui::Vec2) -> Self {
            let ctx = egui::Context::default();
            let palette = egui_glass::Palette::dark();
            egui_glass::Palette::install(&ctx, palette, palette, 1.0);
            ctx.all_styles_mut(|style| style.animation_time = 0.0);

            let page = PatchPage { first_frame: false, ..Default::default() }; // It would read the mod list.
            let mut settings = PatchSettings::default();
            *settings.current_skyrim_data_dir_mut() = r"D:\mods\*".to_owned();
            *settings.current_output_dir_mut() = r"D:\output".to_owned();
            let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
            Self { ctx, runtime, page, settings, size }
        }

        /// With the options in the popup of their button.
        fn collapsed(size: egui::Vec2) -> Self {
            let mut page = Self::new(size);
            page.settings.options_view = OptionsView::Collapsed;
            page
        }

        /// The texts drawn after `events`, each with where it is seen.
        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, Rect)> {
            let screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, self.size));
            let input = egui::RawInput { screen_rect, events, ..Default::default() };
            let Self { ctx, runtime, page, settings, .. } = self;
            let mut output = ctx.run_ui(input, |ui| {
                let ctx = PatchPageCtx {
                    panel_frame: egui::Frame::NONE,
                    settings,
                    i18n: &I18nMap::default(),
                    runtime,
                    log: &mut Default::default(),
                    notify: &mut Default::default(),
                    show_log_window: &Default::default(),
                };
                page.ui(ui, ctx);
            });
            output.textures_delta.clear();
            let texts = output.shapes.into_iter().filter_map(|shape| match shape.shape {
                egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.visual_bounding_rect())),
                _ => None,
            });
            texts.collect()
        }

        /// The texts once all have their places.
        fn texts(&mut self) -> Vec<(String, Rect)> {
            (0..3).map(|_| self.frame(Vec::new())).last().unwrap()
        }

        fn click(&mut self, pos: egui::Pos2) {
            for pressed in [true, false] {
                let (button, modifiers) = (egui::PointerButton::Primary, egui::Modifiers::NONE);
                let press = egui::Event::PointerButton { pos, button, pressed, modifiers };
                self.frame(vec![egui::Event::PointerMoved(pos), press]);
            }
        }
    }

    fn find(texts: &[(String, Rect)], start: &str) -> Option<Rect> {
        texts.iter().find(|(text, _)| text.starts_with(start)).map(|(_, rect)| *rect)
    }

    #[test]
    fn all_buttons_are_on_screen_and_apart() {
        for size in [vec2(1437.0, 900.0), vec2(1000.0, 700.0), vec2(800.0, 600.0)] {
            let mut page = Shown::collapsed(size);
            let texts = page.texts();
            let names = ["Skyrim Data dir", "Output dir", "Options", "Log", "More", "Clear", "Patch"];
            let rects = names.map(|name| find(&texts, name).unwrap_or_else(|| panic!("{name}: {texts:?}")));
            for (index, rect) in rects.iter().enumerate() {
                let screen = Rect::from_min_size(pos2(0.0, 0.0), size);
                assert!(screen.contains_rect(*rect), "{size}: {} {rect}", names[index]);
                assert!(rects[..index].iter().all(|other| !other.intersects(*rect)), "{size}: {}", names[index]);
            }
        }
    }

    #[test]
    fn a_usual_window_has_one_row_above_the_list() {
        let mut page = Shown::collapsed(vec2(1437.0, 900.0));
        let texts = page.texts();
        let middle = |name| find(&texts, name).unwrap_or_else(|| panic!("{name}: {texts:?}")).center().y;
        let row = middle("Execution mode");
        for name in ["Output format", "SkyrimSE", "Options"] {
            assert!((middle(name) - row).abs() < 2.0, "{name}: {} {row}", middle(name));
        }
        // It is above its path, in the same row.
        let label = middle("Skyrim Data dir");
        assert!((label - row).abs() < egui_widgets::PathRow::HEIGHT / 2.0, "{label} {row}");
    }

    #[test]
    fn options_open_below_their_button_until_a_click_beside_them() {
        let mut page = Shown::collapsed(vec2(1437.0, 900.0));
        let button = find(&page.texts(), "Options").unwrap();
        page.click(button.center());

        let texts = page.texts();
        let option = |name| find(&texts, name).unwrap_or_else(|| panic!("{name}: {texts:?}"));
        let (first, last) = (option("Parser"), option("Auto run"));
        assert!(button.bottom() < first.top() && first.bottom() < last.top(), "from top to bottom");
        assert!(last.right() < 1437.0);

        page.click(last.center());
        page.click(option("Lenient").center());
        assert!(page.settings.behavior.auto_run);
        assert!(find(&page.texts(), "Auto run").is_some(), "open after a choice");
        page.click(pos2(300.0, 600.0)); // In the mod list.
        assert!(find(&page.texts(), "Auto run").is_none());
    }

    #[test]
    fn options_are_above_the_list_until_they_are_collapsed() {
        for size in [vec2(1437.0, 900.0), vec2(800.0, 600.0)] {
            let mut page = Shown::new(size);
            let texts = page.texts();
            assert!(find(&texts, "Options").is_none(), "{size}: {texts:?}");
            let option = |name| find(&texts, name).unwrap_or_else(|| panic!("{size}: {name}: {texts:?}"));
            let names = [
                "Output dir",
                "Expand",
                "Collapse",
                "Parser",
                "Strict",
                "Lenient",
                "Gen FNIS.esp",
                "Arm fix",
                "Apply User Patch",
                "Auto remove meshes",
                "Debug output",
                "Health Check",
                "Auto run",
            ];
            let rects = names.map(option);
            for (index, rect) in rects.iter().enumerate() {
                assert!(Rect::from_min_size(pos2(0.0, 0.0), size).contains_rect(*rect), "{size}: {}", names[index]);
                assert!(rects[..index].iter().all(|other| !other.intersects(*rect)), "{size}: {}", names[index]);
                assert!(rect.height() < 15.0, "{size}: {} is on one line: {rect}", names[index]);
            }
            assert!(option("Output dir").bottom() < option("Expand").top());
            assert!(option("Auto run").bottom() < option("Priority").top(), "the list is below them");

            page.click(option("Auto run").center());
            assert!(page.settings.behavior.auto_run);

            page.click(option("Collapse").center());
            let texts = page.texts();
            assert!(find(&texts, "Auto run").is_none(), "{texts:?}");

            let button = find(&texts, "Options").unwrap();
            page.click(button.center());
            let expanded = find(&page.texts(), "Expand").unwrap();
            page.click(expanded.center());
            let texts = page.texts();
            assert!(find(&texts, "Options").is_none() && find(&texts, "Auto run").is_some(), "{texts:?}");
        }
    }

    #[test]
    fn the_templates_window_goes_from_the_game_to_the_output_to_the_button() {
        let mut page = Shown::new(vec2(1437.0, 900.0));
        page.page.templates = crate::templates::Templates::ready();
        page.page.templates.window.is_open = true;

        let texts = page.texts();
        // The page has the same labels: those of the window are drawn after them.
        let top = |name: &str| {
            let text = texts.iter().rfind(|(text, _)| text.starts_with(name));
            text.unwrap_or_else(|| panic!("{name}: {texts:?}")).1.top()
        };
        assert!(texts.iter().filter(|(text, _)| text.starts_with("Output dir")).count() == 2, "{texts:?}");
        assert!(top("Skyrim Data dir") < top("Output dir") && top("Output dir") < top("Make"), "{texts:?}");
    }

    #[test]
    fn the_log_menu_opens_above_its_button_and_closes_by_a_click_beside_it() {
        let mut page = Shown::new(vec2(1437.0, 900.0));
        let button = find(&page.texts(), "Log").unwrap();
        page.click(button.center());

        let texts = page.texts();
        let level = find(&texts, "Log Level").unwrap_or_else(|| panic!("{texts:?}"));
        assert!(level.bottom() < button.top() && level.left() < button.right(), "{level} {button}");

        page.click(pos2(700.0, 500.0));
        assert!(find(&page.texts(), "Log Level").is_none());
    }

    #[test]
    fn the_patch_button_is_in_the_middle() {
        let mut page = Shown::new(vec2(1437.0, 900.0));
        let patch = find(&page.texts(), "Patch").unwrap();
        assert!((patch.center().x - 1437.0 / 2.0).abs() < 20.0, "but for its icon: {patch}");
    }
}
