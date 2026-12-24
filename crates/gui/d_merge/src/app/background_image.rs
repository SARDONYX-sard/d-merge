use egui::{ColorImage, TextureHandle, TextureOptions};
use egui_glass::{Backdrop, Palette, chrome, frost};
use gui_shared::settings::ui::WindowBackdrop;
use image::DynamicImage;

#[derive(Clone)]
pub(super) struct Pictures {
    original: TextureHandle,
    window: TextureHandle,
    panel: TextureHandle,
    menu: TextureHandle,
}

pub(super) struct Background {
    thumbnail: DynamicImage,
    pictures: Pictures,
    blur_keys: [u32; 3],
}

fn upload(ctx: &egui::Context, image: &DynamicImage) -> TextureHandle {
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let pixels = ColorImage::from_rgba_unmultiplied(size, &rgba);
    ctx.load_texture("background", pixels, TextureOptions::LINEAR)
}

impl Background {
    fn new(ctx: &egui::Context, image: DynamicImage) -> Self {
        let original = upload(ctx, &image);
        Self {
            thumbnail: image.thumbnail(640, 640),
            pictures: Pictures { window: original.clone(), panel: original.clone(), menu: original.clone(), original },
            blur_keys: [0; 3],
        }
    }

    fn update(&mut self, ctx: &egui::Context, p: &Palette) {
        let Pictures { original, window, panel, menu } = &mut self.pictures;
        // egui_glass tints each surface when painting it. Keep the wallpaper untinted.
        let layers = [(window, p.window_blur), (panel, p.panel_blur), (menu, p.menu_blur)];
        for ((slot, strength), key) in layers.into_iter().zip(&mut self.blur_keys) {
            let sigma = strength.clamp(0.0, 32.0);
            if *key != sigma.to_bits() {
                *slot = if sigma > 0.0 { upload(ctx, &self.thumbnail.blur(sigma)) } else { original.clone() };
                *key = sigma.to_bits();
            }
        }
    }
}

impl super::App {
    pub(super) const fn backdrop(&self) -> Backdrop {
        if !self.transparent {
            return Backdrop::Wallpaper;
        }
        match self.settings.ui.backdrop {
            WindowBackdrop::Wallpaper => Backdrop::Wallpaper,
            WindowBackdrop::Clear => Backdrop::Clear,
            WindowBackdrop::Blur => Backdrop::Blur,
            WindowBackdrop::Mica => Backdrop::Mica,
        }
    }

    pub(super) fn apply_backdrop(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let palette = Palette::get(ctx);
        let effect = self.backdrop();
        let key = (effect, palette.dark, palette.wall_base);
        if self.applied_backdrop == Some(key) {
            return;
        }
        let clear_previous = self.applied_backdrop.is_some_and(|(last, _, _)| last.is_os());
        self.applied_backdrop = Some(key);
        if (effect.is_os() || clear_previous)
            && let Err(err) = chrome::apply_backdrop(frame, effect, &palette)
        {
            self.notify.warn(format!("{}: {err}", effect.label()));
            self.settings.ui.backdrop = WindowBackdrop::Clear;
        }
    }

    pub(crate) fn reload_background(&mut self, ctx: &egui::Context) {
        let config = &mut self.settings.ui.background_image;
        self.background = None;
        if config.path.is_empty() {
            return;
        }
        match image::open(&config.path) {
            Ok(image) => self.background = Some(Background::new(ctx, image)),
            Err(e) => {
                config.enabled = false;
                tracing::error!(%e);
                self.notify.error(e.to_string());
            }
        }
    }

    pub(super) fn background_pictures(&self) -> Option<Pictures> {
        self.background.as_ref().filter(|_| self.settings.ui.background_image.enabled).map(|b| b.pictures.clone())
    }

    pub(crate) fn paint_background(&mut self, ctx: &egui::Context) {
        if self.backdrop() == Backdrop::Wallpaper && self.settings.ui.background_image.enabled {
            if self.background.is_none() {
                self.reload_background(ctx);
            }
            if let Some(background) = &mut self.background {
                background.update(ctx, &Palette::get(ctx));
            }
        }
        let pictures = self.background_pictures();
        paint_background(pictures.as_ref(), ctx, self.backdrop());
        ctx.data_mut(|data| data.insert_temp(pictures_id(), pictures));
    }
}

/// Where the pictures are kept for the windows other than the main one: see [`paint_other_windows`].
fn pictures_id() -> egui::Id {
    egui::Id::unique("window_background_pictures")
}

/// From now on, every window but the main one (the log, a tab dragged out of an editor's bar) has the main one's
/// background before anything is drawn in it. Its own is transparent.
///
/// Always the wallpaper, or the user's picture: an OS effect goes only on the main window, and without one the
/// window behind would be read through the text.
pub(crate) fn paint_other_windows(ctx: &egui::Context) {
    let paint = |ui: &mut egui::Ui| {
        let ctx = ui.ctx();
        if ctx.viewport_id() != egui::ViewportId::ROOT {
            let pictures = ctx.data(|data| data.get_temp::<Option<Pictures>>(pictures_id())).flatten();
            paint_background(pictures.as_ref(), ctx, Backdrop::Wallpaper);
        }
    };
    ctx.on_begin_pass("window_background", std::sync::Arc::new(paint));
}

fn paint_background(pictures: Option<&Pictures>, ctx: &egui::Context, backdrop: Backdrop) {
    let transparent = backdrop != Backdrop::Wallpaper;
    let pictures = if transparent { None } else { pictures };
    frost::set_menu_picture(ctx, pictures.map(|p| p.menu.clone()));
    frost::set_picture(ctx, pictures.map(|p| (p.window.clone(), p.panel.clone(), 1.0)));
    let rect = chrome::paint_window(
        ctx,
        &chrome::Surface { backdrop, transparent, custom_frame: false, image: pictures.map(|p| (&p.original, 1.0)) },
    );
    // Only a picture needs more to keep the text readable. The painted wallpaper is soft by itself, and a darker pane
    // over it would take the color out of the glass.
    if pictures.is_none() {
        return;
    }
    // All page panels share one continuous pane, including the navigation and status bars.
    let painter = ctx.layer_painter(egui::LayerId::background());
    frost::paint_surface(&painter, rect, egui::CornerRadius::ZERO);
    painter.rect_filled(rect, egui::CornerRadius::ZERO, ctx.global_style().visuals.panel_fill);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_fill_is_above_the_frosted_picture() {
        let ctx = egui::Context::default();
        let palette = Palette::dark();
        Palette::install(&ctx, palette, palette, 1.0);
        let fill = egui::Color32::from_black_alpha(123);
        ctx.global_style_mut(|style| style.visuals.panel_fill = fill);
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {
            let bg = Background::new(&ctx, DynamicImage::new_rgba8(16, 16));
            paint_background(Some(&bg.pictures), &ctx, Backdrop::Wallpaper);
        });
        output.textures_delta.clear();
        let last_rect = output.shapes.iter().rev().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) => Some(rect.fill),
            _ => None,
        });
        assert_eq!(last_rect, Some(fill));
    }

    #[test]
    fn markdown_hover_uses_the_menu_texture() {
        let ctx = egui::Context::default();
        let mut palette = Palette::dark();
        palette.menu_blur = 2.0;
        Palette::install(&ctx, palette, palette, 1.0);
        let mut bg = Background::new(&ctx, DynamicImage::new_rgba8(16, 16));
        bg.update(&ctx, &palette);
        let menu = bg.pictures.menu.id();
        assert_ne!(menu, bg.pictures.window.id());
        let mut found = false;
        for _ in 0..3 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                paint_background(Some(&bg.pictures), &ctx, Backdrop::Wallpaper);
                let label = ui.label("Parser mode");
                egui::Tooltip::for_widget(&label).show(|ui| {
                    egui_widgets::markdown::hover_markdown(ui, "Choose a mode.\n- Strict\n- Lenient");
                });
                crate::app::tooltips::paint_glass(&ctx);
            });
            output.textures_delta.clear();
            found |= ctx
                .tessellate(output.shapes, output.pixels_per_point)
                .iter()
                .any(|p| matches!(&p.primitive, egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id == menu));
        }
        assert!(found);
    }

    #[test]
    fn the_painted_wallpaper_has_only_the_glass_over_it() {
        let ctx = egui::Context::default();
        let palette = crate::theme::dark_palette();
        Palette::install(&ctx, palette, palette, 1.0);
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| paint_background(None, &ctx, Backdrop::Wallpaper));
        output.textures_delta.clear();
        let fills: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) => Some(rect.fill),
                _ => None,
            })
            .collect();
        assert_eq!(fills, [egui::Color32::WHITE, palette.glass]);
    }

    /// A window of its own is opaque from its first frame, whatever draws in it; the main one is left to the app.
    #[test]
    fn a_window_of_its_own_has_the_background() {
        let ctx = egui::Context::default();
        let palette = crate::theme::dark_palette();
        Palette::install(&ctx, palette, palette, 1.0);
        paint_other_windows(&ctx);

        let fills = |viewport| {
            let mut input = egui::RawInput { viewport_id: viewport, ..Default::default() };
            input.viewports.insert(viewport, egui::ViewportInfo::default());
            let mut output = ctx.run_ui(input, |_| {});
            output.textures_delta.clear();
            let fill = |shape: egui::epaint::ClippedShape| match shape.shape {
                egui::Shape::Rect(rect) => Some(rect.fill),
                _ => None,
            };
            output.shapes.into_iter().filter_map(fill).collect::<Vec<_>>()
        };
        assert_eq!(fills(egui::ViewportId::from_hash_of("tab")), [egui::Color32::WHITE, palette.glass]);
        assert_eq!(fills(egui::ViewportId::ROOT), []);
    }

    #[test]
    fn transparent_window_only_paints_the_glass_tint() {
        let ctx = egui::Context::default();
        let palette = Palette::dark();
        Palette::install(&ctx, palette, palette, 1.0);
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {
            let bg = Background::new(&ctx, DynamicImage::new_rgba8(16, 16));
            paint_background(Some(&bg.pictures), &ctx, Backdrop::Clear);
        });
        output.textures_delta.clear();
        let mut tint = false;
        for shape in output.shapes {
            match shape.shape {
                egui::Shape::Rect(rect) => {
                    assert_eq!(rect.fill, palette.glass);
                    assert!(rect.fill.a() < 255);
                    tint = true;
                }
                egui::Shape::Noop => {}
                other => panic!("unexpected background layer: {other:?}"),
            }
        }
        assert!(tint);
    }

    #[test]
    fn blurred_window_preserves_wallpaper_colors_before_glass_is_painted() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.visuals.window_fill = egui::Color32::RED);
        let image = image::RgbaImage::from_pixel(16, 16, image::Rgba([0, 255, 0, 255]));
        let mut bg = Background::new(&ctx, DynamicImage::ImageRgba8(image));
        let palette = Palette::dark();
        let blurred = bg.thumbnail.blur(palette.window_blur).to_rgba8();
        let size = [blurred.width() as usize, blurred.height() as usize];
        let expected = ColorImage::from_rgba_unmultiplied(size, &blurred);
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| bg.update(&ctx, &palette));
        let window = bg.pictures.window.id();
        let actual = output.textures_delta.set.get(&window).and_then(|updates| updates.last()).map(|delta| {
            let egui::ImageData::Color(image) = &delta.image;
            std::sync::Arc::clone(image)
        });
        output.textures_delta.clear();
        assert_ne!(window, bg.pictures.original.id());
        assert!(actual.unwrap().pixels() == expected.pixels());
    }

    #[test]
    fn blur_cache_updates_only_the_changed_material_and_zero_restores_original() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {
            let mut bg = Background::new(&ctx, DynamicImage::new_rgba8(16, 16));
            let mut p = Palette::dark();
            bg.update(&ctx, &p);
            let before = bg.pictures.clone();
            p.menu_blur = 2.0;
            bg.update(&ctx, &p);
            assert_eq!(before.panel.id(), bg.pictures.panel.id());
            assert_eq!(before.window.id(), bg.pictures.window.id());
            assert_ne!(before.menu.id(), bg.pictures.menu.id());
            p.menu_blur = 0.0;
            p.window_blur = 0.0;
            ctx.global_style_mut(|style| style.visuals.window_fill = egui::Color32::RED);
            bg.update(&ctx, &p);
            assert_eq!(before.original.id(), bg.pictures.window.id());
            assert_eq!(before.panel.id(), bg.pictures.panel.id());
            assert_eq!(before.original.id(), bg.pictures.menu.id());
        });
        output.textures_delta.clear();
    }
}
