//! `.desktop` parsing and the one place Aperture consults the system icon
//! theme.
//!
//! Everything else uses the curated MDI set. For a `.desktop` file, an
//! `Icon=` value may be an absolute path or a themed icon name; both are
//! resolved here so the file can show the application's real icon.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DesktopEntry {
    pub name: Option<String>,
    pub icon: Option<String>,
    pub exec: Option<String>,
    pub terminal: bool,
    pub hidden: bool,
    pub no_display: bool,
    pub entry_type: Option<String>,
}

impl DesktopEntry {
    pub fn parse(path: &Path) -> Option<Self> {
        let bytes = fs::read(path).ok()?;
        parse_str(&String::from_utf8_lossy(&bytes))
    }

    pub fn icon_path(&self) -> Option<PathBuf> {
        self.icon.as_deref().and_then(resolve_icon)
    }
}

/// Read the `[Desktop Entry]` group. Returns `None` when the file has no such
/// group, which also filters out random text files named `*.desktop`.
pub fn parse(path: &Path) -> Option<DesktopEntry> {
    DesktopEntry::parse(path)
}

fn parse_str(text: &str) -> Option<DesktopEntry> {
    let mut entry = DesktopEntry::default();
    let mut in_entry = false;
    let mut saw_entry = false;

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(section) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            in_entry = section == "Desktop Entry";
            saw_entry |= in_entry;
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Name" => entry.name = Some(value.to_string()),
            "Icon" => entry.icon = Some(value.to_string()),
            "Exec" => entry.exec = Some(value.to_string()),
            "Terminal" => entry.terminal = value.eq_ignore_ascii_case("true"),
            "Hidden" => entry.hidden = value.eq_ignore_ascii_case("true"),
            "NoDisplay" => entry.no_display = value.eq_ignore_ascii_case("true"),
            "Type" => entry.entry_type = Some(value.to_string()),
            _ => {}
        }
    }

    saw_entry.then_some(entry)
}

/// The icon for a `.desktop` file, if it declares one that can be resolved.
pub fn icon_for(path: &Path) -> Option<PathBuf> {
    parse(path)?.icon_path()
}

/// Resolve an `Icon=` value. Absolute paths and `~/` paths are used directly;
/// names are searched in the XDG icon directories, hicolor first, then the
/// installed themes and pixmap folders.
pub fn resolve_icon(icon: &str) -> Option<PathBuf> {
    let icon = icon.trim();
    if icon.is_empty() {
        return None;
    }
    if let Some(path) = explicit_icon(icon) {
        return Some(path);
    }
    if icon.contains('/') {
        return None;
    }

    let cache = icon_cache();
    if let Ok(cache) = cache.lock()
        && let Some(cached) = cache.get(icon)
    {
        return cached.clone();
    }

    let resolved = search_icon_in(&icon_roots(), icon);
    if let Ok(mut cache) = cache.lock() {
        cache.insert(icon.to_string(), resolved.clone());
    }
    resolved
}

fn explicit_icon(icon: &str) -> Option<PathBuf> {
    if let Some(rest) = icon.strip_prefix("~/") {
        let path = dirs::home_dir()?.join(rest);
        return path.is_file().then_some(path);
    }
    if icon.starts_with('/') {
        let path = PathBuf::from(icon);
        return path.is_file().then_some(path);
    }
    None
}

fn icon_cache() -> &'static Mutex<HashMap<String, Option<PathBuf>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<PathBuf>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn icon_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();

    if let Some(data) = dirs::data_dir() {
        roots.push(data.join("icons"));
        roots.push(data.join("pixmaps"));
    }
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".icons"));
    }

    let data_dirs =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    for directory in data_dirs.split(':').filter(|part| !part.is_empty()) {
        let directory = PathBuf::from(directory);
        roots.push(directory.join("icons"));
        roots.push(directory.join("pixmaps"));
    }

    let mut unique = Vec::new();
    for root in roots {
        if !unique.contains(&root) {
            unique.push(root);
        }
    }
    unique
}

fn search_icon_in(roots: &[PathBuf], name: &str) -> Option<PathBuf> {
    for root in roots {
        if let Some(path) = find_in_icon_root(root, name) {
            return Some(path);
        }
    }
    None
}

fn find_in_icon_root(root: &Path, name: &str) -> Option<PathBuf> {
    // A few themes and all pixmap directories store files at the root.
    for extension in ["svg", "png", "xpm"] {
        let path = root.join(format!("{name}.{extension}"));
        if path.is_file() {
            return Some(path);
        }
    }

    if let Some(path) = find_in_theme(&root.join("hicolor"), name) {
        return Some(path);
    }

    let entries = fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let theme = entry.path();
        if !theme.is_dir() {
            continue;
        }
        if theme
            .file_name()
            .is_some_and(|file_name| file_name == "hicolor")
        {
            continue;
        }
        if let Some(path) = find_in_theme(&theme, name) {
            return Some(path);
        }
    }
    None
}

fn find_in_theme(theme: &Path, name: &str) -> Option<PathBuf> {
    let scalable = theme
        .join("scalable")
        .join("apps")
        .join(format!("{name}.svg"));
    if scalable.is_file() {
        return Some(scalable);
    }

    for size in ["256x256", "128x128", "64x64", "48x48", "32x32", "16x16"] {
        for extension in ["png", "svg", "xpm"] {
            let path = theme
                .join(size)
                .join("apps")
                .join(format!("{name}.{extension}"));
            if path.is_file() {
                return Some(path);
            }
        }
    }

    let apps = theme.join("apps");
    for extension in ["svg", "png", "xpm"] {
        let path = apps.join(format!("{name}.{extension}"));
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
[Desktop Entry]
Type=Application
Name=Firefox
Name[de]=Feuerfuchs
Icon=firefox
Exec=firefox %u
Terminal=false
NoDisplay=true

[Desktop Action new-window]
Name=New Window
Icon=firefox-private
";

    #[test]
    fn parses_the_desktop_entry_group() {
        let entry = parse_str(SAMPLE).unwrap();
        assert_eq!(entry.name.as_deref(), Some("Firefox"));
        assert_eq!(entry.icon.as_deref(), Some("firefox"));
        assert_eq!(entry.exec.as_deref(), Some("firefox %u"));
        assert_eq!(entry.entry_type.as_deref(), Some("Application"));
        assert!(!entry.terminal);
        assert!(entry.no_display);
        assert!(!entry.hidden);
    }

    #[test]
    fn requires_a_desktop_entry_section() {
        assert!(parse_str("[Other]\nName=Nope\n").is_none());
    }

    #[test]
    fn resolves_absolute_icons() {
        let dir = tempfile::tempdir().unwrap();
        let icon = dir.path().join("app.svg");
        fs::write(&icon, b"<svg/>").unwrap();
        let entry = format!("[Desktop Entry]\nIcon={}\n", icon.display());
        assert_eq!(parse_str(&entry).unwrap().icon_path(), Some(icon));
    }

    #[test]
    fn finds_hicolor_and_pixmap_icons() {
        let dir = tempfile::tempdir().unwrap();
        let icons = dir.path().join("icons");
        let scalable = icons.join("hicolor").join("scalable").join("apps");
        fs::create_dir_all(&scalable).unwrap();
        let svg = scalable.join("demo.svg");
        fs::write(&svg, b"<svg/>").unwrap();
        assert_eq!(find_in_icon_root(&icons, "demo"), Some(svg));

        let pixmaps = dir.path().join("pixmaps");
        fs::create_dir_all(&pixmaps).unwrap();
        let png = pixmaps.join("other.png");
        fs::write(&png, b"png").unwrap();
        assert_eq!(find_in_icon_root(&pixmaps, "other"), Some(png));
    }

    #[test]
    fn missing_icons_are_not_invented() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(find_in_icon_root(dir.path(), "definitely-missing"), None);
    }
}
