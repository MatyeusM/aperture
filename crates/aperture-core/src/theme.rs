//! Theme file parsing and the built-in default theme.
//!
//! A theme is a single TOML file at `$XDG_CONFIG_HOME/aperture/theme.toml`.
//! Missing keys fall back to the built-in theme, unknown keys are ignored, and
//! numeric values are clamped to safe ranges. Colors are validated strictly so
//! a typo produces a clear message instead of an invisible control.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Which palette the theme prefers when the desktop preference is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PaletteMode {
    #[default]
    Dark,
    Light,
}

impl PaletteMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            _ => Self::Dark,
        }
    }
}

/// A validated `#RRGGBB` or `#RRGGBBAA` color, normalized to uppercase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Color(String);

impl Color {
    pub fn parse(value: &str) -> Result<Self, String> {
        let Some(hex) = value.strip_prefix('#') else {
            return Err("colors must start with “#”".into());
        };
        if hex.len() != 6 && hex.len() != 8 {
            return Err("expected 6 or 8 hexadecimal digits after “#”".into());
        }
        if !hex.chars().all(|character| character.is_ascii_hexdigit()) {
            return Err("colors may only contain hexadecimal digits".into());
        }
        Ok(Self(format!("#{}", hex.to_ascii_uppercase())))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// QML/QColor spelling: `#AARRGGBB` when translucent, `#RRGGBB` otherwise.
    ///
    /// The theme file uses `#RRGGBBAA`; Qt puts alpha first, so the bridge must
    /// not hand `as_str()` directly to a QML `color` property.
    pub fn qml(&self) -> String {
        let hex = &self.0[1..];
        if hex.len() == 8 {
            format!("#{}{}", &hex[6..8], &hex[0..6])
        } else {
            self.0.clone()
        }
    }
}

impl fmt::Display for Color {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Serialize for Color {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Typography {
    pub family: String,
    pub mono_family: String,
    pub scale: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Metrics {
    pub row_height: u32,
    pub icon_size: u32,
    pub sidebar_width: u32,
    pub radius_small: u32,
    pub radius_medium: u32,
    pub radius_large: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Motion {
    pub fast_ms: u32,
    pub slow_ms: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PaletteColors {
    pub background: Color,
    pub surface: Color,
    pub surface_raised: Color,
    pub border: Color,
    pub text: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_text: Color,
    pub danger: Color,
    pub selection: Color,
    pub focus: Color,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Palette {
    pub colors: PaletteColors,
}

/// A complete, validated theme with every key resolved.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Theme {
    pub name: String,
    pub default: PaletteMode,
    pub typography: Typography,
    pub metrics: Metrics,
    pub motion: Motion,
    pub dark: Palette,
    pub light: Palette,
}

impl Theme {
    /// The built-in look: layered near-black surfaces with a neon cyan accent,
    /// based on the `zerodyne-shell` desktop configuration.
    pub fn builtin() -> Self {
        Self {
            name: "Aperture".into(),
            default: PaletteMode::Dark,
            typography: Typography {
                family: "Rajdhani".into(),
                mono_family: "monospace".into(),
                scale: 1.0,
            },
            metrics: Metrics {
                row_height: 38,
                icon_size: 96,
                sidebar_width: 220,
                radius_small: 6,
                radius_medium: 10,
                radius_large: 14,
            },
            motion: Motion {
                fast_ms: 120,
                slow_ms: 180,
            },
            dark: Palette {
                colors: PaletteColors {
                    background: hex("#020307"),
                    surface: hex("#090B12"),
                    surface_raised: hex("#13161D"),
                    border: hex("#232936"),
                    text: hex("#DADEE8"),
                    text_muted: hex("#8B8F99"),
                    accent: hex("#2BFDF4"),
                    accent_text: hex("#020307"),
                    danger: hex("#FF6B81"),
                    selection: hex("#0E2E33"),
                    focus: hex("#2BFDF4"),
                },
            },
            light: Palette {
                colors: PaletteColors {
                    background: hex("#F4F7F8"),
                    surface: hex("#FFFFFF"),
                    surface_raised: hex("#E8EFF1"),
                    border: hex("#CBD6DA"),
                    text: hex("#10161B"),
                    text_muted: hex("#5B6870"),
                    accent: hex("#007C78"),
                    accent_text: hex("#FFFFFF"),
                    danger: hex("#B3261E"),
                    selection: hex("#CCF3F0"),
                    focus: hex("#007C78"),
                },
            },
        }
    }

    /// `$XDG_CONFIG_HOME/aperture/theme.toml`.
    pub fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("aperture").join("theme.toml"))
    }

    /// Load the user's theme.
    ///
    /// `Ok(None)` means the file does not exist; callers should use
    /// [`Theme::builtin`]. An error means the file exists but could not be read
    /// or parsed, so the caller should keep the last good theme and report it.
    pub fn load() -> Result<Option<Self>, ThemeError> {
        match Self::path() {
            Some(path) => Self::load_from(&path),
            None => Ok(None),
        }
    }

    pub fn load_from(path: &Path) -> Result<Option<Self>, ThemeError> {
        match fs::read_to_string(path) {
            Ok(text) => Self::from_toml(&text).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(ThemeError::Read {
                path: path.to_path_buf(),
                message: error.to_string(),
            }),
        }
    }

    pub fn from_toml(text: &str) -> Result<Self, ThemeError> {
        let file: ThemeFile =
            toml::from_str(text).map_err(|error| ThemeError::Parse(error.to_string()))?;
        file.resolve()
    }

    pub fn to_toml(&self) -> Result<String, ThemeError> {
        toml::to_string_pretty(self).map_err(|error| ThemeError::Encode(error.to_string()))
    }

    /// Write this theme atomically, creating the parent folder when needed.
    pub fn write_to(&self, path: &Path) -> Result<(), ThemeError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| ThemeError::Write {
                path: parent.to_path_buf(),
                message: error.to_string(),
            })?;
        }
        let text = self.to_toml()?;
        let temp = path.with_extension("toml.tmp");
        fs::write(&temp, text).map_err(|error| ThemeError::Write {
            path: temp.clone(),
            message: error.to_string(),
        })?;
        fs::rename(&temp, path).map_err(|error| ThemeError::Write {
            path: path.to_path_buf(),
            message: error.to_string(),
        })
    }

    /// Create the default theme file if it is missing. Returns `true` when the
    /// file was created. This backs the settings screen's “Edit theme” action.
    pub fn ensure_file(path: &Path) -> Result<bool, ThemeError> {
        if path.exists() {
            return Ok(false);
        }
        Self::builtin().write_to(path)?;
        Ok(true)
    }
}

fn hex(value: &str) -> Color {
    Color::parse(value).expect("built-in theme colors are valid")
}

#[derive(Debug, thiserror::Error)]
pub enum ThemeError {
    #[error("Could not read theme file “{path}”: {message}")]
    Read { path: PathBuf, message: String },
    #[error("Theme file is not valid TOML: {0}")]
    Parse(String),
    #[error("Invalid theme value for “{field}”: {message}")]
    Invalid { field: String, message: String },
    #[error("Could not encode the theme: {0}")]
    Encode(String),
    #[error("Could not write theme file “{path}”: {message}")]
    Write { path: PathBuf, message: String },
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ThemeFile {
    name: Option<String>,
    default: Option<String>,
    typography: TypographyFile,
    metrics: MetricsFile,
    motion: MotionFile,
    dark: PaletteFile,
    light: PaletteFile,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct TypographyFile {
    family: Option<String>,
    mono_family: Option<String>,
    scale: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct MetricsFile {
    row_height: Option<u32>,
    icon_size: Option<u32>,
    sidebar_width: Option<u32>,
    radius_small: Option<u32>,
    radius_medium: Option<u32>,
    radius_large: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct MotionFile {
    fast_ms: Option<u32>,
    slow_ms: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PaletteFile {
    colors: Option<PaletteColorsFile>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PaletteColorsFile {
    background: Option<String>,
    surface: Option<String>,
    surface_raised: Option<String>,
    border: Option<String>,
    text: Option<String>,
    text_muted: Option<String>,
    accent: Option<String>,
    accent_text: Option<String>,
    danger: Option<String>,
    selection: Option<String>,
    focus: Option<String>,
}

impl ThemeFile {
    fn resolve(self) -> Result<Theme, ThemeError> {
        let base = Theme::builtin();

        let name = self
            .name
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or(base.name);

        let default = self
            .default
            .map(|value| PaletteMode::parse(&value))
            .unwrap_or(base.default);

        let typography = Typography {
            family: non_empty(self.typography.family, base.typography.family),
            mono_family: non_empty(self.typography.mono_family, base.typography.mono_family),
            scale: clamp_f64(
                self.typography.scale.unwrap_or(base.typography.scale),
                0.8,
                1.4,
            ),
        };

        let metrics = Metrics {
            row_height: clamp_u32(
                self.metrics.row_height.unwrap_or(base.metrics.row_height),
                28,
                64,
            ),
            icon_size: clamp_u32(
                self.metrics.icon_size.unwrap_or(base.metrics.icon_size),
                32,
                256,
            ),
            sidebar_width: clamp_u32(
                self.metrics
                    .sidebar_width
                    .unwrap_or(base.metrics.sidebar_width),
                160,
                360,
            ),
            radius_small: clamp_u32(
                self.metrics
                    .radius_small
                    .unwrap_or(base.metrics.radius_small),
                0,
                32,
            ),
            radius_medium: clamp_u32(
                self.metrics
                    .radius_medium
                    .unwrap_or(base.metrics.radius_medium),
                0,
                32,
            ),
            radius_large: clamp_u32(
                self.metrics
                    .radius_large
                    .unwrap_or(base.metrics.radius_large),
                0,
                32,
            ),
        };

        let motion = Motion {
            fast_ms: clamp_u32(self.motion.fast_ms.unwrap_or(base.motion.fast_ms), 0, 1000),
            slow_ms: clamp_u32(self.motion.slow_ms.unwrap_or(base.motion.slow_ms), 0, 1000),
        };

        Ok(Theme {
            name,
            default,
            typography,
            metrics,
            motion,
            dark: resolve_palette(self.dark, &base.dark, "dark")?,
            light: resolve_palette(self.light, &base.light, "light")?,
        })
    }
}

fn resolve_palette(file: PaletteFile, base: &Palette, prefix: &str) -> Result<Palette, ThemeError> {
    let colors = file.colors.unwrap_or_default();
    let base = &base.colors;

    macro_rules! color {
        ($field:literal, $value:expr, $fallback:expr) => {
            resolve_color(format!("{prefix}.colors.{}", $field), $value, $fallback)?
        };
    }

    Ok(Palette {
        colors: PaletteColors {
            background: color!("background", colors.background, &base.background),
            surface: color!("surface", colors.surface, &base.surface),
            surface_raised: color!(
                "surface_raised",
                colors.surface_raised,
                &base.surface_raised
            ),
            border: color!("border", colors.border, &base.border),
            text: color!("text", colors.text, &base.text),
            text_muted: color!("text_muted", colors.text_muted, &base.text_muted),
            accent: color!("accent", colors.accent, &base.accent),
            accent_text: color!("accent_text", colors.accent_text, &base.accent_text),
            danger: color!("danger", colors.danger, &base.danger),
            selection: color!("selection", colors.selection, &base.selection),
            focus: color!("focus", colors.focus, &base.focus),
        },
    })
}

fn resolve_color(
    field: String,
    value: Option<String>,
    fallback: &Color,
) -> Result<Color, ThemeError> {
    match value {
        Some(value) => {
            Color::parse(&value).map_err(|message| ThemeError::Invalid { field, message })
        }
        None => Ok(fallback.clone()),
    }
}

fn non_empty(value: Option<String>, fallback: String) -> String {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or(fallback)
}

fn clamp_u32(value: u32, min: u32, max: u32) -> u32 {
    value.clamp(min, max)
}

fn clamp_f64(value: f64, min: f64, max: f64) -> f64 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_theme_is_complete_and_round_trips() {
        let theme = Theme::builtin();
        let text = theme.to_toml().unwrap();
        let parsed = Theme::from_toml(&text).unwrap();
        assert_eq!(parsed, theme);
        assert_eq!(theme.default, PaletteMode::Dark);
        assert_eq!(theme.dark.colors.accent.as_str(), "#2BFDF4");
        assert_eq!(theme.metrics.icon_size, 96);
    }

    #[test]
    fn partial_theme_merges_over_defaults() {
        let theme = Theme::from_toml(
            r##"
name = "Cyan"

[dark.colors]
accent = "#00ffcc"
"##,
        )
        .unwrap();

        assert_eq!(theme.name, "Cyan");
        assert_eq!(theme.dark.colors.accent.as_str(), "#00FFCC");
        assert_eq!(theme.dark.colors.background.as_str(), "#020307");
        assert_eq!(theme.light.colors.accent.as_str(), "#007C78");
        assert_eq!(theme.typography.family, "Rajdhani");
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let theme = Theme::from_toml(
            r##"
future_key = true

[metrics]
row_height = 44
future_metric = 12
"##,
        )
        .unwrap();
        assert_eq!(theme.metrics.row_height, 44);
    }

    #[test]
    fn numeric_values_are_clamped() {
        let theme = Theme::from_toml(
            r##"
[typography]
scale = 9.0

[metrics]
row_height = 1
icon_size = 900
sidebar_width = 10
radius_small = 99

[motion]
fast_ms = 5000
slow_ms = 0
"##,
        )
        .unwrap();

        assert_eq!(theme.typography.scale, 1.4);
        assert_eq!(theme.metrics.row_height, 28);
        assert_eq!(theme.metrics.icon_size, 256);
        assert_eq!(theme.metrics.sidebar_width, 160);
        assert_eq!(theme.metrics.radius_small, 32);
        assert_eq!(theme.motion.fast_ms, 1000);
        assert_eq!(theme.motion.slow_ms, 0);
    }

    #[test]
    fn invalid_colors_name_the_field() {
        let error = Theme::from_toml(
            r##"
[dark.colors]
accent = "not-a-color"
"##,
        )
        .unwrap_err();

        let message = error.to_string();
        assert!(message.contains("dark.colors.accent"));
        assert!(message.contains("must start with"));
    }

    #[test]
    fn color_validation_accepts_alpha_and_normalizes() {
        assert_eq!(Color::parse("#aabbcc").unwrap().as_str(), "#AABBCC");
        assert_eq!(Color::parse("#11223344").unwrap().as_str(), "#11223344");
        assert!(Color::parse("112233").is_err());
        assert!(Color::parse("#12345").is_err());
        assert!(Color::parse("#GGGGGG").is_err());
        assert_eq!(Color::parse("#11223344").unwrap().qml(), "#44112233");
        assert_eq!(Color::parse("#AABBCC").unwrap().qml(), "#AABBCC");
    }

    #[test]
    fn missing_file_is_not_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("theme.toml");
        assert!(Theme::load_from(&path).unwrap().is_none());
    }

    #[test]
    fn writes_and_reads_a_theme_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("theme.toml");
        assert!(Theme::ensure_file(&path).unwrap());
        assert!(!Theme::ensure_file(&path).unwrap());

        let loaded = Theme::load_from(&path).unwrap().unwrap();
        assert_eq!(loaded, Theme::builtin());
    }

    #[test]
    fn unknown_default_palette_falls_back_to_dark() {
        let theme = Theme::from_toml("default = \"sepia\"").unwrap();
        assert_eq!(theme.default, PaletteMode::Dark);
    }
}
