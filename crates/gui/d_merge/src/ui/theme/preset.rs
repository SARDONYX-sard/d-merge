//! Serializable application theme definitions.

use gui_shared::settings::ui::theme::{
    GlassColors, Rgba, StrokeConfig, VisualsConfig, WidgetVisualsConfig, WidgetsConfig,
};

use crate::{
    theme::{EguiColorExt, dark_palette},
    ui::glass::Palette,
};

pub(super) fn to_egui_visuals(visual: &VisualsConfig) -> egui::Visuals {
    let mut v = if visual.dark_mode { egui::Visuals::dark() } else { egui::Visuals::light() };

    v.override_text_color = visual.override_text_color.as_ref().map(|c| c.to_egui_color32());
    v.hyperlink_color = visual.hyperlink_color.to_egui_color32();
    v.faint_bg_color = visual.faint_bg_color.to_egui_color32();
    v.extreme_bg_color = visual.extreme_bg_color.to_egui_color32();
    v.text_edit_bg_color = visual.text_edit_bg_color.map(EguiColorExt::to_egui_color32);
    v.code.bg_color = visual.code_bg_color.to_egui_color32();
    v.warn_fg_color = visual.warn_fg_color.to_egui_color32();
    v.error_fg_color = visual.error_fg_color.to_egui_color32();
    v.window_fill = visual.window_fill.to_egui_color32();
    v.panel_fill = visual.panel_fill.to_egui_color32();
    v.window_stroke =
        egui::Stroke { width: visual.window_stroke.width, color: visual.window_stroke.color.to_egui_color32() };
    v.window_corner_radius = visual.window_corner_radius.into();
    v.menu_corner_radius = visual.menu_corner_radius.into();
    v.button_frame = visual.button_frame;
    v.grid.striped = visual.striped;
    v.table.striped = visual.striped;
    v.slider_trailing_fill = visual.slider_trailing_fill;
    v.disabled_alpha = visual.disabled_alpha;

    let map_wvc = |wvc: &WidgetVisualsConfig| egui::style::WidgetVisuals {
        bg_fill: wvc.bg_fill.to_egui_color32(),
        weak_bg_fill: wvc.weak_bg_fill.to_egui_color32(),
        bg_stroke: egui::Stroke { width: wvc.bg_stroke.width, color: wvc.bg_stroke.color.to_egui_color32() },
        fg_stroke: egui::Stroke { width: wvc.fg_stroke.width, color: wvc.fg_stroke.color.to_egui_color32() },
        corner_radius: wvc.corner_radius.into(),
        expansion: 0.0,
    };

    v.widgets.noninteractive = map_wvc(&visual.widgets.noninteractive);
    v.widgets.inactive = map_wvc(&visual.widgets.inactive);
    v.widgets.hovered = map_wvc(&visual.widgets.hovered);
    v.widgets.active = map_wvc(&visual.widgets.active);
    v.widgets.open = map_wvc(&visual.widgets.open);

    v
}

pub(super) fn palette(colors: &GlassColors, dark: bool) -> Palette {
    let base = if dark { dark_palette() } else { Palette::light() };
    let [wall1, wall2, wall3, wall4, wall_base] =
        colors.wallpaper.map_or([base.wall1, base.wall2, base.wall3, base.wall4, base.wall_base], |colors| {
            colors.map(EguiColorExt::to_egui_color32)
        });

    // A theme file stores no link color: a theme with its own accent (e.g. amethyst `#B892FF`)
    // links in that accent (`None`); one with the base accent keeps the base's link.
    let accent = colors.highlight.to_egui_color32();
    let link = if accent == base.accent { base.link } else { None };

    Palette {
        wall1,
        wall2,
        wall3,
        wall4,
        wall_base,
        text: colors.text.to_egui_color32(),
        text2: colors.text2.to_egui_color32(),
        accent,
        link,
        danger: colors.danger.to_egui_color32(),
        control: colors.control.to_egui_color32(),
        line: colors.line.to_egui_color32(),
        line_strong: colors.line_strong.to_egui_color32(),
        glass_strong: colors.glass_strong.to_egui_color32(),
        fill: colors.fill.to_egui_color32(),
        fill2: colors.fill2.to_egui_color32(),
        sel: colors.sel.to_egui_color32(),
        menu_radius: colors.radius.clamp(0.0, 32.0).round() as u8,
        ..base
    }
}

pub(super) fn from_egui_visuals(visuals: &egui::Visuals, disabled_alpha: f32) -> VisualsConfig {
    let map_wvc = |wvc: &egui::style::WidgetVisuals| WidgetVisualsConfig {
        bg_fill: Rgba::from_egui_color32(wvc.bg_fill),
        weak_bg_fill: Rgba::from_egui_color32(wvc.weak_bg_fill),
        bg_stroke: StrokeConfig { width: wvc.bg_stroke.width, color: Rgba::from_egui_color32(wvc.bg_stroke.color) },
        fg_stroke: StrokeConfig { width: wvc.fg_stroke.width, color: Rgba::from_egui_color32(wvc.fg_stroke.color) },
        corner_radius: wvc.corner_radius.sw,
    };

    VisualsConfig {
        dark_mode: visuals.dark_mode,
        override_text_color: visuals.override_text_color.map(Rgba::from_egui_color32),
        hyperlink_color: Rgba::from_egui_color32(visuals.hyperlink_color),
        faint_bg_color: Rgba::from_egui_color32(visuals.faint_bg_color),
        extreme_bg_color: Rgba::from_egui_color32(visuals.extreme_bg_color),
        code_bg_color: Rgba::from_egui_color32(visuals.code.bg_color),
        warn_fg_color: Rgba::from_egui_color32(visuals.warn_fg_color),
        error_fg_color: Rgba::from_egui_color32(visuals.error_fg_color),
        window_fill: Rgba::from_egui_color32(visuals.window_fill),
        panel_fill: Rgba::from_egui_color32(visuals.panel_fill),

        window_stroke: StrokeConfig {
            width: visuals.window_stroke.width,
            color: Rgba::from_egui_color32(visuals.window_stroke.color),
        },

        window_corner_radius: visuals.window_corner_radius.sw,
        menu_corner_radius: visuals.menu_corner_radius.sw,

        button_frame: visuals.button_frame,
        striped: visuals.table.striped,
        slider_trailing_fill: visuals.slider_trailing_fill,
        disabled_alpha,

        widgets: WidgetsConfig {
            noninteractive: map_wvc(&visuals.widgets.noninteractive),
            inactive: map_wvc(&visuals.widgets.inactive),
            hovered: map_wvc(&visuals.widgets.hovered),
            active: map_wvc(&visuals.widgets.active),
            open: map_wvc(&visuals.widgets.open),
        },
        text_edit_bg_color: visuals.text_edit_bg_color.map(Rgba::from_egui_color32),
    }
}

pub(super) fn from_palette(theme: &Palette) -> GlassColors {
    GlassColors {
        text: Rgba::from_egui_color32(theme.text),
        text2: Rgba::from_egui_color32(theme.text2),
        highlight: Rgba::from_egui_color32(theme.accent),
        danger: Rgba::from_egui_color32(theme.danger),
        control: Rgba::from_egui_color32(theme.control),
        line: Rgba::from_egui_color32(theme.line),
        line_strong: Rgba::from_egui_color32(theme.line_strong),
        glass_strong: Rgba::from_egui_color32(theme.glass_strong),
        fill: Rgba::from_egui_color32(theme.fill),
        fill2: Rgba::from_egui_color32(theme.fill2),
        sel: Rgba::from_egui_color32(theme.sel),
        radius: f32::from(theme.menu_radius),
        wallpaper: Some(
            [theme.wall1, theme.wall2, theme.wall3, theme.wall4, theme.wall_base].map(Rgba::from_egui_color32),
        ),
    }
}

/// Rebase unchanged colors when changing mode, retaining deliberate customizations.
pub(super) fn update_colors(before: Palette, palette: &mut Palette) {
    if palette.dark != before.dark {
        let mut old = if before.dark { dark_palette() } else { Palette::light() };
        let mut new = if palette.dark { dark_palette() } else { Palette::light() };
        for ((_, _, current), ((_, _, old), (_, _, new))) in
            palette.colors_mut().into_iter().zip(old.colors_mut().into_iter().zip(new.colors_mut()))
        {
            if *current == *old {
                *current = *new;
            }
        }
    }
    if before.accent != palette.accent && before.sel == palette.sel && before.sel == before.accent.gamma_multiply(0.9) {
        palette.sel = palette.accent.gamma_multiply(0.9);
    }

    // `link` is not among `colors_mut`: rebase it the same way, then let a new accent take
    // over a link that was only the base's, like `palette` does.
    let base_link = |dark: bool| if dark { dark_palette() } else { Palette::light() }.link;
    if palette.dark != before.dark && palette.link == base_link(before.dark) {
        palette.link = base_link(palette.dark);
    }
    if before.accent != palette.accent && before.link == palette.link && palette.link == base_link(palette.dark) {
        palette.link = None;
    }
}

pub(super) fn from_glass(p: Palette) -> super::ThemePreset {
    let visuals = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    super::ThemePreset {
        visuals: from_egui_visuals(&visuals, visuals.disabled_alpha),
        glass: from_palette(&p),
        palette: Some(p),
    }
}
