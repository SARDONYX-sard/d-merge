//! Application settings: persistence, migration, and mode-dispatch helpers.

mod legacy;
mod recovery;

pub mod log;
pub mod pages;
pub mod ui;

use semver::Version;
use snafu::ResultExt;

pub use self::{
    log::LogSettings,
    pages::patch::{
        behavior::{BehaviorSettings, DataMode},
        mod_list::{ModListSettings, ViewState},
        support_pandora::PandoraSupportSettings,
    },
    ui::{UiSettings, editor::LspOptions},
};
use crate::error::{Error, *};

/// The layout of `settings.json` written by this code. It only has to change with the layout:
/// [`Settings::load`] picks the migration by its major version.
const LAYOUT_VERSION: Version = Version::new(3, 0, 0);

/// Top-level settings written to and read from `settings.json`.
///
/// Each field group is a dedicated struct so that a call-site only borrows
/// the sub-struct it needs, rather than all of `AppSettings`.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// [`LAYOUT_VERSION`] of the last save. The key keeps its name for older `settings.json`.
    ///
    /// Since this option was not available until version 1.8.0.
    pub app_version: Version,

    /// UI appearance and window geometry.
    pub ui: UiSettings,

    /// options for logging (directory, level).
    pub log: LogSettings,

    /// each pages settings
    pub pages: PagesSettings,
}

impl Default for Settings {
    #[inline]
    fn default() -> Self {
        Self {
            app_version: LAYOUT_VERSION,
            ui: UiSettings::default(),
            log: LogSettings::default(),
            pages: PagesSettings::default(),
        }
    }
}

/// each page settings
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PagesSettings {
    /// Patch page state.
    pub patch: pages::patch::PatchSettings,
    /// Convert page state.
    pub convert: pages::convert::ConvertSettings,
    /// hkanno editor state.
    pub hkanno: pages::hkanno::HkannoSettings,
    /// Patch Editor page.
    pub patch_editor: pages::patch_editor::PatchEditorSettings,
}

impl Settings {
    /// By placing settings in a fixed location within the Skyrim Data directory, you can handle switching between profiles in MO2.
    pub const PATH: &str = "./.d_merge/d_merge_settings.json";

    /// Loads settings from `settings.json`.
    ///
    /// # Errors
    /// failed to deserialize self or read json
    pub fn load() -> Result<Self, Error> {
        let text = std::fs::read_to_string(Self::PATH).context(ReadFileSnafu { path: Self::PATH })?;
        Self::from_json(&text)
    }

    fn from_json(text: &str) -> Result<Self, Error> {
        #[derive(serde::Deserialize)]
        struct VersionProbe {
            // A missing field becomes `None`, which means "v1 era".
            app_version: Option<Version>,
        }

        let probe: VersionProbe = sonic_rs::from_str(text).context(SerializeJsonSnafu { path: Self::PATH })?;
        let mut settings: Self = match probe.app_version {
            None => {
                let v1: legacy::v1::Settings =
                    recovery::from_str(text).context(SerializeJsonSnafu { path: Self::PATH })?;
                legacy::v2::Settings::from(v1).into()
            }
            // Compare `major`, not `< Version::new(3, 0, 0)`:
            // `3.0.0-beta.1 < 3.0.0` in semver, so a pre-release of v3 would be
            // mis-detected as v2.
            Some(v) if v.major < 3 => {
                let v2: legacy::v2::Settings =
                    recovery::from_str(text).context(SerializeJsonSnafu { path: Self::PATH })?;
                v2.into()
            }
            Some(_) => recovery::from_str(text).context(SerializeJsonSnafu { path: Self::PATH })?, // v3
        };

        settings.app_version = LAYOUT_VERSION;
        Ok(settings)
    }

    /// Writes settings to `settings.json`, stamping [`AppSettings::app_version`]
    /// with the current crate version before serializing.
    ///
    ///
    /// # Errors
    /// failed to serialize self or read json
    #[inline]
    pub fn save(&self) -> Result<(), Error> {
        let json = sonic_rs::to_string_pretty(self).context(SerializeJsonSnafu { path: Self::PATH })?;
        std::fs::write(Self::PATH, json).context(WriteFileSnafu { path: Self::PATH })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A v2.8 `settings.json` (before the Convert/hkanno pages existed) must still load,
    /// and the new sections must fall back to their defaults.
    #[test]
    fn loads_settings_without_new_sections() {
        let json = r#"{ "app_version": "2.8.0", "behavior": {}, "ui": { "theme": "dark" } }"#;
        let settings = Settings::from_json(json).expect("v2.8 settings must parse");

        assert_eq!(settings.ui.page, ui::Page::Patch);
        assert!(settings.pages.convert.selected_files.is_empty());
        assert!(settings.pages.hkanno.tabs.is_empty());
        assert!(settings.ui.lsp.completion);
    }

    /// Unknown keys (e.g., written by a newer version) must not break loading either.
    #[test]
    fn ignores_unknown_sections() {
        let json = r#"{ "app_version": "9.9.9", "behavior": {}, "future_section": { "x": 1 } }"#;
        assert!(Settings::from_json(json).is_ok());
    }

    #[test]
    fn recovers_invalid_fields_without_losing_valid_settings() {
        let json = r#"{"app_version":"3.0.0","pages":{"patch":{
            "behavior":{"generate_fnis_esp":"unknown","apply_user_patch":42,"auto_run":true},
            "vfs":{"output_dir":"keep","mod_list":[
                {"enabled":true,"id":"keep","name":"Keep","site":"","priority":0},
                {"id":false}
            ]}
        }}}"#;
        let settings = Settings::from_json(json).unwrap();
        let patch = settings.pages.patch;
        assert!(patch.behavior.auto_run);
        assert!(patch.behavior.apply_user_patch);
        assert!(!patch.behavior.generate_fnis_esp);
        assert_eq!(patch.vfs.output_dir, "keep");
        assert_eq!(patch.vfs.mod_list.len(), 1);
        assert_eq!(patch.vfs.mod_list[0].id, "keep");
    }

    #[test]
    fn desktop_transparency_is_opt_in_and_survives_migration() {
        assert_eq!(Settings::default().ui.backdrop, ui::WindowBackdrop::Wallpaper);
        let settings = Settings::from_json(r#"{"transparent":true}"#).unwrap();
        assert_eq!(settings.ui.backdrop, ui::WindowBackdrop::Clear);
        let json = sonic_rs::to_string(&settings).unwrap();
        assert_eq!(Settings::from_json(&json).unwrap().ui.backdrop, ui::WindowBackdrop::Clear);
    }

    #[test]
    fn migrates_legacy_fnis_bool() {
        let settings = Settings::from_json(r#"{"app_version":"2.8.0","behavior":{"generate_fnis_esp":true}}"#).unwrap();
        assert!(settings.pages.patch.behavior.generate_fnis_esp);
    }

    #[test]
    fn loads_2_8_0_document_without_recovery() {
        let text = include_str!("fixtures/2.8.0.json");
        sonic_rs::from_str::<legacy::v2::Settings>(text).expect("valid 2.8.0 schema");
        let settings = Settings::from_json(text).unwrap();
        assert!(settings.ui.window.maximized);
        assert_eq!(settings.ui.window.pos_x, -7.2);
        assert_eq!(settings.log.dir_path, "./d_merge_output/.d_merge/logs");
        let patch = settings.pages.patch;
        assert_eq!(patch.vfs.skyrim_data_dir, r"D:\SteamLibrary\steamapps\common\Skyrim Special Edition\Data");
        assert!(patch.view_state.sort_asc);
        assert_eq!(patch.behavior.mode, DataMode::Vfs);
        assert!(patch.behavior.apply_user_patch);
    }

    #[test]
    fn only_the_default_template_dir_of_2_x_is_moved() {
        let template_dir = |json| Settings::from_json(json).unwrap().pages.patch.behavior.template_dir;
        let default = pages::patch::behavior::DEFAULT_TEMPLATE_DIR;
        assert_eq!(template_dir(include_str!("fixtures/2.8.0.json")), default);
        assert_eq!(template_dir("{}"), default, "before 1.8.0");
        assert_eq!(template_dir(r#"{"app_version":"2.8.0","behavior":{"template_dir":"D:/mine"}}"#), "D:/mine");

        // The templates of a 3.0 beta are there already.
        let beta = r#"{"app_version":"3.0.0","pages":{"patch":{"behavior":{"template_dir":"./assets/templates"}}}}"#;
        assert_eq!(template_dir(beta), "./assets/templates");
    }

    #[test]
    fn migrates_v2_paths_and_view_state() {
        let settings = Settings::from_json(
            r#"{
            "app_version":"2.8.0",
            "behavior":{"mode":"manual","target_runtime":"SE","parser_mode":"strict"},
            "ui":{"mod_list":{"sort_column":"priority","sort_asc":false}},
            "vfs":{"skyrim_data_dir":"game/Data","mod_list":[]},
            "manual":{"output_dir":"manual"}
        }"#,
        )
        .unwrap();
        assert_eq!(settings.app_version, LAYOUT_VERSION);
        let patch = settings.pages.patch;
        assert_eq!(patch.behavior.mode, DataMode::Manual);
        assert!(patch.behavior.apply_user_patch);
        assert_eq!(patch.vfs.skyrim_data_dir, "game/Data");
        assert_eq!(patch.manual.output_dir, "manual");
        assert!(!patch.view_state.sort_asc);
    }

    #[test]
    fn rejects_broken_json() {
        assert!(Settings::from_json(r#"{"app_version":"3.0.0","pages": "#).is_err());
    }
}
