// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod fonts;
pub(crate) mod theme;
mod ui;

use gui_shared::{log::LOG_FILENAME, settings};
// NOTE: We want to enable the internal `default-features`, but We also want to silence the linter, so We're using a dummy here.
// `wgpu` is a direct dependency only on Linux (see Cargo.toml).
#[cfg(all(feature = "wgpu", target_os = "linux"))]
use wgpu as _;
// Only for its features (see Cargo.toml).
#[cfg(target_os = "linux")]
use winit as _;

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub(crate) const APP_TITLE: &str = concat!("D Merge v", env!("CARGO_PKG_VERSION"));

/// Application entry point.
///
/// # Errors
/// Returns an error if the native GUI cannot be started.
fn main() -> Result<(), eframe::Error> {
    let (settings, err) = match settings::Settings::load() {
        Ok(s) => (s, None),
        Err(e) => (settings::Settings::default(), Some(e)),
    };

    let _ =
        tracing_rotation::global::init_with_level(settings.log.dir_path.as_str(), LOG_FILENAME, 5, settings.log.level);

    std::panic::set_hook(Box::new(|info| {
        tracing::error!(?info);
    }));

    if let Some(err) = err {
        tracing::error!("[Settings loader] {err}\nFallback to default");
    } else {
        tracing::info!("[Settings loader] Loaded settings.json");
    };

    let options = create_native_options(&settings);
    let transparent = options.viewport.transparent.unwrap_or(false);
    eframe::run_native(
        APP_TITLE,
        options,
        Box::new(|cc| {
            crate::fonts::setup_fonts(&cc.egui_ctx, &settings.ui.font);
            let theme_manager = crate::theme::setup_theme(&cc.egui_ctx, &settings);
            self::app::paint_other_windows(&cc.egui_ctx);
            let app = self::app::App::new(settings, theme_manager, transparent);
            Ok(Box::new(self::app::router::Root::new(app)))
        }),
    )
}

/// Create native window options.
fn create_native_options(settings: &settings::Settings) -> eframe::NativeOptions {
    let (icon_rgba, [icon_width, icon_height]) = gui_shared::d_merge_icon();

    // A surface cannot gain an alpha channel later, so create it with one even for the
    // wallpaper, which covers it: another backdrop then applies at once.
    // Not on Linux, to avoid NoGlutinConfigs on systems without an alpha visual, nor for wgpu
    // (opt-in) unless asked for: see the renderer below.
    let transparent = !cfg!(target_os = "linux")
        && (settings.ui.backdrop != settings::ui::WindowBackdrop::Wallpaper || !cfg!(feature = "wgpu"));
    eframe::NativeOptions {
        // Some Windows wgpu surfaces only support opaque composition. Glow can use DWM.
        renderer: if transparent && cfg!(windows) { eframe::Renderer::Glow } else { Default::default() },
        viewport: egui::ViewportBuilder {
            title: Some(APP_TITLE.to_string()),
            app_id: Some("D Merge".to_string()),
            position: Some(egui::Pos2::new(settings.ui.window.pos_x, settings.ui.window.pos_y)),
            transparent: Some(transparent),
            maximized: Some(settings.ui.window.maximized),
            inner_size: Some(egui::vec2(settings.ui.window.width, settings.ui.window.height)),
            resizable: Some(true),
            icon: Some(std::sync::Arc::new(egui::IconData { rgba: icon_rgba, width: icon_width, height: icon_height })),
            ..Default::default()
        },
        ..Default::default()
    }
}
