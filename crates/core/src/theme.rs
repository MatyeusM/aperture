//! Theme file parsing and the built-in default theme.
//!
//! A theme is a single TOML file at `$XDG_CONFIG_HOME/aperture/theme.toml`.
//! Missing keys fall back to the built-in theme, unknown keys are ignored, and
//! numeric values are clamped to safe ranges. Colors are validated strictly so
//! a typo produces a clear message instead of an invisible control.

use std::fmt;

use serde::{Deserialize, Serialize};

mod builtin;
mod file;

pub use file::ThemeError;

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
