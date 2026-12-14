//! `.desktop` parsing for launching entries and resolving default apps.
//!
//! Aperture never consults the system icon theme: `.desktop` files display
//! with the generic curated MDI application icon like every other file.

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

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn env_path_list(key: &str, defaults: &[&str]) -> Vec<PathBuf> {
    match std::env::var_os(key) {
        Some(value) => {
            let dirs: Vec<PathBuf> = std::env::split_paths(&value).collect();
            if dirs.is_empty() {
                defaults.iter().map(PathBuf::from).collect()
            } else {
                dirs
            }
        }
        None => defaults.iter().map(PathBuf::from).collect(),
    }
}

fn home_dir() -> PathBuf {
    env_path("HOME").unwrap_or_default()
}

fn mimeapps_files() -> Vec<PathBuf> {
    let mut files = vec![
        env_path("XDG_CONFIG_HOME")
            .unwrap_or_else(|| home_dir().join(".config"))
            .join("mimeapps.list"),
    ];
    files.extend(
        env_path_list("XDG_CONFIG_DIRS", &["/etc/xdg"])
            .iter()
            .map(|dir| dir.join("mimeapps.list")),
    );
    files
}

fn applications_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        env_path("XDG_DATA_HOME")
            .unwrap_or_else(|| home_dir().join(".local").join("share"))
            .join("applications"),
    ];
    dirs.extend(
        env_path_list("XDG_DATA_DIRS", &["/usr/local/share", "/usr/share"])
            .iter()
            .map(|dir| dir.join("applications")),
    );
    dirs
}

/// First existing desktop id listed for `mime` in a mimeapps text.
fn default_id_in(text: &str, mime: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
    let mut in_default = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_default = line.eq_ignore_ascii_case("[Default Applications]");
            continue;
        }
        if !in_default {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case(mime) {
            continue;
        }
        for id in value.split(';') {
            let id = id.trim();
            if !id.is_empty() && exists(id) {
                return Some(id.to_string());
            }
        }
    }
    None
}

fn default_desktop_id(mime: &str) -> Option<String> {
    let dirs = applications_dirs();
    let exists = |id: &str| dirs.iter().any(|dir| dir.join(id).is_file());
    for file in mimeapps_files() {
        let Ok(metadata) = fs::metadata(&file) else {
            continue;
        };
        if !metadata.is_file() || metadata.len() > MAX_DESKTOP_BYTES {
            continue;
        }
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        if let Some(id) = default_id_in(&text, mime, exists) {
            return Some(id);
        }
    }
    None
}

/// Display name of the application the desktop is configured to open
/// `path` with, from `mimeapps.list` defaults — for "Open with …"
/// menu labels. Results are cached per MIME type: callers are UI
/// threads building menus, and the files read are small local
/// config files, never user data on slow volumes.
pub fn default_app_name(path: &Path) -> Option<String> {
    let mime = mime_guess::from_path(path)
        .first_or_octet_stream()
        .essence_str()
        .to_string();
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let cached = cache
        .lock()
        .ok()
        .and_then(|guard| guard.get(&mime).cloned());
    if let Some(cached) = cached {
        return cached;
    }
    let resolved = default_desktop_id(&mime).and_then(|id| {
        applications_dirs().iter().find_map(|dir| {
            let entry = DesktopEntry::parse(&dir.join(&id))?;
            entry.name.filter(|name| !name.is_empty())
        })
    });
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 4096 {
            guard.clear();
        }
        guard.insert(mime, resolved.clone());
    }
    resolved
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
    fn default_id_picks_first_existing_default() {
        let text = "\
[Added Associations]
application/pdf=other.desktop;

[Default Applications]
application/pdf=missing.desktop;evince.desktop;
text/plain=gedit.desktop;
";
        let exists = |id: &str| id == "evince.desktop" || id == "gedit.desktop";
        assert_eq!(
            default_id_in(text, "application/pdf", exists).as_deref(),
            Some("evince.desktop")
        );
        assert_eq!(
            default_id_in(text, "TEXT/PLAIN", exists).as_deref(),
            Some("gedit.desktop")
        );
        assert_eq!(default_id_in(text, "image/png", exists), None);
    }
}
