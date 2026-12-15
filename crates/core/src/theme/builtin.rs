//! Built-in default theme and file load/save entry points.

use std::path::{Path, PathBuf};
use std::{fs, io};

use super::file::ThemeFile;
use super::{
    Color, Metrics, Motion, Palette, PaletteColors, PaletteMode, Theme, ThemeError, Typography,
};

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
