use std::env;
use std::path::PathBuf;

use serde::Serialize;

/// What we know about the session Aperture was launched into.
#[derive(Debug, Clone, Serialize)]
pub struct SystemInfo {
    /// Raw `XDG_CURRENT_DESKTOP` value, if any.
    pub desktop: String,
    /// A short desktop label suitable for the status bar.
    pub desktop_label: String,
    /// Lowercase compositor identifier (`hyprland`, `sway`, `kwin`, …).
    pub compositor: String,
    /// `wayland`, `x11`, or `unknown`.
    pub session_type: String,
    /// True for tiling compositors such as Hyprland, Sway, i3, and niri.
    pub is_tiling: bool,
    /// False when the session has no desktop to show a `Desktop` folder on.
    pub has_desktop: bool,
    pub home_dir: PathBuf,
    pub desktop_dir: Option<PathBuf>,
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    /// `list` on tiling WMs, `icons` on desktop environments.
    pub default_view: &'static str,
}

impl Default for SystemInfo {
    fn default() -> Self {
        detect()
    }
}

impl SystemInfo {
    pub fn platform_label(&self) -> String {
        let desktop = if self.desktop_label.is_empty() {
            &self.compositor
        } else {
            &self.desktop_label
        };
        let session = self.session_type.to_ascii_uppercase();
        if desktop.is_empty() || desktop == "unknown" {
            session
        } else {
            format!("{desktop} · {session}")
        }
    }

    /// `~/Desktop` only makes sense when the session actually has a desktop.
    ///
    /// This deliberately does not stat the path: checking existence on an
    /// unready drive can block for seconds. A configured but missing Desktop is
    /// reported by the browser when opened.
    pub fn show_desktop_place(&self) -> bool {
        self.has_desktop && self.desktop_dir.is_some()
    }
}

pub fn detect() -> SystemInfo {
    detect_with(|key| env::var(key).ok())
}

/// Testable detection seam. The closure receives environment variable names.
pub fn detect_with<F>(get: F) -> SystemInfo
where
    F: Fn(&str) -> Option<String>,
{
    let desktop = get("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let desktop_lower = desktop.to_ascii_lowercase();
    let desktop_label = desktop
        .split(':')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();

    let session_type = get("XDG_SESSION_TYPE")
        .map(|value| value.to_ascii_lowercase())
        .or_else(|| {
            if get("WAYLAND_DISPLAY").is_some() {
                Some("wayland".into())
            } else if get("DISPLAY").is_some() {
                Some("x11".into())
            } else {
                None
            }
        })
        .unwrap_or_else(|| "unknown".into());

    let compositor = if get("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        "hyprland".to_string()
    } else if get("SWAYSOCK").is_some() {
        "sway".to_string()
    } else if get("NIRI_SOCKET").is_some() {
        "niri".to_string()
    } else if desktop_lower.contains("kde") || desktop_lower.contains("plasma") {
        "kwin".to_string()
    } else if desktop_lower.contains("gnome") {
        "mutter".to_string()
    } else if desktop_lower.contains("xfce") {
        "xfwm".to_string()
    } else if desktop_lower.contains("cinnamon") {
        "muffin".to_string()
    } else if session_type == "wayland" {
        "wayland".to_string()
    } else if session_type == "x11" {
        "x11".to_string()
    } else {
        "unknown".to_string()
    };

    let is_tiling = matches!(
        compositor.as_str(),
        "hyprland"
            | "sway"
            | "niri"
            | "river"
            | "i3"
            | "bspwm"
            | "awesome"
            | "dwm"
            | "xmonad"
            | "qtile"
            | "herbstluftwm"
            | "spectrwm"
            | "leftwm"
    ) || [
        "hyprland",
        "sway",
        "niri",
        "river",
        "i3",
        "bspwm",
        "awesome",
        "dwm",
        "xmonad",
        "qtile",
        "herbstluftwm",
        "spectrwm",
        "leftwm",
        "miracle-wm",
    ]
    .iter()
    .any(|name| desktop_lower.contains(name));

    // A session with no recognizable desktop is treated as minimal/tiling: it is
    // safer to omit ~/Desktop than to show a folder that no compositor manages.
    let has_desktop = !is_tiling && !desktop.trim().is_empty();

    let home_dir = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let config_dir = dirs::config_dir().unwrap_or_else(|| home_dir.join(".config"));
    let data_dir = dirs::data_dir().unwrap_or_else(|| home_dir.join(".local/share"));
    let desktop_dir = dirs::desktop_dir();

    SystemInfo {
        desktop,
        desktop_label,
        compositor,
        session_type,
        is_tiling,
        has_desktop,
        home_dir,
        desktop_dir,
        config_dir,
        data_dir,
        default_view: if is_tiling || !has_desktop {
            "list"
        } else {
            "icons"
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn detect_env(pairs: &[(&str, &str)]) -> SystemInfo {
        let env: HashMap<String, String> = pairs
            .iter()
            .map(|(key, value)| ((*key).into(), (*value).into()))
            .collect();
        detect_with(|key| env.get(key).cloned())
    }

    #[test]
    fn hyprland_is_tiling_and_has_no_desktop() {
        let info = detect_env(&[
            ("HYPRLAND_INSTANCE_SIGNATURE", "abc"),
            ("XDG_CURRENT_DESKTOP", "Hyprland"),
            ("XDG_SESSION_TYPE", "wayland"),
            ("WAYLAND_DISPLAY", "wayland-1"),
        ]);
        assert_eq!(info.compositor, "hyprland");
        assert!(info.is_tiling);
        assert!(!info.has_desktop);
        assert_eq!(info.default_view, "list");
        assert_eq!(info.platform_label(), "Hyprland · WAYLAND");
    }

    #[test]
    fn gnome_is_a_desktop() {
        let info = detect_env(&[
            ("XDG_CURRENT_DESKTOP", "GNOME"),
            ("XDG_SESSION_TYPE", "wayland"),
            ("WAYLAND_DISPLAY", "wayland-0"),
        ]);
        assert_eq!(info.compositor, "mutter");
        assert!(!info.is_tiling);
        assert!(info.has_desktop);
        assert_eq!(info.default_view, "icons");
    }

    #[test]
    fn bare_wayland_is_minimal() {
        let info = detect_env(&[("WAYLAND_DISPLAY", "wayland-1")]);
        assert_eq!(info.session_type, "wayland");
        assert!(!info.has_desktop);
        assert_eq!(info.default_view, "list");
    }
}
