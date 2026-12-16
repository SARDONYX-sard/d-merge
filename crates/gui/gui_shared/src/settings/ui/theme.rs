use std::{
    fs,
    path::{Path, PathBuf},
};

use snafu::ResultExt;

/// RGBA color stored in configuration.
///
/// This type is UI-framework agnostic and can be safely serialized.
/// It acts as the boundary between persisted settings and rendering
/// backends such as egui.
///
/// Each channel uses the standard 8-bit range:
///
/// - `0`   = minimum intensity / fully transparent
/// - `255` = maximum intensity / fully opaque
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rgba {
    /// Red channel.
    pub r: u8,

    /// Green channel.
    pub g: u8,

    /// Blue channel.
    pub b: u8,

    /// Alpha (opacity) channel.
    ///
    /// - `0`   = fully transparent
    /// - `255` = fully opaque
    pub a: u8,
}

impl Rgba {
    /// Creates a new RGBA color.
    #[inline]
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Returns an opaque RGB color.
    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Returns the color as an RGBA byte array.
    #[inline]
    pub const fn to_array(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

impl serde::Serialize for Rgba {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        if self.a == 255 {
            serializer.serialize_str(&format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b,))
        } else {
            serializer.serialize_str(&format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a,))
        }
    }
}

impl<'de> serde::Deserialize<'de> for Rgba {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        let s = s.strip_prefix('#').unwrap_or(&s);

        fn parse_hex<E>(s: &str) -> Result<u8, E>
        where
            E: serde::de::Error,
        {
            u8::from_str_radix(s, 16).map_err(E::custom)
        }

        match s.len() {
            6 => Ok(Self { r: parse_hex(&s[0..2])?, g: parse_hex(&s[2..4])?, b: parse_hex(&s[4..6])?, a: 255 }),
            8 => Ok(Self {
                r: parse_hex(&s[0..2])?,
                g: parse_hex(&s[2..4])?,
                b: parse_hex(&s[4..6])?,
                a: parse_hex(&s[6..8])?,
            }),
            _ => Err(serde::de::Error::custom("expected color in format #RRGGBB or #RRGGBBAA")),
        }
    }
}

/// Theme color
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// System default: follows the OS theme setting. This is the default if `theme` is `None`.
    #[default]
    System,

    /// Dark background.
    Dark,

    /// Light background.
    Light,

    /// use Custom theme
    Custom,
}

impl Theme {
    #[inline]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::System => "💻 System",
            Self::Dark => "🌙 Dark",
            Self::Light => "☀ Light",
            Self::Custom => "🎨 Custom",
        }
    }
}
impl core::fmt::Display for Theme {
    #[inline]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

// ─── Custom Theme types ──────────────────────────────────────────────────────────

/// Persisted theme settings stored inside the application settings file.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct CustomTheme {
    /// ./themes/
    pub themes_dir: String,

    /// Name of the currently active preset (matches the stem of a JSON file
    /// inside the `themes/` directory next to the settings file).
    pub selected_theme: Option<String>,
}

impl Default for CustomTheme {
    fn default() -> Self {
        Self { themes_dir: "./.d_merge/themes".to_string(), selected_theme: Default::default() }
    }
}

/// Serializable application theme.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ThemePreset<P = ()> {
    /// egui visuals configuration.
    pub visuals: VisualsConfig,

    /// Read previously saved presets with their original key.
    #[serde(alias = "shadcn")]
    pub glass: GlassColors,

    /// Native renderer palette. Older themes supply only the compact color set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub palette: Option<P>,
}

/// Serializable egui visuals configuration.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct VisualsConfig {
    pub dark_mode: bool,

    pub override_text_color: Option<Rgba>,

    pub hyperlink_color: Rgba,

    pub faint_bg_color: Rgba,

    pub extreme_bg_color: Rgba,

    pub text_edit_bg_color: Option<Rgba>,

    pub code_bg_color: Rgba,

    pub warn_fg_color: Rgba,

    pub error_fg_color: Rgba,

    pub window_fill: Rgba,

    pub window_stroke: StrokeConfig,

    pub panel_fill: Rgba,

    pub window_corner_radius: u8,

    pub menu_corner_radius: u8,

    pub button_frame: bool,

    pub striped: bool,

    pub slider_trailing_fill: bool,

    pub disabled_alpha: f32,

    pub widgets: WidgetsConfig,
}

/// Serializable widget visuals collection.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WidgetsConfig {
    pub noninteractive: WidgetVisualsConfig,

    pub inactive: WidgetVisualsConfig,

    pub hovered: WidgetVisualsConfig,

    pub active: WidgetVisualsConfig,

    pub open: WidgetVisualsConfig,
}

/// Serializable widget visuals.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WidgetVisualsConfig {
    pub bg_fill: Rgba,

    pub weak_bg_fill: Rgba,

    pub bg_stroke: StrokeConfig,

    pub fg_stroke: StrokeConfig,

    pub corner_radius: u8,
}

/// Serializable stroke.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct StrokeConfig {
    pub width: f32,

    pub color: Rgba,
}

/// Glass colors. The aliases retain the old preset names.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GlassColors {
    #[serde(alias = "foreground")]
    pub text: Rgba,
    #[serde(alias = "muted_foreground")]
    pub text2: Rgba,
    #[serde(alias = "primary")]
    pub highlight: Rgba,
    #[serde(alias = "destructive")]
    pub danger: Rgba,
    #[serde(alias = "secondary")]
    pub control: Rgba,
    #[serde(alias = "border")]
    pub line: Rgba,
    #[serde(alias = "input")]
    pub line_strong: Rgba,
    #[serde(alias = "popover")]
    pub glass_strong: Rgba,
    #[serde(alias = "muted")]
    pub fill: Rgba,
    #[serde(alias = "background")]
    pub fill2: Rgba,
    #[serde(alias = "accent")]
    pub sel: Rgba,
    pub radius: f32,
    /// Optional wallpaper stops (clockwise from the top left) followed by the base.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<[Rgba; 5]>,
}

// ─── Disk I/O ─────────────────────────────────────────────────────────────────

/// # Errors
#[inline]
pub fn load_preset<P: serde::de::DeserializeOwned>(path: &Path) -> Result<ThemePreset<P>, Error> {
    let text = fs::read_to_string(path).with_context(|_| IoSnafu { path })?;
    sonic_rs::from_str(&text).with_context(|_| JsonSnafu { path })
}

/// # Errors
pub fn save_preset<P: serde::Serialize>(preset: &ThemePreset<P>, path: &Path) -> Result<(), Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|_| IoSnafu { path: parent })?;
    }
    let mut text = sonic_rs::to_string_pretty(preset).with_context(|_| JsonSnafu { path })?;
    text.push('\n');
    fs::write(path, text).with_context(|_| IoSnafu { path })?;
    Ok(())
}

#[derive(Debug, snafu::Snafu)]
pub enum Error {
    #[snafu(display("failed json parse: {source}"))]
    Json { path: PathBuf, source: sonic_rs::Error },

    #[snafu(display("io error: {source}"))]
    Io { path: PathBuf, source: std::io::Error },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_glass_presets_round_trip() {
        let themes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../d_merge/themes");
        let mut count = 0;
        for entry in std::fs::read_dir(themes).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let preset = load_preset::<sonic_rs::Value>(&path).unwrap();
            let json = sonic_rs::to_string(&preset).unwrap();
            let restored: ThemePreset<sonic_rs::Value> = sonic_rs::from_str(&json).unwrap();
            assert_eq!(restored.glass.text, preset.glass.text);
            assert_eq!(restored.glass.highlight, preset.glass.highlight);
            count += 1;
        }
        assert!(count > 0);
    }
}
