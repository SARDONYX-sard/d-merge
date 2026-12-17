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
    strengths: [u32; 3],
}

fn upload(ctx: &egui::Context, image: &DynamicImage) -> TextureHandle {
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    ctx.load_texture("background", ColorImage::from_rgba_unmultiplied(size, &rgba), TextureOptions::LINEAR)
}

impl Background {
    fn new(ctx: &egui::Context, image: &DynamicImage) -> Self {
        let original = upload(ctx, image);
        Self {
            thumbnail: image.thumbnail(640, 640),
            pictures: Pictures { window: original.clone(), panel: original.clone(), menu: original.clone(), original },
            strengths: [0; 3],
        }
    }

    fn update(&mut self, ctx: &egui::Context, p: &Palette) {
        let Pictures { original, window, panel, menu } = &mut self.pictures;
        for ((slot, key), strength) in
            [window, panel, menu].into_iter().zip(&mut self.strengths).zip([p.window_blur, p.panel_blur, p.menu_blur])
        {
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
            Ok(image) => self.background = Some(Background::new(ctx, &image)),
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
        paint_background(self.background_pictures().as_ref(), ctx, self.backdrop());
    }
}

pub(super) fn paint_background(pictures: Option<&Pictures>, ctx: &egui::Context, backdrop: Backdrop) {
    let transparent = backdrop != Backdrop::Wallpaper;
    let pictures = if transparent { None } else { pictures };
    frost::set_menu_picture(ctx, pictures.map(|p| p.menu.clone()));
    frost::set_picture(ctx, pictures.map(|p| (p.window.clone(), p.panel.clone(), 1.0)));
    let rect = chrome::paint_window(
        ctx,
        &chrome::Surface { backdrop, transparent, custom_frame: false, image: pictures.map(|p| (&p.original, 1.0)) },
    );
    // With no wallpaper to sample, the fallback panel would cover the desktop.
    if transparent {
        return;
    }
    // All page panels share one continuous pane, including the navigation and status bars.
    frost::paint_surface(&ctx.layer_painter(egui::LayerId::background()), rect, egui::CornerRadius::ZERO);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_window_only_paints_the_glass_tint() {
        let ctx = egui::Context::default();
        let palette = Palette::dark();
        Palette::install(&ctx, palette, palette, 1.0);
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {
            let bg = Background::new(&ctx, &DynamicImage::new_rgba8(16, 16));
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
    fn blur_cache_updates_only_the_changed_material_and_zero_restores_original() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {
            let mut bg = Background::new(&ctx, &DynamicImage::new_rgba8(16, 16));
            let mut p = Palette::dark();
            bg.update(&ctx, &p);
            let before = bg.pictures.clone();
            p.menu_blur = 2.0;
            bg.update(&ctx, &p);
            assert_eq!(before.panel.id(), bg.pictures.panel.id());
            assert_eq!(before.window.id(), bg.pictures.window.id());
            assert_ne!(before.menu.id(), bg.pictures.menu.id());
            p.menu_blur = 0.0;
            bg.update(&ctx, &p);
            assert_eq!(before.original.id(), bg.pictures.menu.id());
        });
        output.textures_delta.clear();
    }
}
