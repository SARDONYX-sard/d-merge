//! Edit the shared Glass palette and optional egui overrides.
mod cache;
mod preset;

use gui_shared::{fs::open_existing_dir_or_ancestor, settings::ui::theme::*};

use crate::{
    theme::EguiColorExt as _,
    ui::{
        glass::{Button, Checkbox, ComboBox, Label, Palette, Slider, TextEdit},
        notify::Notification,
        theme::cache::ThemeCache,
    },
};

pub(crate) type ThemePreset = gui_shared::settings::ui::theme::ThemePreset<Palette>;

// ─── Widget-state tab ────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WidgetTab {
    Noninteractive,
    Inactive,
    Hovered,
    Active,
    Open,
}

impl WidgetTab {
    const ALL: &'static [Self] = &[Self::Noninteractive, Self::Inactive, Self::Hovered, Self::Active, Self::Open];

    const fn label(self) -> &'static str {
        match self {
            Self::Noninteractive => "Noninteractive",
            Self::Inactive => "Inactive",
            Self::Hovered => "Hovered",
            Self::Active => "Active",
            Self::Open => "Open",
        }
    }
}

// ─── ThemeManager ─────────────────────────────────────────────────────────────

/// Egui window for browsing, applying, editing, and saving theme presets.
///
/// Holds an `Arc<ThemeCache>` so it shares the same loaded-preset pool with
/// the rest of the application.  The caller is responsible for calling
/// [`show`](Self::show) every frame and applying the returned changes.
pub(crate) struct ThemeManager {
    /// Shared preset cache.
    pub(crate) cache: ThemeCache,

    /// Sorted preset names snapshotted from the cache at construction and
    /// after every `reload_dir`.  Stored locally so the combo-box can iterate
    /// them without re-acquiring the `RwLock` every frame.
    names: Vec<String>,

    /// Index into `names` for the combo-box.
    selected_index: usize,

    /// The preset currently shown in the editor.
    ///
    /// Populated by `Load`; mutated in real-time by the color pickers.
    /// `None` until the user (or the boot path) loads a preset.
    pub(crate) editing: Option<ThemePreset>,

    /// Buffer for the save-as name field.
    save_name: String,

    /// Selected tab in the Widgets section.
    widget_tab: WidgetTab,

    /// Non-fatal status message (shown for one or two seconds, then cleared).
    status: Notification,
}

impl ThemeManager {
    /// Create the window state.
    pub(crate) fn new(themes_dir: impl Into<std::path::PathBuf>, selected: Option<&str>) -> Self {
        let themes_dir = themes_dir.into();
        let cache = cache::ThemeCache::new(&themes_dir);
        // If we don't fall back to a default theme, we won't be able to edit anything when the Theme directory is empty.
        let preset = selected
            .and_then(|name| cache.get(name).ok())
            .unwrap_or_else(|| preset::from_glass(crate::theme::dark_palette()));

        let names = cache.names();
        let selected_index = names.iter().position(|n| Some(n.as_str()) == selected).unwrap_or(0);

        Self {
            cache,
            names,
            selected_index,
            editing: Some(preset),
            save_name: selected.unwrap_or("Custom").to_string(),
            widget_tab: WidgetTab::Noninteractive,
            status: Notification::default(),
        }
    }

    /// Name that is currently selected in the combo-box.
    pub(crate) fn selected_name(&self) -> Option<&str> {
        self.names.get(self.selected_index).map(String::as_str)
    }

    fn load_by_name(&mut self, name: &str) -> bool {
        match self.cache.get(name) {
            Ok(preset) => {
                self.save_name = name.to_string();
                self.editing = Some(preset);
                self.status.clear();
                self.status.success(format!("Loaded theme: {name}"));
                true
            }
            Err(e) => {
                self.status.error(format!("Load failed: {e}"));
                false
            }
        }
    }

    fn load_selected(&mut self) -> bool {
        self.names.get(self.selected_index).cloned().is_some_and(|name| self.load_by_name(&name))
    }

    fn save_current(&mut self) -> bool {
        let name = self.save_name.trim();
        if name.is_empty() || name.contains(['/', '\\', ':']) || matches!(name, "." | "..") {
            self.status.error("Enter a theme file name.");
            return false;
        }
        self.save_name = name.to_owned();
        let Some(editing) = &mut self.editing else {
            self.status.error("Nothing to save — load a preset first.");
            return false;
        };

        if let Some(palette) = &editing.palette {
            editing.glass = preset::from_palette(palette);
        }
        let preset = editing.clone();

        match self.cache.save(self.save_name.clone(), preset) {
            Ok(_) => {
                // Refresh the local name snapshot in case a new entry was added.
                self.names = self.cache.names();
                self.selected_index = self.names.iter().position(|n| n == &self.save_name).unwrap_or(0);
                self.status.success(format!("Saved \"{}\".", self.save_name));
                true
            }
            Err(e) => {
                self.status.error(format!("Save failed: {e}"));
                false
            }
        }
    }

    fn reload_dir(&mut self) {
        let selected_name = self.selected_name().map(str::to_owned);

        self.cache.reload_dir();
        self.names = self.cache.names();

        // re select
        self.selected_index =
            selected_name.as_deref().and_then(|name| self.names.iter().position(|n| n == name)).unwrap_or(0);

        self.status.success("Directory reloaded.");
    }

    // ── UI ───────────────────────────────────────────────────────────────

    /// Draw the theme editor window.
    ///
    /// Returns `Some(name)` when the caller should persist a new
    /// `selected_theme` in `settings.json` **and** re-apply the visuals.
    /// Returns `None` on frames with no actionable change.
    pub(crate) fn show(&mut self, ctx: &egui::Context, open: &mut bool) -> Option<SettingsUpdate> {
        let mut update: Option<SettingsUpdate> = None;

        egui_glass::GlassWindow::new("theme_editor", "Theme Editor").size(450.0, 510.0).show(ctx, open, |ui| {
            update = self.ui_contents(ui);
        });

        update
    }

    fn ui_contents(&mut self, ui: &mut egui::Ui) -> Option<SettingsUpdate> {
        let mut visuals_changed = false;
        let mut selection_changed = false;

        egui::Grid::new("theme_manager_grid").num_columns(2).spacing([8.0, 8.0]).show(ui, |ui| {
            // ── Preset row ────────────────────────────────────────────────────────
            if ui.add(Button::new("Preset:")).on_hover_text("Open themes directory").clicked()
                && let Err(err) = open_existing_dir_or_ancestor(&self.cache.dir)
            {
                self.status.error(err);
            }
            ui.horizontal(|ui| {
                let names = &self.names;
                if ComboBox::from_id_salt("theme_preset_combo")
                    .width(220.0)
                    .search_hint("Search...")
                    .show_index(ui, &mut self.selected_index, names.len(), |i| names.get(i).map_or("", String::as_str))
                    .changed()
                {
                    selection_changed = self.load_selected();
                }

                if ui.add(Button::new("Load")).clicked() {
                    selection_changed = self.load_selected();
                }

                if ui.add(Button::new("⟳")).on_hover_text("Reload themes directory").clicked() {
                    self.reload_dir();
                }
            });
            ui.end_row();

            // ── Save-as row ───────────────────────────────────────────────────────
            ui.add(Label::new("Save as:"));
            ui.horizontal(|ui| {
                ui.add(TextEdit::singleline(&mut self.save_name).desired_width(220.0));

                if ui.add(Button::new("Save")).clicked() {
                    selection_changed = self.save_current();
                }
            });
            ui.end_row();

            // ── Status bar ────────────────────────────────────────────────────────
            ui.label("Status: ");
            let color = self.status.color.resolve(ui.visuals());
            ui.colored_label(color, &self.status.message);
            ui.end_row();
        });

        ui.separator();

        // ── Editor sections (only shown when a preset is loaded) ──────────────
        if let Some(editing) = &mut self.editing {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if let Some(palette) = &mut editing.palette {
                    let before = *palette;
                    if egui_widgets::glass::palette_editor(ui, palette) {
                        preset::update_colors(before, palette);
                        visuals_changed = true;
                    }
                    editing.visuals.dark_mode = palette.dark;
                }
                ui.separator();
                egui::CollapsingHeader::new("Base egui visuals").default_open(false).show(ui, |ui| {
                    visuals_changed |= visuals_ui(ui, &mut editing.visuals);
                });

                ui.add_space(4.0);

                egui::CollapsingHeader::new("Base widget visuals").default_open(false).show(ui, |ui| {
                    let tabs: Vec<_> = WidgetTab::ALL.iter().map(|&tab| (tab, tab.label())).collect();
                    egui_glass::widgets::tabs(ui, "widget_states", &mut self.widget_tab, &tabs);
                    ui.separator();

                    let wvc = match self.widget_tab {
                        WidgetTab::Noninteractive => &mut editing.visuals.widgets.noninteractive,
                        WidgetTab::Inactive => &mut editing.visuals.widgets.inactive,
                        WidgetTab::Hovered => &mut editing.visuals.widgets.hovered,
                        WidgetTab::Active => &mut editing.visuals.widgets.active,
                        WidgetTab::Open => &mut editing.visuals.widgets.open,
                    };
                    visuals_changed |= widget_visuals_ui(ui, wvc);
                });
            });
        } else {
            ui.add(Label::new("Select a preset and press Load."));
        }

        // ── Derive update signal ──────────────────────────────────────────────
        if visuals_changed || selection_changed {
            let selected_name = self.selected_name().filter(|_| selection_changed).map(str::to_owned);

            Some(SettingsUpdate { selected_name, preset: self.editing.clone() })
        } else {
            None
        }
    }
}

/// Payload returned from [`ThemeManager::show`] when something changed.
pub(crate) struct SettingsUpdate {
    /// New value for `CustomTheme::selected_theme` (persist to settings.json).
    pub(crate) selected_name: Option<String>,

    /// Current preset snapshot, ready to apply to `egui::Context`.
    /// `None` when nothing has been loaded yet.
    pub(crate) preset: Option<ThemePreset>,
}

// ─── Section UIs ─────────────────────────────────────────────────────────────

fn visuals_ui(ui: &mut egui::Ui, v: &mut VisualsConfig) -> bool {
    let mut changed = false;

    egui::Grid::new("visuals_grid").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        ui.add(Label::new("Disabled alpha"));
        changed |= ui.add(Slider::new(&mut v.disabled_alpha, 0.0..=1.0)).changed();
        ui.end_row();

        ui.add(Label::new("Button frame"));
        changed |= ui.add(Checkbox::without_text(&mut v.button_frame)).changed();
        ui.end_row();

        ui.add(Label::new("Striped"));
        changed |= ui.add(Checkbox::without_text(&mut v.striped)).changed();
        ui.end_row();

        ui.add(Label::new("Slider trailing fill"));
        changed |= ui.add(Checkbox::without_text(&mut v.slider_trailing_fill)).changed();
        ui.end_row();

        ui.add(Label::new("Window corner radius"));
        changed |= ui.add(Slider::new(&mut v.window_corner_radius, 0..=24)).changed();
        ui.end_row();

        ui.add(Label::new("Menu corner radius"));
        changed |= ui.add(Slider::new(&mut v.menu_corner_radius, 0..=24)).changed();
        ui.end_row();

        for (label_, rgba) in [
            ("Window fill", &mut v.window_fill),
            ("Panel fill", &mut v.panel_fill),
            ("Faint bg", &mut v.faint_bg_color),
            ("Extreme bg", &mut v.extreme_bg_color),
            ("Code bg", &mut v.code_bg_color),
            ("Hyperlink", &mut v.hyperlink_color),
            ("Warn fg", &mut v.warn_fg_color),
            ("Error fg", &mut v.error_fg_color),
        ] {
            ui.add(Label::new(label_));
            changed |= rgba_edit(ui, rgba);
            ui.end_row();
        }

        ui.add(Label::new("Override text"));
        if let Some(c) = v.override_text_color.as_mut() {
            let mut clear = false;

            ui.horizontal(|ui| {
                changed |= rgba_edit(ui, c);

                if ui.add(Button::new("X").small()).clicked() {
                    clear = true;
                }
            });

            if clear {
                v.override_text_color = None;
                changed = true;
            }
        } else if ui.add(Button::new("+ Set").small()).clicked() {
            v.override_text_color = Some(Rgba::new(255, 255, 255, 255));
            changed = true;
        }
        ui.end_row();

        ui.add(Label::new("Text edit bg"));
        if let Some(c) = v.text_edit_bg_color.as_mut() {
            let mut clear = false;

            ui.horizontal(|ui| {
                changed |= rgba_edit(ui, c);

                if ui.add(Button::new("X").small()).clicked() {
                    clear = true;
                }
            });

            if clear {
                v.text_edit_bg_color = None;
                changed = true;
            }
        } else if ui.add(Button::new("+ Set").small()).clicked() {
            v.text_edit_bg_color = Some(Rgba::new(255, 255, 255, 255));
            changed = true;
        }
        ui.end_row();

        ui.add(Label::new("Window stroke"));
        changed |= stroke_edit(ui, &mut v.window_stroke);
        ui.end_row();
    });

    changed
}

fn widget_visuals_ui(ui: &mut egui::Ui, w: &mut WidgetVisualsConfig) -> bool {
    let mut changed = false;

    egui::Grid::new("widget_grid").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        ui.add(Label::new("bg fill"));
        changed |= rgba_edit(ui, &mut w.bg_fill);
        ui.end_row();

        ui.add(Label::new("weak bg fill"));
        changed |= rgba_edit(ui, &mut w.weak_bg_fill);
        ui.end_row();

        ui.add(Label::new("bg stroke"));
        changed |= stroke_edit(ui, &mut w.bg_stroke);
        ui.end_row();

        ui.add(Label::new("fg stroke"));
        changed |= stroke_edit(ui, &mut w.fg_stroke);
        ui.end_row();

        ui.add(Label::new("corner radius"));
        changed |= ui.add(Slider::new(&mut w.corner_radius, 0..=24)).changed();
        ui.end_row();
    });

    changed
}

// ─── Primitive editors ────────────────────────────────────────────────────────

fn rgba_edit(ui: &mut egui::Ui, rgba: &mut Rgba) -> bool {
    let mut color = rgba.to_egui_color32();

    let changed = ui.color_edit_button_srgba(&mut color).changed();

    if changed {
        *rgba = Rgba::from_egui_color32(color);
    }

    changed
}

fn stroke_edit(ui: &mut egui::Ui, stroke: &mut StrokeConfig) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        changed |= ui.add(Slider::new(&mut stroke.width, 0.0..=4.0)).changed();
        changed |= rgba_edit(ui, &mut stroke.color);
    });
    changed
}

// ─── Integration helpers ──────────────────────────────────────────────────────

/// Apply this preset to an egui `Context`.
pub(crate) fn apply(preset: &ThemePreset, ctx: &egui::Context, opacity: f32) {
    let visuals = preset::to_egui_visuals(&preset.visuals);
    let mut palette = preset.palette.unwrap_or_else(|| preset::palette(&preset.glass, visuals.dark_mode));
    palette.glass = palette.glass.gamma_multiply(opacity);
    let (panel, window) = (visuals.panel_fill, visuals.window_fill);
    palette.install_over(ctx, visuals);
    // Glass installs its own defaults over both sets of visuals.
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ctx.style_mut_of(theme, |style| {
            style.visuals.panel_fill = panel;
            style.visuals.window_fill = window;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_material_and_colors_survive_a_fresh_cache() {
        let dir = std::env::temp_dir().join(format!(
            "dmerge-palette-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir(&dir).unwrap();
        let mut editor = ThemeManager::new(&dir, None);
        let palette = Palette {
            menu_blur: 4.5,
            panel_blur: 0.0,
            window_blur: 24.0,
            panel_opacity: 0.73,
            menu_opacity: 0.6,
            menu_radius: 7,
            wall4: egui::Color32::RED,
            warn: egui::Color32::BLUE,
            ..Palette::light()
        };
        let editing = editor.editing.as_mut().unwrap();
        editing.palette = Some(palette);
        editing.visuals.dark_mode = palette.dark;
        assert!(editor.save_current());
        let fresh = ThemeManager::new(&dir, Some("Custom"));
        let restored = fresh.editing.unwrap();
        std::fs::remove_file(dir.join("Custom.json")).unwrap();
        std::fs::remove_dir(dir).unwrap();
        assert_eq!(restored.palette, Some(palette));
        let ctx = egui::Context::default();
        apply(&restored, &ctx, 1.0);
        assert_eq!(ctx.global_style().visuals.override_text_color, Some(palette.text));
    }

    #[test]
    fn switching_base_keeps_custom_colors_and_updates_inherited_ones() {
        let original = Palette { wall3: egui::Color32::GREEN, ..crate::theme::dark_palette() };
        let mut edited = Palette { dark: false, ..original };
        preset::update_colors(original, &mut edited);
        assert_eq!(edited, Palette { wall3: original.wall3, ..Palette::light() });
    }

    #[test]
    fn bundled_themes_apply_visuals_before_glass() {
        let cache = ThemeCache::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("themes"));
        let ctx = egui::Context::default();
        assert!(!cache.names().is_empty());
        for name in cache.names() {
            let preset = cache.get(&name).unwrap();
            let p = preset.palette.unwrap();
            apply(&preset, &ctx, 1.0);
            let style = ctx.global_style();
            let v = &style.visuals;
            assert_eq!(v.code.bg_color, preset.visuals.code_bg_color.to_egui_color32(), "{name}");
            assert_eq!(v.disabled_alpha.to_bits(), preset.visuals.disabled_alpha.to_bits(), "{name}");
            assert_eq!(v.panel_fill, preset.visuals.panel_fill.to_egui_color32(), "{name}");
            assert_eq!(v.window_fill, preset.visuals.window_fill.to_egui_color32(), "{name}");
            assert_eq!(v.hyperlink_color, p.link(), "{name}");
            let base_accent = if p.dark { crate::theme::dark_palette() } else { Palette::light() }.accent;
            assert!(p.accent == base_accent || p.link() == p.accent, "{name}: a theme's own accent is its link");
            assert_eq!(v.widgets.inactive.weak_bg_fill, p.control, "{name}");
            assert!(p.control.a() < 255 && p.fill.a() < 255 && p.fill2.a() < 255, "{name}");
        }
    }
}
