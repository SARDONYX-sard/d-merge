use egui_glass::Palette;
use gui_shared::settings::ui::theme::{Rgba, Theme};

use crate::ui::theme::ThemePreset;

/// A theme setup routine that runs only once before the GUI app is launched
pub(crate) fn setup_theme(
    ctx: &egui::Context,
    settings: &gui_shared::settings::Settings,
) -> crate::ui::theme::ThemeManager {
    let theme_manager = crate::ui::theme::ThemeManager::new(
        &settings.ui.custom_theme.themes_dir,
        settings.ui.custom_theme.selected_theme.as_deref(),
    );
    set_theme(ctx, &settings.ui, theme_manager.editing.as_ref());

    theme_manager
}

pub(crate) fn set_theme(
    ctx: &egui::Context,
    ui: &gui_shared::settings::ui::UiSettings,
    theme_preset: Option<&ThemePreset>,
) {
    let opacity = ui.glass_opacity.clamp(0.0, 2.0);
    let palette = match ui.theme {
        Theme::System => return Palette::install(ctx, Palette::light(), Palette::dark(), opacity),
        Theme::Dark => Palette::dark(),
        Theme::Light => Palette::light(),
        Theme::Custom => {
            if let Some(preset) = theme_preset {
                crate::ui::theme::apply(preset, ctx, opacity);
                return;
            }
            Palette::dark()
        }
    };
    Palette::install(ctx, palette, palette, opacity);
}

/// Conversion between configuration colors and egui colors.
pub(crate) trait EguiColorExt {
    /// Converts to an [`egui::Color32`].
    fn to_egui_color32(self) -> egui::Color32;

    /// Converts from an [`egui::Color32`].
    fn from_egui_color32(color: egui::Color32) -> Self;
}

impl EguiColorExt for Rgba {
    fn to_egui_color32(self) -> egui::Color32 {
        egui::Color32::from_rgba_unmultiplied(self.r, self.g, self.b, self.a)
    }

    fn from_egui_color32(color: egui::Color32) -> Self {
        let [r, g, b, a] = color.to_srgba_unmultiplied();
        Self::new(r, g, b, a)
    }
}
