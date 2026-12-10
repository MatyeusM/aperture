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

/// Upper bound on bytes read from a `.desktop` file. Real entries are a
/// few KiB; anything larger is not a desktop entry we should trust with
/// unbounded memory during a directory listing.
const MAX_DESKTOP_BYTES: u64 = 1024 * 1024;

impl DesktopEntry {
    pub fn parse(path: &Path) -> Option<Self> {
        use std::io::Read;

        // Gate on regular files first: opening a FIFO named `*.desktop`
        // would block the listing worker until a writer appears, and a
        // huge regular file would load entirely into memory.
        let metadata = fs::metadata(path).ok()?;
        if !metadata.is_file() || metadata.len() > MAX_DESKTOP_BYTES {
            return None;
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .ok()?
            .take(MAX_DESKTOP_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_DESKTOP_BYTES {
            return None;
        }
        parse_str(&String::from_utf8_lossy(&bytes))
    }

    pub fn icon_path(&self) -> Option<PathBuf> {
        self.icon.as_deref().and_then(resolve_icon)
    }

    /// Resolve `Icon=` with relative paths taken against the directory
    /// containing the `.desktop` file.
    pub fn icon_path_near(&self, base_dir: &Path) -> Option<PathBuf> {
        self.icon
            .as_deref()
            .and_then(|icon| resolve_icon_near(icon, Some(base_dir)))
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
            "Name" => entry.name = Some(unescape_desktop(value)),
            "Icon" => entry.icon = Some(unescape_desktop(value)),
            "Exec" => entry.exec = Some(unescape_desktop(value)),
            "Terminal" => entry.terminal = value.eq_ignore_ascii_case("true"),
            "Hidden" => entry.hidden = value.eq_ignore_ascii_case("true"),
            "NoDisplay" => entry.no_display = value.eq_ignore_ascii_case("true"),
            "Type" => entry.entry_type = Some(unescape_desktop(value)),
            _ => {}
        }
    }

    saw_entry.then_some(entry)
}

/// Decode desktop-entry escape sequences (`\s`, `\n`, `\t`, `\r`, `\\`).
/// An escaped space is how a value carries significant leading/trailing
/// spaces, which the plain `trim()` above would otherwise destroy.
fn unescape_desktop(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(character) = chars.next() {
        if character == '\\' {
            match chars.next() {
                Some('s') => out.push(' '),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(character);
        }
    }
    out
}

/// The icon for a `.desktop` file, if it declares one that can be resolved.
pub fn icon_for(path: &Path) -> Option<PathBuf> {
    let entry = parse(path)?;
    match path.parent() {
        Some(parent) => entry.icon_path_near(parent),
        None => entry.icon_path(),
    }
}

/// Resolve an `Icon=` value. Absolute paths and `~/` paths are used directly;
/// names are searched in the XDG icon directories, hicolor first, then the
/// installed themes and pixmap folders.
pub fn resolve_icon(icon: &str) -> Option<PathBuf> {
    resolve_icon_near(icon, None)
}

fn resolve_icon_near(icon: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let icon = icon.trim();
    if icon.is_empty() {
        return None;
    }
    if let Some(path) = explicit_icon(icon) {
        return Some(path);
    }
    if icon.contains('/') {
        // Relative icon paths (e.g. `./pixmaps/app.png`) resolve against
        // the .desktop file's directory when we know it.
        let base = base_dir?;
        let candidate = base.join(icon);
        return candidate.is_file().then_some(candidate);
    }

    // `Icon=firefox.png` names a file, not a theme name: searching for
    // `firefox.png.png` would never match, so strip a known extension.
    let search_name: &str = ["svg", "png", "xpm"]
        .iter()
        .find_map(|extension| {
            icon.strip_suffix(&format!(".{extension}"))
                .filter(|stem| !stem.is_empty())
        })
        .unwrap_or(icon);

    let cache = icon_cache();
    if let Ok(cache) = cache.lock()
        && let Some(cached) = cache.get(search_name)
    {
        return cached.clone();
    }

    let resolved = search_icon_in(&icon_roots(), search_name);
    // Cache hits only, bounded: caching misses forever would hide an
    // icon installed mid-session until restart, and an unbounded cache
    // fed by untrusted .desktop files grows without limit.
    if let Some(path) = &resolved
        && let Ok(mut cache) = cache.lock()
    {
        if cache.len() >= 512 {
            cache.clear();
        }
        cache.insert(search_name.to_string(), Some(path.clone()));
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

    // Empty XDG_DATA_DIRS is invalid per spec and means the defaults;
    // relative entries would search the process working directory.
    let data_dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    for directory in data_dirs
        .split(':')
        .filter(|part| !part.is_empty() && Path::new(part).is_absolute())
    {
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

    // Sort theme directories so the winner does not depend on raw
    // filesystem iteration order (hicolor above always wins first).
    let mut themes: Vec<PathBuf> = fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    themes.sort();
    for theme in themes {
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
    // Applications normally declare app icons, but an Icon= name can also
    // live in devices/places/status/actions/... categories.
    for category in [
        "apps",
        "devices",
        "places",
        "status",
        "actions",
        "emblems",
        "mimetypes",
        "categories",
    ] {
        let scalable = theme
            .join("scalable")
            .join(category)
            .join(format!("{name}.svg"));
        if scalable.is_file() {
            return Some(scalable);
        }

        for size in ["256x256", "128x128", "64x64", "48x48", "32x32", "16x16"] {
            for extension in ["png", "svg", "xpm"] {
                let path = theme
                    .join(size)
                    .join(category)
                    .join(format!("{name}.{extension}"));
                if path.is_file() {
                    return Some(path);
                }
            }
        }

        let dir = theme.join(category);
        for extension in ["svg", "png", "xpm"] {
            let path = dir.join(format!("{name}.{extension}"));
            if path.is_file() {
                return Some(path);
            }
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
