//! TOML theme-file shape and resolution over the built-in defaults.

use std::path::PathBuf;

use serde::Deserialize;

use super::{Color, Metrics, Motion, Palette, PaletteColors, PaletteMode, Theme, Typography};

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
pub(super) struct ThemeFile {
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
    pub(super) fn resolve(self) -> Result<Theme, ThemeError> {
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
