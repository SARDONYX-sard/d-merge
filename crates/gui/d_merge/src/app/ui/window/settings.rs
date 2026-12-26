//! The settings window: in tabs, what the app looks like, its log, and what it is.
//!
//! ```text
//! ┌ Settings ─────────────────────────────────┐
//! │ [Display] [Log] [About]                    │
//! │ Display: language, font, background        │
//! │ Log:     its level, where it is            │
//! │ About:   version, links, bug report        │
//! └────────────────────────────────────────────┘
//! ```

use std::path::{Path, PathBuf};

use egui_widgets::HoverMarkdown as _;
use gui_shared::{
    fs::open_existing_dir_or_ancestor,
    i18n::{I18nKey, I18nMap},
    settings::ui::FontMode,
};

use crate::{
    app::App,
    ui::glass::{Button, ComboBox, Slider, Switch, TextEdit},
};

const GRID_SPACING: [f32; 2] = [8.0, 6.0];

/// A tab of the settings window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SettingsTab {
    /// The language, the font, the background.
    #[default]
    Display,
    Log,
    /// The version, the links, the bug report.
    About,
}

impl SettingsTab {
    /// In the order of the tabs.
    const ALL: [Self; 3] = [Self::Display, Self::Log, Self::About];
}

/// A section's title in a tab.
fn section_title(ui: &mut egui::Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(title).strong().size(18.0));
    ui.add_space(4.0);
}

fn section_separator(ui: &mut egui::Ui) {
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
}

impl App {
    /// Renders the settings window anchored to the viewport centre.
    pub(crate) fn ui_settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            self.languages.clear(); // listed again when the window opens
            return;
        }
        // Owned: the content borrows `self` mutably.
        let title = self.i18n.t(I18nKey::SettingsButton).to_owned();
        let mut open = true;
        egui_glass::GlassWindow::new("settings", title).modal(0.8).show(ctx, &mut open, |ui| {
            let tabs = [I18nKey::SettingsDisplayLabel, I18nKey::LoggingTitleLabel, I18nKey::SettingsAboutLabel];
            let items = SettingsTab::ALL.map(|tab| (tab, self.i18n.t(tabs[tab as usize])));
            egui_glass::widgets::tabs(ui, "settings_tabs", &mut self.settings_tab, &items);
            ui.add_space(8.0);

            egui::ScrollArea::vertical().id_salt("settings_window_scroll").show(ui, |ui| match self.settings_tab {
                SettingsTab::Display => self.ui_display_tab(ui),
                SettingsTab::Log => self.ui_log_section(ui),
                SettingsTab::About => self.ui_about_tab(ui),
            });
        });

        self.show_settings &= open;
    }

    /// The language, the font and the background.
    fn ui_display_tab(&mut self, ui: &mut egui::Ui) {
        section_title(ui, self.i18n.t(I18nKey::I18nTitleLabel));
        self.ui_translation_section(ui);
        section_separator(ui);

        section_title(ui, self.i18n.t(I18nKey::FontTitleLabel));
        self.ui_font_section(ui);
        section_separator(ui);

        section_title(ui, self.i18n.t(I18nKey::BackgroundTitleLabel));
        self.ui_background_section(ui);
    }

    /// What the app is, and where to report a bug.
    fn ui_about_tab(&self, ui: &mut egui::Ui) {
        self.ui_help_info(ui);
        section_separator(ui);

        section_title(ui, self.i18n.t(I18nKey::BugReportTitleLabel));
        self.ui_bug_report(ui);
    }

    fn ui_help_info(&self, ui: &mut egui::Ui) {
        let rows = [
            ("D Merge Version:", env!("CARGO_PKG_VERSION"), None),
            (
                self.i18n.t(I18nKey::ChangeLogLabel),
                "CHANGELOG.md",
                Some(concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/CHANGELOG.md")),
            ),
            (
                self.i18n.t(I18nKey::ModTestStatusLabel),
                "test_status.md",
                Some(concat!(
                    env!("CARGO_PKG_REPOSITORY"),
                    "/blob/",
                    env!("CARGO_PKG_VERSION"),
                    "/docs/test_status.md"
                )),
            ),
            (
                self.i18n.t(I18nKey::SourceCodeLabel),
                "GitHub",
                Some(concat!(env!("CARGO_PKG_REPOSITORY"), "/tree/", env!("CARGO_PKG_VERSION"))),
            ),
            (
                self.i18n.t(I18nKey::LicenseLabel),
                env!("CARGO_PKG_LICENSE"),
                Some(concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/", env!("CARGO_PKG_VERSION"), "/LICENSE")),
            ),
            (self.i18n.t(I18nKey::AuthorLabel), env!("CARGO_PKG_AUTHORS"), None),
        ];

        egui::Grid::new("help_info_grid").num_columns(2).spacing(GRID_SPACING).show(ui, |ui| {
            for (label, value, url) in rows {
                ui.label(label);

                match url {
                    Some(url) => ui.hyperlink_to(value, url).on_hover_text(url),
                    None => ui.label(value),
                };
                ui.end_row();
            }
        });
    }

    fn ui_bug_report(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .add(Button::new(self.i18n.t(I18nKey::IssueReportButton)))
                .on_hover_markdown(self.i18n.t(I18nKey::IssueReportHover))
                .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl {
                    url: self.settings.pages.patch.create_issue_link(env!("CARGO_PKG_VERSION")),
                    new_tab: true,
                });
            }

            const ISSUE_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues");
            ui.hyperlink_to(self.i18n.t(I18nKey::BugReportSeeIssues), ISSUE_URL).on_hover_text(ISSUE_URL);
        });
    }

    fn ui_font_section(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("font_grid").num_columns(2).spacing(GRID_SPACING).show(ui, |ui| {
            ui.label(self.i18n.t(I18nKey::FontModeLabel)).on_hover_markdown(self.i18n.t(I18nKey::FontModeHover));
            let modes = [
                (FontMode::Default, self.i18n.t(I18nKey::FontModeDefault)),
                (FontMode::System, self.i18n.t(I18nKey::FontModeSystem)),
                (FontMode::File, self.i18n.t(I18nKey::FileLabel)),
            ];
            let font_mode = &mut self.settings.ui.font.mode; // disjoint field from `self.i18n`
            let mut index = modes.iter().position(|(m, _)| m == font_mode).unwrap_or(0);
            let mode_changed =
                ComboBox::from_id_salt("font_mode").show_index(ui, &mut index, modes.len(), |i| modes[i].1).changed();
            if mode_changed {
                *font_mode = modes[index].0;
            }
            ui.end_row();

            match self.settings.ui.font.mode {
                FontMode::Default => {
                    if mode_changed {
                        self.apply_font(ui.ctx());
                    }
                }
                FontMode::System => {
                    ui.label(self.i18n.t(I18nKey::FontFamily));
                    let fonts = crate::fonts::font_families();
                    let name = &mut self.settings.ui.font.name;
                    let mut index = fonts.iter().position(|f| f == name).unwrap_or(usize::MAX);
                    let name_changed = ComboBox::from_id_salt("font_family")
                        .search_hint(format!("{}...", self.i18n.t(I18nKey::SearchLabel)))
                        .show_index(ui, &mut index, fonts.len(), |i| fonts.get(i).map_or("", String::as_str))
                        .changed();
                    if name_changed {
                        name.clone_from(&fonts[index]);
                    }
                    ui.end_row();

                    if mode_changed || name_changed {
                        self.apply_font(ui.ctx());
                    }
                }
                FontMode::File => {
                    // NOTE: File mode is applied only on reload/pick, never per keystroke.
                    if path_row(ui, &self.i18n, &mut self.settings.ui.font.path, &FONT_ROW) {
                        self.apply_font(ui.ctx());
                    }
                }
            }
        });
    }

    fn ui_log_section(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("log_grid").num_columns(2).spacing(GRID_SPACING).show(ui, |ui| {
            if path_row(ui, &self.i18n, &mut self.settings.log.dir_path, &LOG_ROW) {
                self.reload_log();
            }
        });
    }

    fn ui_translation_section(&mut self, ui: &mut egui::Ui) {
        use gui_shared::locale;

        if self.languages.is_empty() {
            self.languages = locale::languages(&locale::dirs(&self.settings.ui.i18n_dir));
        }
        egui::Grid::new("i18n_grid").num_columns(2).spacing(GRID_SPACING).show(ui, |ui| {
            ui.label(self.i18n.t(I18nKey::LanguageLabel)).on_hover_markdown(self.i18n.t(I18nKey::LanguageLabelHover));
            let system = format!("{} ({})", self.i18n.t(I18nKey::LanguageSystem), locale::system_language());
            // A chosen language whose file is gone keeps its name, though it is no choice.
            let mut index = match self.settings.ui.language.as_str() {
                locale::SYSTEM => 0,
                chosen => self.languages.iter().position(|l| l == chosen).map_or(usize::MAX, |i| i.saturating_add(1)),
            };
            let changed = ComboBox::from_id_salt("language")
                .show_index(ui, &mut index, self.languages.len().saturating_add(1), |i| match i.checked_sub(1) {
                    None => system.as_str(),
                    Some(i) => self.languages.get(i).map_or(self.settings.ui.language.as_str(), String::as_str),
                })
                .changed();
            if changed {
                self.settings.ui.language =
                    index.checked_sub(1).map_or_else(|| locale::SYSTEM.to_owned(), |i| self.languages[i].clone());
                self.load_language();
            }
            ui.end_row();

            if path_row(ui, &self.i18n, &mut self.settings.ui.i18n_dir, &I18N_ROW) {
                // Another directory may have other languages.
                self.languages.clear();
                self.load_language();
            }

            ui.label("English:");
            if ui
                .add(Button::new(self.i18n.t(I18nKey::I18nWriteNewJsonButton)))
                .on_hover_markdown(self.i18n.t(I18nKey::I18nWriteNewJsonHover))
                .clicked()
            {
                self.write_new_i18n();
            }
            ui.end_row();
        });
    }

    fn ui_background_section(&mut self, ui: &mut egui::Ui) {
        #[cfg(any(windows, target_os = "macos"))]
        {
            use gui_shared::settings::ui::WindowBackdrop;
            let choices = [
                (WindowBackdrop::Wallpaper, self.i18n.t(I18nKey::BackgroundBackdropWallpaper)),
                (WindowBackdrop::Clear, self.i18n.t(I18nKey::BackgroundBackdropClear)),
                (WindowBackdrop::Blur, egui_glass::Backdrop::Blur.label()),
                #[cfg(windows)]
                (WindowBackdrop::Mica, "Mica"),
            ];
            ui.horizontal(|ui| {
                ui.label(self.i18n.t(I18nKey::BackgroundBackdropLabel))
                    .on_hover_markdown(self.i18n.t(I18nKey::BackgroundBackdropHover));
                let backdrop = &mut self.settings.ui.backdrop;
                let mut index = choices.iter().position(|(b, _)| b == backdrop).unwrap_or(0);
                if ComboBox::from_id_salt("window_backdrop")
                    .show_index(ui, &mut index, choices.len(), |i| choices[i].1)
                    .changed()
                {
                    *backdrop = choices[index].0;
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label(self.i18n.t(I18nKey::BackgroundGlassOpacityLabel));
            if ui.add(Slider::new(&mut self.settings.ui.glass_opacity, 0.0..=2.0)).changed() {
                crate::theme::set_theme(ui.ctx(), &self.settings.ui, self.theme_manager.editing.as_ref());
            }
        });
        if self.backdrop() != egui_glass::Backdrop::Wallpaper {
            return;
        }
        egui::Grid::new("background_grid").num_columns(2).spacing(GRID_SPACING).show(ui, |ui| {
            if path_row(ui, &self.i18n, &mut self.settings.ui.background_image.path, &BACKGROUND_ROW) {
                self.settings.ui.background_image.enabled = true;
                self.reload_background(ui.ctx());
            }

            ui.add(Switch::new(
                &mut self.settings.ui.background_image.enabled,
                self.i18n.t(I18nKey::BackgroundImageEnabled),
            ))
            .on_hover_markdown(self.i18n.t(I18nKey::BackgroundImageEnabledHover));
            ui.end_row();
        });
    }

    fn apply_font(&mut self, ctx: &egui::Context) {
        let Err(err) = crate::fonts::set_fonts(ctx, &self.settings.ui.font) else {
            return;
        };
        match err {
            crate::fonts::FontError::Warn(msg) => {
                tracing::warn!(msg);
                self.notify.warn(msg);
            }
            crate::fonts::FontError::Error(msg) => {
                tracing::error!(msg);
                self.notify.error(msg);
            }
        }
    }

    fn reload_log(&mut self) {
        let dir = Path::new(self.settings.log.dir_path.as_str());
        if let Err(err) = tracing_rotation::global::change_log_path(dir, gui_shared::log::LOG_FILENAME) {
            tracing::error!(%err);
            self.notify.error(format!("Failed to reload log: {err}"));
        } else {
            self.update_log_dir();
            tracing::info!("Log file rotated.");
            self.notify.success("Log file rotated.".to_string());
        }
    }

    /// Shows the UI in the language of the settings: English if there is no file for it.
    pub(crate) fn load_language(&mut self) {
        use gui_shared::locale;

        self.locale_file =
            locale::LocaleFile::find(&locale::dirs(&self.settings.ui.i18n_dir), &self.settings.ui.language);
        self.i18n = I18nMap::new();
        self.read_locale_file();
    }

    /// Reads the translation in use again if its file changed.
    pub(crate) fn reload_language_if_changed(&mut self, now: f64) {
        if self.locale_file.as_mut().is_some_and(|file| file.changed(now)) {
            self.read_locale_file();
        }
    }

    /// A file that can't be read, e.g. half saved, leaves the texts as they are.
    fn read_locale_file(&mut self) {
        let Some(file) = &self.locale_file else { return };
        match file.read() {
            Ok(i18n) => self.i18n = i18n,
            Err(err) => {
                tracing::error!(%err);
                self.notify.error(format!("Failed to load the translation: {err}"));
            }
        }
    }

    fn write_new_i18n(&mut self) {
        let dirs = gui_shared::locale::dirs(&self.settings.ui.i18n_dir);
        let mut dialog = gui_shared::rfd::FileDialog::new()
            .set_title("Save a translation")
            .set_file_name("en.json")
            .add_filter("translation", &["json"]);
        if let Some(dir) = dirs.iter().find(|dir| dir.is_dir()) {
            dialog = dialog.set_directory(dir);
        }

        if let Some(path) = dialog.save_file() {
            match I18nMap::save(&path) {
                Ok(()) => {
                    // It may be a new language.
                    self.languages.clear();
                    self.notify.success(format!("OK. Wrote {}", path.display()));
                }
                Err(err) => self.notify.error(err.to_string()),
            }
        }
    }
}

enum Picker {
    File { filter: &'static str, exts: &'static [&'static str], fallback_dir: &'static str },
    Folder,
}

/// Declarative description of a path row. All `const`, so no allocation at all.
struct PathRow {
    label: I18nKey,
    reload_hover: I18nKey,
    picker: Picker,
}

const FONT_ROW: PathRow = PathRow {
    label: I18nKey::FontFileLabel,
    reload_hover: I18nKey::FontReloadHover,
    picker: Picker::File { filter: "font", exts: &["ttc", "ttf", "tto"], fallback_dir: "C:/Windows/Fonts" },
};
const LOG_ROW: PathRow =
    PathRow { label: I18nKey::LogDirPathLabel, reload_hover: I18nKey::LogReloadHover, picker: Picker::Folder };
const I18N_ROW: PathRow =
    PathRow { label: I18nKey::I18nDirLabel, reload_hover: I18nKey::I18nDirReloadHover, picker: Picker::Folder };
const BACKGROUND_ROW: PathRow = PathRow {
    label: I18nKey::BackgroundImageLabel,
    reload_hover: I18nKey::BackgroundImageReloadHover,
    picker: Picker::File { filter: "image", exts: &["png", "jpg", "jpeg"], fallback_dir: "." },
};

/// `[label][ text edit ][Select][Reload][Clear]`
///
/// Returns `true` if the target should be reloaded (reload clicked or a new path picked).
/// Like `egui::Response::clicked`, the caller consumes it immediately at the call site.
fn path_row(ui: &mut egui::Ui, i18n: &I18nMap, value: &mut String, row: &PathRow) -> bool {
    fn pick(picker: &Picker, current: &str) -> Option<String> {
        let picked = match picker {
            Picker::File { filter, exts, fallback_dir } => gui_shared::rfd::FileDialog::new()
                .set_directory(start_dir(current, fallback_dir, false))
                .add_filter(*filter, exts)
                .pick_file(),
            Picker::Folder => {
                gui_shared::rfd::FileDialog::new().set_directory(start_dir(current, ".", true)).pick_folder()
            }
        };
        picked.map(|p| p.display().to_string())
    }

    if ui.add(Button::new(i18n.t(row.label))).on_hover_text(i18n.t(I18nKey::OpenSelectedPathHover)).clicked()
        && let Err(err) = open_existing_dir_or_ancestor(Path::new(value.as_str()))
    {
        tracing::error!(err);
    }

    let mut reload = false;
    // Right-to-left: the buttons take their real width first, the text edit gets the rest.
    // So the visual order is `[text edit][Select][Reload][Clear]`.
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        if ui.add(Button::new(i18n.t(I18nKey::ClearButton))).clicked() {
            value.clear();
        }

        if ui.add(Button::new(i18n.t(I18nKey::ReloadButton))).on_hover_markdown(i18n.t(row.reload_hover)).clicked() {
            reload = true;
        }

        if ui.add(Button::new(i18n.t(I18nKey::SelectButton))).clicked()
            && let Some(picked) = pick(&row.picker, value)
        {
            *value = picked;
            reload = true;
        }

        let width = ui.available_width();
        ui.add(TextEdit::singleline(value).desired_width(width));
    });
    ui.end_row();
    reload
}

/// IMPORTANT: Without canonicalizing, rfd cannot set the directory correctly.
fn start_dir(current: &str, fallback: &str, current_is_dir: bool) -> PathBuf {
    let path = Path::new(current);
    let base = if current_is_dir { Some(path) } else { path.parent() };
    base.map_or_else(|| PathBuf::from(fallback), |p| p.canonicalize().unwrap_or_else(|_| p.to_path_buf()))
}
