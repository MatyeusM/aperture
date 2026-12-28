use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::FsError;
use crate::sort::SortKey;
use crate::system::SystemInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    #[default]
    List,
    Icons,
}

impl ViewMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Icons => "icons",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "icons" | "grid" => Self::Icons,
            _ => Self::List,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

impl ThemeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "dark" => Self::Dark,
            "light" => Self::Light,
            _ => Self::System,
        }
    }
}

/// Persisted UI state. Missing fields fall back to `Default`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub view_mode: ViewMode,
    pub show_hidden: bool,
    pub sort_key: SortKey,
    pub sort_ascending: bool,
    pub theme: ThemeMode,
    pub sidebar_visible: bool,
    pub animations: bool,
    pub icon_size: u32,
    /// How often each sidebar place has been opened, keyed by place id.
    /// XDG folders are ordered by this count.
    pub place_usage: BTreeMap<String, u64>,
    /// Last browser path. The bridge falls back to Home when it cannot open.
    pub last_path: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            view_mode: ViewMode::List,
            show_hidden: false,
            sort_key: SortKey::Name,
            sort_ascending: true,
            theme: ThemeMode::System,
            sidebar_visible: true,
            animations: true,
            icon_size: 96,
            place_usage: BTreeMap::new(),
            last_path: None,
        }
    }
}

impl Settings {
    /// First-run defaults that fit the current session.
    pub fn default_for(system: &SystemInfo) -> Self {
        Self {
            view_mode: ViewMode::parse(system.default_view),
            last_path: Some(system.home_dir.clone()),
            ..Self::default()
        }
    }

    pub fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("aperture").join("settings.toml"))
    }

    /// Load settings, falling back to system-aware defaults on any error.
    pub fn load(system: &SystemInfo) -> Self {
        let Some(path) = Self::path() else {
            return Self::default_for(system);
        };
        Self::load_from(&path).unwrap_or_else(|| Self::default_for(system))
    }

    /// Load from a specific path. Returns `None` when the file is missing or
    /// malformed; callers decide which defaults to use.
    pub fn load_from(path: &Path) -> Option<Self> {
        let text = fs::read_to_string(path).ok()?;
        let mut settings: Self = toml::from_str(&text).ok()?;
        // A hand-edited settings file must not smuggle in values the UI
        // cannot represent (icon_size is cast to i32 at the bridge).
        settings.icon_size = settings.icon_size.clamp(16, 512);
        Some(settings)
    }

    pub fn save(&self) -> Result<(), FsError> {
        let Some(path) = Self::path() else {
            return Err(FsError::message("Could not locate a config directory"));
        };
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &Path) -> Result<(), FsError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| FsError::io(parent, error))?;
        }
        let text = toml::to_string_pretty(self)
            .map_err(|error| FsError::message(format!("Could not encode settings: {error}")))?;
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let mut temp =
            tempfile::NamedTempFile::new_in(parent).map_err(|e| FsError::io(parent, e))?;
        std::io::Write::write_all(&mut temp, text.as_bytes()).map_err(|e| FsError::io(path, e))?;
        temp.persist(path).map_err(|e| FsError::io(path, e.error))?;
        Ok(())
    }

    /// A valid restore target for the browser, or the home folder.
    pub fn restore_path(&self, system: &SystemInfo) -> PathBuf {
        self.last_path
            .clone()
            .unwrap_or_else(|| system.home_dir.clone())
    }

    /// Record one navigation to a sidebar place. Counts are persisted with the
    /// rest of the settings and drive the XDG folder order.
    pub fn record_place_use(&mut self, id: &str) {
        *self.place_usage.entry(id.to_string()).or_insert(0) += 1;
    }

    pub fn place_use_count(&self, id: &str) -> u64 {
        self.place_usage.get(id).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_system(tiling: bool) -> SystemInfo {
        SystemInfo {
            desktop: if tiling { "Hyprland" } else { "GNOME" }.into(),
            desktop_label: if tiling { "Hyprland" } else { "GNOME" }.into(),
            compositor: if tiling { "hyprland" } else { "mutter" }.into(),
            session_type: "wayland".into(),
            is_tiling: tiling,
            has_desktop: !tiling,
            home_dir: PathBuf::from("/tmp"),
            desktop_dir: Some(PathBuf::from("/tmp/Desktop")),
            config_dir: PathBuf::from("/tmp/.config"),
            data_dir: PathBuf::from("/tmp/.local/share"),
            default_view: if tiling { "list" } else { "icons" },
        }
    }

    #[test]
    fn first_run_follows_the_session() {
        assert_eq!(
            Settings::default_for(&test_system(true)).view_mode,
            ViewMode::List
        );
        assert_eq!(
            Settings::default_for(&test_system(false)).view_mode,
            ViewMode::Icons
        );
    }

    #[test]
    fn round_trips_through_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let settings = Settings {
            view_mode: ViewMode::Icons,
            show_hidden: true,
            sort_key: SortKey::Modified,
            theme: ThemeMode::Light,
            last_path: Some(PathBuf::from("/tmp/projects")),
            ..Settings::default()
        };
        settings.save_to(&path).unwrap();

        let loaded = Settings::load_from(&path).unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn malformed_settings_do_not_escape() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        fs::write(&path, "view_mode = [").unwrap();
        assert!(Settings::load_from(&path).is_none());
    }

    #[test]
    fn missing_fields_use_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        fs::write(&path, "show_hidden = true\n").unwrap();
        let loaded = Settings::load_from(&path).unwrap();
        assert!(loaded.show_hidden);
        assert_eq!(loaded.view_mode, ViewMode::List);
        assert_eq!(loaded.sort_key, SortKey::Name);
    }

    #[test]
    fn place_usage_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let mut settings = Settings::default();
        settings.record_place_use("documents");
        settings.record_place_use("documents");
        settings.record_place_use("downloads");
        settings.save_to(&path).unwrap();

        let loaded = Settings::load_from(&path).unwrap();
        assert_eq!(loaded.place_use_count("documents"), 2);
        assert_eq!(loaded.place_use_count("downloads"), 1);
        assert_eq!(loaded.place_use_count("music"), 0);
    }
}
