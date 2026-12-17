//! Selectively import or export patch settings in DMerge or Pandora format.
//!
//! ```text
//! [Import] [Export]
//! [DMerge] [Pandora]
//! Import: [Path........] [Select] [Reload]
//! [Select all] [Select none]
//! [ ] behavior.mode: "vfs"
//!  x  behavior.generate_fnis_esp (invalid or missing)
//! [Import] / [Export] (fixed below the list, enabled by a valid selection)
//! ```
//! Export shows current values before opening the destination dialog.

use egui::Widget as _;
use egui_widgets::{
    HoverMarkdown as _, PathActions, PathRow,
    glass::{Button, Checkbox, ComboBox, Icon, Label},
};
use fast_hash::HashSet;
use gui_shared::{
    i18n::{I18nKey as K, I18nMap},
    settings::pages::patch::support_pandora::{Pandora, PandoraVersion},
};

use super::{PatchView, options::PATH_ACTIONS};

const WINDOW_WIDTH: f32 = 620.0;
const WINDOW_HEIGHT: f32 = 520.0;

fn transfer_label(i18n: &I18nMap) -> String {
    let import_label = i18n.t(K::ImportLabel);
    let export_label = i18n.t(K::ExportLabel);
    format!("{import_label}/{export_label}")
}

fn transfer_window(ctx: &egui::Context, i18n: &I18nMap) -> egui_glass::GlassWindow {
    egui_glass::GlassWindow::new("settings_transfer", transfer_label(i18n))
        .size(WINDOW_WIDTH, WINDOW_HEIGHT.min(ctx.content_rect().height() * 0.9))
}

fn transfer_body(
    ui: &mut egui::Ui,
    label: &str,
    mode: (bool, bool),
    contents: impl FnOnce(&mut egui::Ui) -> bool,
) -> egui::Response {
    let button = Button::new(label).primary();
    let height = (ui.available_height() - button.desired_size(ui).y - ui.spacing().item_spacing.y).max(0.0);
    let enabled = egui::ScrollArea::vertical()
        .id_salt(("transfer_fields", mode))
        .max_height(height)
        .min_scrolled_height(0.0)
        .auto_shrink(false)
        .show(ui, contents)
        .inner;
    ui.add_enabled(enabled, button)
}

#[derive(Clone)]
struct SettingsExtraState {
    /// true: DMerge import/export mode
    /// false: Pandora
    native: bool,
    native_selected: [bool; NATIVE_FIELDS.len()],
    pandora_selected: [bool; PANDORA_FIELDS.len()],
    path: String,
    import: bool,
    preview: Option<Preview>,
}

impl Default for SettingsExtraState {
    fn default() -> Self {
        Self {
            native: true,
            native_selected: [false; NATIVE_FIELDS.len()],
            pandora_selected: [false; PANDORA_FIELDS.len()],
            path: String::new(),
            import: true,
            preview: None,
        }
    }
}

impl PatchView<'_> {
    pub(super) fn settings_extra_button(&mut self, ui: &mut egui::Ui) {
        let button =
            Button::new(transfer_label(self.ctx.i18n)).glyph(Icon::FolderSearch).min_size(egui::vec2(120.0, 40.0));
        if ui.available_size_before_wrap().x < button.desired_size(ui).x {
            ui.end_row();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(button).clicked() {
                self.page.settings_extra_open ^= true;
            }
        });
    }

    pub(super) fn ui_settings_extra_window(&mut self, ctx: &egui::Context) {
        if !self.page.settings_extra_open {
            return;
        }
        let mut open = true;
        transfer_window(ctx, self.ctx.i18n).show(ctx, &mut open, |ui| self.settings_extra_form(ui));
        self.page.settings_extra_open = open;
    }

    fn settings_extra_form(&mut self, ui: &mut egui::Ui) {
        let id = ui.unique_id().with("settings_transfer");
        let mut state = ui.ctx().data_mut(|d| d.get_temp::<SettingsExtraState>(id).unwrap_or_default());
        egui_glass::widgets::tabs(
            ui,
            "transfer_direction",
            &mut state.import,
            &[(true, self.ctx.i18n.t(K::ImportLabel)), (false, self.ctx.i18n.t(K::ExportLabel))],
        );
        ui.horizontal(|ui| {
            ui.radio_value(&mut state.native, true, "DMerge");
            ui.radio_value(&mut state.native, false, "Pandora");
        });
        ui.separator();
        let label = self.ctx.i18n.t(if state.import { K::ImportLabel } else { K::ExportLabel });
        let action = transfer_body(ui, label, (state.import, state.native), |ui| {
            if !state.native {
                self.pandora_version(ui);
            }
            if state.import {
                self.import_form(ui, &mut state)
            } else {
                let rows = current_rows(self.ctx.settings, state.native);
                let selected =
                    if state.native { &mut state.native_selected[..] } else { &mut state.pandora_selected[..] };
                checklist(ui, self.ctx.i18n, &rows, selected)
            }
        });
        if action.clicked() {
            if state.import {
                if let Some(preview) = &state.preview {
                    let selected = if state.native { &state.native_selected[..] } else { &state.pandora_selected[..] };
                    let result = preview.apply(self.ctx.settings, selected);
                    self.report(result, true);
                }
            } else {
                self.export_selected(&mut state);
            }
        }
        ui.ctx().data_mut(|d| d.insert_temp(id, state));
    }

    fn import_form(&mut self, ui: &mut egui::Ui, state: &mut SettingsExtraState) -> bool {
        let i18n = &self.ctx.i18n;
        let (path, actions) = if state.native {
            (&mut state.path, JSON_ACTIONS)
        } else {
            (&mut self.ctx.settings.pandora.output_dir, PATH_ACTIONS)
        };
        let mut reload = false;
        let row = PathRow::new(i18n.t(K::SettingsButton), i18n.t(K::SelectButton), actions)
            .open_hover(i18n.t(K::OpenSelectedPathHover))
            .show_with(ui, path, |ui| {
                reload = Button::new(i18n.t(K::ReloadButton)).ui(ui).clicked();
            });
        let hint = if state.native { "d_merge_settings.json" } else { i18n.t(K::PandoraDirHint) };
        ui.label(egui::RichText::new(hint).small().weak());
        if let Some(err) = row.open_error {
            self.ctx.notify.error(err);
        }
        if row.changed
            || row.submitted
            || reload
            || state.preview.as_ref().is_none_or(|p| p.native != state.native || p.path != *path)
        {
            state.preview = if path.is_empty() { None } else { Some(Preview::load(state.native, path)) };
        }
        let Some(preview) = &state.preview else {
            return false;
        };
        if let Some(version) = &preview.version {
            ui.strong(format!("DMerge {version}"));
        }
        if let Some(error) = &preview.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        let selected = if state.native { &mut state.native_selected[..] } else { &mut state.pandora_selected[..] };
        checklist(ui, i18n, &preview.rows, selected)
    }

    fn export_selected(&mut self, state: &mut SettingsExtraState) {
        let result = if state.native {
            let Some(path) = pick_json_path(&state.path, false) else {
                return;
            };
            state.path = path.display().to_string();
            export_native(self.ctx.settings, &state.path, &state.native_selected)
        } else {
            let Some(path) = (PATH_ACTIONS.pick)(&self.ctx.settings.pandora.output_dir) else {
                return;
            };
            self.ctx.settings.pandora.output_dir = path.display().to_string();
            Pandora::export_selected(
                &self.ctx.settings.pandora.output_dir,
                &*self.ctx.settings,
                self.ctx.settings.pandora.version,
                state.pandora_selected,
            )
        };
        self.report(result, false);
    }

    fn pandora_version(&mut self, ui: &mut egui::Ui) {
        let i18n = &self.ctx.i18n;
        let pandora = &mut self.ctx.settings.pandora;
        ui.horizontal(|ui| {
            Label::new(i18n.t(K::PandoraTargetVersionLabel)).ui(ui);
            version_box(ui, &mut pandora.version, i18n.t(K::PandoraTargetVersionHover));
        });
    }

    fn report(&mut self, result: Result<(), String>, import: bool) {
        match result {
            Ok(()) => self
                .ctx
                .notify
                .success(self.ctx.i18n.t(if import { K::ImportedMessage } else { K::ExportedMessage }).to_owned()),
            Err(err) => self.ctx.notify.error(err),
        };
    }
}

const JSON_ACTIONS: PathActions = PathActions {
    open: |path| gui_shared::fs::reveal_file(std::path::Path::new(path)),
    pick: |path| pick_json_path(path, true),
};

fn pick_json_path(current: &str, import: bool) -> Option<std::path::PathBuf> {
    use std::path::Path;
    let path = Path::new(current);
    let mut dialog = gui_shared::rfd::FileDialog::new().add_filter("JSON", &["json"]);
    if let Some(dir) = path.parent().and_then(|parent| parent.ancestors().find(|p| p.is_dir())) {
        dialog = dialog.set_directory(dir);
    }
    if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
        dialog = dialog.set_file_name(name);
    } else if !import {
        dialog = dialog.set_file_name("settings.json");
    }
    if import { dialog.pick_file() } else { dialog.save_file() }
}

use gui_shared::settings::pages::patch::{PatchSettings, support_pandora::PandoraActiveMod};
use sonic_rs::{JsonValueTrait as _, Value};

#[derive(Clone)]
struct Row {
    key: &'static str,
    value: Result<String, String>,
}

fn checklist(ui: &mut egui::Ui, i18n: &I18nMap, rows: &[Row], selected: &mut [bool]) -> bool {
    fn pretty_value(raw: &str) -> String {
        match sonic_rs::from_str::<sonic_rs::Value>(raw) {
            Ok(value) => sonic_rs::to_string_pretty(&value).unwrap_or_else(|_| raw.to_owned()),
            Err(_) => raw.to_owned(),
        }
    }

    ui.scope(|ui| {
        ui.style_mut().interaction.tooltip_delay = 3.0;

        ui.horizontal(|ui| {
            if Button::new(i18n.t(K::SelectAll)).ui(ui).clicked() {
                selected.fill(true);
            }
            if Button::new(i18n.t(K::SelectNone)).ui(ui).clicked() {
                selected.fill(false);
            }
        });
        for (row, checked) in rows.iter().zip(selected.iter_mut()) {
            match &row.value {
                Ok(value) => {
                    let short: String = value.chars().take(100).collect();
                    let suffix = if short.len() < value.len() { "…" } else { "" };

                    ui.horizontal(|ui| {
                        Checkbox::new(checked, row.key).ui(ui);
                        let response = Label::new(format!(": {short}{suffix}")).ui(ui);
                        if !suffix.is_empty() {
                            response.on_hover_text(pretty_value(value));
                        }
                    });
                }
                Err(error) if error.starts_with("Missing ") => {
                    *checked = false;
                    ui.weak(format!("– {}", row.key)).on_hover_text(error);
                }
                Err(error) => {
                    *checked = false;
                    ui.colored_label(ui.visuals().error_fg_color, format!("× {}", row.key)).on_hover_text(error);
                }
            }
        }
    });
    rows.iter().zip(selected).any(|(row, checked)| *checked && row.value.is_ok())
}

// Field descriptors keep serialization and assignment together.
struct NativeField {
    key: &'static str,
    read: fn(&PatchSettings) -> Result<String, String>,
    write: fn(&mut PatchSettings, &str) -> Result<(), String>,
}

// Only generate field descriptors; all processing lives in ordinary functions.
macro_rules! native_fields {
    ($($first:ident $(.$rest:ident)*),* $(,)?) => {
        &[
            $(NativeField {
                key: concat!(stringify!($first) $(, ".", stringify!($rest))*),
                read: |settings| sonic_rs::to_string(&settings.$first $(.$rest)*)
                    .map_err(|e| e.to_string()),
                write: |settings, raw| {
                    settings.$first $(.$rest)* = sonic_rs::from_str(raw)
                        .map_err(|e| e.to_string())?;
                    Ok(())
                },
            },)*
        ]
    };
}

const NATIVE_FIELDS: &[NativeField] = native_fields![
    behavior.mode,
    behavior.target_runtime,
    behavior.auto_run,
    behavior.auto_remove_meshes,
    behavior.enable_debug_output,
    behavior.generate_fnis_esp,
    behavior.skeleton_arm_fix,
    behavior.apply_user_patch,
    behavior.parser_mode,
    behavior.template_dir,
    view_state,
    vfs.skyrim_data_dir,
    vfs.output_dir,
    vfs.mod_list,
    manual.skyrim_data_dir,
    manual.output_dir,
    manual.mod_list,
];
const PANDORA_FIELDS: [(); 3] = [(); 3];

fn current_rows(settings: &PatchSettings, native: bool) -> Vec<Row> {
    if native {
        NATIVE_FIELDS.iter().map(|f| Row { key: f.key, value: (f.read)(settings) }).collect()
    } else {
        let mods: Vec<_> = settings
            .vfs
            .mod_list
            .iter()
            .filter(|item| matches!(item.mod_type, mod_info::ModType::Nemesis))
            .enumerate()
            .map(|(i, item)| PandoraActiveMod { code: item.id.clone(), active: item.enabled, priority: i + 1 })
            .collect();
        vec![
            Row {
                key: "gameDataPath",
                value: sonic_rs::to_string(&settings.vfs.skyrim_data_dir).map_err(|e| e.to_string()),
            },
            Row { key: "outputPath", value: sonic_rs::to_string(&settings.vfs.output_dir).map_err(|e| e.to_string()) },
            Row { key: "ActiveMods.json", value: sonic_rs::to_string(&mods).map_err(|e| e.to_string()) },
        ]
    }
}

#[derive(Clone)]
struct Preview {
    native: bool,
    path: String,
    rows: Vec<Row>,
    version: Option<String>,
    error: Option<String>,
}

fn read_json(path: &std::path::Path) -> Result<Value, String> {
    sonic_rs::from_str(&std::fs::read_to_string(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn field(root: &Value, keys: &[&str]) -> Result<String, String> {
    let mut value = root;
    for key in keys {
        value = value.get(*key).ok_or_else(|| format!("Missing {key}"))?;
    }
    sonic_rs::to_string(value).map_err(|e| e.to_string())
}

/// Resolve only keys present in the source. Deserializing a whole Settings
/// first would make missing options appear selectable with default values.
fn native_rows(document: &Value) -> Vec<Row> {
    let patch = document.get("pages").and_then(|pages| pages.get("patch")).unwrap_or(document);
    let flat = document.get("app_version").is_none()
        && document.get("pages").is_none()
        && patch.get("behavior").is_none()
        && patch.get("vfs").is_none()
        && patch.get("manual").is_none()
        && patch.get("view_state").is_none();
    let mut probe = PatchSettings::default();
    NATIVE_FIELDS
        .iter()
        .map(|f| {
            let raw = match f.key {
                "view_state" if patch.get("view_state").is_none() && flat => {
                    let mut view = sonic_rs::Object::new();
                    for key in ["sort_column", "sort_asc", "filter_text"] {
                        if let Some(value) = patch.get(key) {
                            view.insert(key, value.clone());
                        }
                    }
                    if view.is_empty() {
                        Err("Missing view_state".into())
                    } else {
                        sonic_rs::to_string(&view).map_err(|e| e.to_string())
                    }
                }
                "view_state" if patch.get("view_state").is_none() => field(document, &["ui", "mod_list"]),
                "vfs.skyrim_data_dir" if flat => field(patch, &["vfs_skyrim_data_dir"]),
                "vfs.mod_list" if flat => field(patch, &["vfs_mod_list"]),
                key if flat => field(patch, &[key.rsplit('.').next().unwrap_or(key)]),
                key => field(patch, &key.split('.').collect::<Vec<_>>()),
            };
            Row {
                key: f.key,
                value: raw.and_then(|raw| {
                    (f.write)(&mut probe, &raw)?;
                    Ok(raw)
                }),
            }
        })
        .collect()
}

impl Preview {
    fn load(native: bool, path: &str) -> Self {
        let mut version = None;
        let mut error = None;
        let rows = if native {
            match read_json(std::path::Path::new(path)) {
                Ok(root) => {
                    version = root.get("app_version").and_then(|v| v.as_str()).map(str::to_owned);
                    native_rows(&root)
                }
                Err(err) => {
                    error = Some(err);
                    Vec::new()
                }
            }
        } else {
            let root = std::path::Path::new(path);
            let settings = read_json(&root.join("Settings.json"));
            let mods = read_json(&root.join("Pandora_Engine/ActiveMods.json"));
            vec![
                Row {
                    key: "gameDataPath",
                    value: validate_path(
                        settings
                            .as_ref()
                            .map_err(Clone::clone)
                            .and_then(|v| field(v, &["games", "SkyrimSE", "gameDataPath"])),
                    ),
                },
                Row {
                    key: "outputPath",
                    value: validate_path(
                        settings
                            .as_ref()
                            .map_err(Clone::clone)
                            .and_then(|v| field(v, &["games", "SkyrimSE", "outputPath"])),
                    ),
                },
                Row {
                    key: "ActiveMods.json",
                    value: mods
                        .and_then(|v| sonic_rs::to_string(&v).map_err(|e| e.to_string()))
                        .and_then(validate_active_mods),
                },
            ]
        };
        Self { native, path: path.to_owned(), rows, version, error }
    }

    fn apply(&self, settings: &mut PatchSettings, selected: &[bool]) -> Result<(), String> {
        let raw = |i: usize| self.rows.get(i).and_then(|r| r.value.as_ref().ok()).map(String::as_str);
        if self.native {
            for (i, f) in NATIVE_FIELDS.iter().enumerate() {
                if selected[i]
                    && let Some(value) = raw(i)
                {
                    (f.write)(settings, value)?;
                }
            }
        } else {
            use gui_shared::settings::pages::patch::support_pandora::{
                PandoraAppSettings, PandoraGameSettings, PandoraGamesSettings, PandoraSettings,
            };
            let game_data_path = if selected[0] {
                sonic_rs::from_str(raw(0).ok_or("Missing gameDataPath")?).map_err(|e| e.to_string())?
            } else {
                settings.vfs.skyrim_data_dir.clone()
            };
            let output_path = if selected[1] {
                sonic_rs::from_str(raw(1).ok_or("Missing outputPath")?).map_err(|e| e.to_string())?
            } else {
                settings.vfs.output_dir.clone()
            };
            if selected[2] {
                let active_mods: Vec<PandoraActiveMod> =
                    sonic_rs::from_str(raw(2).ok_or("Missing ActiveMods")?).map_err(|e| e.to_string())?;
                let mut seen = HashSet::new();
                if active_mods.iter().any(|m| !seen.insert(&m.code)) {
                    return Err("Duplicate Pandora mod code".into());
                }
                Pandora {
                    settings: PandoraSettings {
                        app: PandoraAppSettings { theme: 0 },
                        games: PandoraGamesSettings { skyrim_se: PandoraGameSettings { game_data_path, output_path } },
                    },
                    active_mods,
                }
                .apply_to(settings)?;
            } else {
                settings.vfs.skyrim_data_dir = game_data_path;
                settings.vfs.output_dir = output_path;
            }
        }
        Ok(())
    }
}

/// What Pandora's files look like depends on its version.
fn version_box(ui: &mut egui::Ui, version: &mut PandoraVersion, hover: &str) {
    let versions = [PandoraVersion::V4_4_0Beta];
    let mut index = versions.iter().position(|known| known == version).unwrap_or(0);
    let picked = ComboBox::from_id_salt("pandora_version")
        .width(120.0)
        .show_index(ui, &mut index, versions.len(), |i| versions[i].to_static_str())
        .on_hover_markdown(hover);
    if picked.changed() {
        *version = versions[index];
    }
}

fn export_native(settings: &PatchSettings, path: &str, selected: &[bool; NATIVE_FIELDS.len()]) -> Result<(), String> {
    let mut file = if std::path::Path::new(path).exists() {
        let root = read_json(std::path::Path::new(path))?;
        if ["app_version", "pages", "ui", "log", "mode", "vfs_mod_list"].iter().any(|key| root.get(*key).is_some()) {
            return Err("Choose a separate file for the patch export to preserve application settings.".into());
        }
        sonic_rs::from_value(&root).map_err(|e| e.to_string())?
    } else {
        PatchSettings::default()
    };
    for (f, &checked) in NATIVE_FIELDS.iter().zip(selected) {
        if checked {
            (f.write)(&mut file, &(f.read)(settings)?)?;
        }
    }
    std::fs::write(path, sonic_rs::to_string_pretty(&file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn validate_path(raw: Result<String, String>) -> Result<String, String> {
    let raw = raw?;
    let _: String = sonic_rs::from_str(&raw).map_err(|e| e.to_string())?;
    Ok(raw)
}

fn validate_active_mods(raw: String) -> Result<String, String> {
    let _: Vec<PandoraActiveMod> = sonic_rs::from_str(&raw).map_err(|e| e.to_string())?;
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfer_label_uses_current_and_legacy_translations() {
        assert_eq!(transfer_label(&I18nMap::new()), "Import/Export");
        for json in [
            r#"{"import_label":"インポート","export_label":"エクスポート"}"#,
            r#"{"pandora_import_label":"インポート","pandora_export_label":"エクスポート"}"#,
        ] {
            let i18n = sonic_rs::from_str(json).unwrap();
            assert_eq!(transfer_label(&i18n), "インポート/エクスポート");
        }
    }

    #[test]
    fn transfer_button_stays_at_the_bottom_and_tracks_selection() {
        let ctx = egui::Context::default();
        let i18n = I18nMap::new();
        let rows = [
            Row { key: "behavior.auto_run", value: Ok("true".into()) },
            Row { key: "behavior.mode", value: Err("Missing mode".into()) },
        ];
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 720.0));
        let mut initial = None;
        let mut open = true;
        for (height, checked) in [(30.0, false), (1200.0, true), (30.0, false)] {
            let mut bottom = 0.0;
            for _ in 0..3 {
                let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
                let mut output = ctx.run_ui(input, |_| {
                    transfer_window(&ctx, &i18n).show(&ctx, &mut open, |ui| {
                        let action = transfer_body(ui, "Import", (true, true), |ui| {
                            ui.add_space(height);
                            checklist(ui, &i18n, &rows, &mut [checked, true])
                        });
                        assert_eq!(action.enabled(), checked);
                        bottom = action.rect.bottom();
                    });
                });
                output.textures_delta.clear();
            }
            assert!(bottom > screen.center().y && bottom <= screen.bottom());
            assert!((bottom - *initial.get_or_insert(bottom)).abs() < 1.0);
        }
    }

    fn import(json: &str) -> PatchSettings {
        let rows = native_rows(&sonic_rs::from_str(json).unwrap());
        let preview = Preview { native: true, path: String::new(), rows, version: None, error: None };
        let mut patch = PatchSettings::default();
        patch.behavior.apply_user_patch = false;
        preview.apply(&mut patch, &[true; NATIVE_FIELDS.len()]).unwrap();
        patch
    }

    #[test]
    fn preview_2_8_0_only_lacks_the_new_user_patch_option() {
        let text = include_str!("../../../gui_shared/src/settings/fixtures/2.8.0.json");
        let rows = native_rows(&sonic_rs::from_str(text).unwrap());
        let missing: Vec<_> = rows.iter().filter(|row| row.value.is_err()).map(|row| row.key).collect();
        assert_eq!(missing, ["behavior.apply_user_patch"]);
    }

    #[test]
    fn v2_import_reads_ui_sort_and_preserves_missing_options() {
        let patch = import(
            r#"{"app_version":"2.8.0","behavior":{"mode":"vfs","target_runtime":"SE","generate_fnis_esp":true},
            "ui":{"mod_list":{"sort_column":"name","sort_asc":false}},
            "vfs":{"skyrim_data_dir":"Skyrim/Data"},"manual":{"output_dir":"manual"}}"#,
        );
        assert!(patch.behavior.generate_fnis_esp);
        assert!(!patch.behavior.apply_user_patch);
        assert!(!patch.view_state.sort_asc);
        assert_eq!(patch.vfs.skyrim_data_dir, "Skyrim/Data");
        assert_eq!(patch.manual.output_dir, "manual");
    }

    #[test]
    fn flat_settings_share_output_and_keep_separate_data_paths() {
        let patch = import(
            r#"{"auto_run":true,"output_dir":"out","vfs_skyrim_data_dir":"vfs","skyrim_data_dir":"manual","sort_asc":false}"#,
        );
        assert!(patch.behavior.auto_run);
        assert!(!patch.view_state.sort_asc);
        assert_eq!(patch.vfs.output_dir, "out");
        assert_eq!(patch.manual.output_dir, "out");
        assert_eq!(patch.vfs.skyrim_data_dir, "vfs");
        assert_eq!(patch.manual.skyrim_data_dir, "manual");
    }

    #[test]
    fn current_settings_and_patch_exports_use_the_same_fields() {
        for json in [r#"{"pages":{"patch":{"behavior":{"auto_run":true}}}}"#, r#"{"behavior":{"auto_run":true}}"#] {
            assert!(import(json).behavior.auto_run);
        }
    }
}
