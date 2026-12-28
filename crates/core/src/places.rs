use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::system::SystemInfo;

/// The XDG user folders, as configured for this session.
///
/// Candidates are kept even when the folder does not exist yet. Checking existence
/// here would stat the filesystem on whatever thread builds the sidebar, which
/// is why workers check each candidate before displaying it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XdgDirs {
    pub desktop: Option<PathBuf>,
    pub documents: Option<PathBuf>,
    pub downloads: Option<PathBuf>,
    pub pictures: Option<PathBuf>,
    pub music: Option<PathBuf>,
    pub videos: Option<PathBuf>,
    pub public: Option<PathBuf>,
    pub templates: Option<PathBuf>,
    pub projects: Option<PathBuf>,
}

impl XdgDirs {
    pub fn detect() -> Self {
        Self {
            desktop: dirs::desktop_dir(),
            documents: dirs::document_dir(),
            downloads: dirs::download_dir(),
            pictures: dirs::picture_dir(),
            music: dirs::audio_dir(),
            videos: dirs::video_dir(),
            public: dirs::public_dir(),
            templates: dirs::template_dir(),
            projects: absolute_env("XDG_PROJECTS_DIR")
                .or_else(|| dirs::home_dir().map(|home| home.join("Projects"))),
        }
    }
}

/// A sidebar shortcut in the Places section.
#[derive(Debug, Clone, Serialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub icon: String,
    pub kind: String,
    pub description: String,
    /// Navigation count used to order XDG folders.
    pub usage: u64,
}

impl Place {
    /// Trash stays available even before its files directory exists.
    pub fn always_visible(&self) -> bool {
        self.kind == "trash"
    }

    fn new(
        id: &str,
        name: &str,
        path: impl Into<PathBuf>,
        icon: &str,
        kind: &str,
        description: &str,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            path: path.into(),
            icon: icon.into(),
            kind: kind.into(),
            description: description.into(),
            usage: 0,
        }
    }
}

/// Probe only the first entry, including dotfiles. Worker threads only.
/// Keep inaccessible shortcuts available so navigation can report the error.
pub fn show_place(path: &Path) -> bool {
    match std::fs::read_dir(path) {
        Ok(mut entries) => entries.next().is_some(),
        Err(error) => !matches!(
            error.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
        ),
    }
}

/// Candidates in the default order. Home is pinned first; XDG folders are ordered
/// by how often they have been opened.
pub fn places_for(system: &SystemInfo) -> Vec<Place> {
    places_for_usage(system, &BTreeMap::new())
}

pub fn places_for_usage(system: &SystemInfo, usage: &BTreeMap<String, u64>) -> Vec<Place> {
    places_for_with(system, usage, &XdgDirs::detect())
}

/// Testable seam for the sidebar places.
pub fn places_for_with(
    system: &SystemInfo,
    usage: &BTreeMap<String, u64>,
    dirs: &XdgDirs,
) -> Vec<Place> {
    let mut places = vec![Place::new(
        "home",
        "Home",
        &system.home_dir,
        "home",
        "home",
        "Home folder",
    )];

    let mut xdg = xdg_places(system, dirs);
    // Aliased XDG dirs (e.g. XDG_DOCUMENTS_DIR=$HOME) must not produce a
    // second sidebar entry for a folder already listed.
    xdg.retain(|place| place.path != system.home_dir);
    for place in &mut xdg {
        place.usage = usage.get(&place.id).copied().unwrap_or(0);
    }
    // Stable sort: equal usage keeps the default XDG order.
    xdg.sort_by_key(|place| Reverse(place.usage));
    places.extend(xdg);

    if let Some(directory) = trash_directory() {
        places.push(Place::new(
            "trash",
            "Trash",
            directory.join("files"),
            "trash-can-outline",
            "trash",
            "Trash folder",
        ));
    }

    places
}

/// XDG trash directory. Never stats it: an unready drive must not block the
/// thread that builds the sidebar.
/// An environment variable holding a directory path, accepted only when
/// non-empty and absolute. The XDG basedir spec requires absolute values;
/// an empty or relative override would otherwise silently relocate the
/// trash (or projects) under the process working directory.
fn absolute_env(key: &str) -> Option<PathBuf> {
    let value = std::env::var_os(key)?;
    let path = PathBuf::from(value);
    path.is_absolute().then_some(path)
}

pub fn trash_directory() -> Option<PathBuf> {
    absolute_env("XDG_DATA_HOME")
        .or_else(dirs::data_dir)
        .map(|base| base.join("Trash"))
}

/// Whether `path` is a trash `files` directory. Pure string check so it can
/// run on the Qt thread without touching the disk.
pub fn is_trash_files_dir(path: &Path) -> bool {
    if path.file_name().is_none_or(|name| name != "files") {
        return false;
    }
    let Some(root) = path.parent() else {
        return false;
    };
    root.file_name().is_some_and(|name| {
        // Freedesktop per-user trash dirs are `.Trash-$uid`; requiring a
        // numeric suffix keeps user folders like `~/.Trash-evil` (or a
        // lookalike `~/.Trash-foo` planted by another app) from being
        // treated as trash.
        name == "Trash"
            || name
                .to_string_lossy()
                .strip_prefix(".Trash-")
                .is_some_and(|suffix| {
                    !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
                })
    })
}

fn xdg_places(system: &SystemInfo, dirs: &XdgDirs) -> Vec<Place> {
    let mut places = Vec::new();

    if system.show_desktop_place()
        && let Some(path) = &dirs.desktop
    {
        places.push(Place::new(
            "desktop",
            "Desktop",
            path,
            "monitor",
            "xdg",
            "Desktop folder",
        ));
    }

    push_xdg(
        &mut places,
        "documents",
        "Documents",
        dirs.documents.as_deref(),
        "file-document",
        "Documents folder",
    );
    push_xdg(
        &mut places,
        "downloads",
        "Downloads",
        dirs.downloads.as_deref(),
        "download",
        "Downloads folder",
    );
    push_xdg(
        &mut places,
        "projects",
        "Projects",
        dirs.projects.as_deref(),
        "folder",
        "Projects folder",
    );
    push_xdg(
        &mut places,
        "pictures",
        "Pictures",
        dirs.pictures.as_deref(),
        "image",
        "Pictures folder",
    );
    push_xdg(
        &mut places,
        "music",
        "Music",
        dirs.music.as_deref(),
        "music",
        "Music folder",
    );
    push_xdg(
        &mut places,
        "videos",
        "Videos",
        dirs.videos.as_deref(),
        "video",
        "Videos folder",
    );
    push_xdg(
        &mut places,
        "public",
        "Public",
        dirs.public.as_deref(),
        "folder",
        "Public folder",
    );
    push_xdg(
        &mut places,
        "templates",
        "Templates",
        dirs.templates.as_deref(),
        "folder",
        "Templates folder",
    );

    // Deduplicate aliased XDG folders, keeping the first (default-order)
    // entry for each path.
    let mut seen: Vec<PathBuf> = Vec::new();
    places.retain(|place| {
        if seen.contains(&place.path) {
            false
        } else {
            seen.push(place.path.clone());
            true
        }
    });

    places
}

fn push_xdg(
    places: &mut Vec<Place>,
    id: &str,
    name: &str,
    path: Option<&Path>,
    icon: &str,
    description: &str,
) {
    if let Some(path) = path {
        places.push(Place::new(id, name, path, icon, "xdg", description));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system(tiling: bool, desktop: bool) -> SystemInfo {
        SystemInfo {
            desktop: if desktop {
                "GNOME".into()
            } else {
                "Hyprland".into()
            },
            desktop_label: if desktop {
                "GNOME".into()
            } else {
                "Hyprland".into()
            },
            compositor: if tiling {
                "hyprland".into()
            } else {
                "mutter".into()
            },
            session_type: "wayland".into(),
            is_tiling: tiling,
            has_desktop: desktop,
            home_dir: PathBuf::from("/tmp"),
            desktop_dir: Some(PathBuf::from("/tmp/Desktop")),
            config_dir: PathBuf::from("/tmp/.config"),
            data_dir: PathBuf::from("/tmp/.local/share"),
            default_view: if tiling { "list" } else { "icons" },
        }
    }

    fn dirs() -> XdgDirs {
        XdgDirs {
            desktop: Some(PathBuf::from("/tmp/Desktop")),
            documents: Some(PathBuf::from("/tmp/Documents")),
            downloads: Some(PathBuf::from("/tmp/Downloads")),
            pictures: Some(PathBuf::from("/tmp/Pictures")),
            music: Some(PathBuf::from("/tmp/Music")),
            videos: Some(PathBuf::from("/tmp/Videos")),
            public: None,
            templates: None,
            projects: None,
        }
    }

    #[test]
    fn tiling_session_never_gets_a_desktop_place() {
        let places = places_for_with(&system(true, false), &BTreeMap::new(), &dirs());
        assert!(!places.iter().any(|place| place.id == "desktop"));
        assert_eq!(places.first().map(|place| place.id.as_str()), Some("home"));
        assert!(
            places
                .iter()
                .all(|place| matches!(place.kind.as_str(), "home" | "xdg" | "trash"))
        );
        assert!(!places.iter().any(|place| place.id == "root"));
    }

    #[test]
    fn xdg_folders_are_ordered_by_usage() {
        let usage = BTreeMap::from([
            ("documents".to_string(), 2),
            ("downloads".to_string(), 5),
            ("desktop".to_string(), 1),
        ]);
        let places = places_for_with(&system(false, true), &usage, &dirs());
        assert_eq!(
            places
                .iter()
                .map(|place| place.id.as_str())
                .collect::<Vec<_>>(),
            [
                "home",
                "downloads",
                "documents",
                "desktop",
                "pictures",
                "music",
                "videos",
                "trash"
            ]
        );
        assert_eq!(places[0].usage, 0);
        assert_eq!(places[1].usage, 5);
    }

    #[test]
    fn only_trash_bypasses_the_empty_folder_filter() {
        let places = places_for_with(&system(false, true), &BTreeMap::new(), &dirs());
        let pinned: Vec<_> = places
            .iter()
            .filter(|p| p.always_visible())
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(pinned, ["trash"]);
    }

    #[test]
    fn place_visibility_tracks_the_first_and_last_entry() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("folder");
        assert!(!show_place(&path));
        std::fs::create_dir(&path).unwrap();
        assert!(!show_place(&path));
        let file = path.join(".hidden");
        std::fs::write(&file, []).unwrap();
        assert!(show_place(&path));
        std::fs::remove_file(file).unwrap();
        assert!(!show_place(&path));
        std::fs::create_dir(path.join("child")).unwrap();
        assert!(show_place(&path));
    }

    #[test]
    fn recognises_trash_files_folders() {
        assert!(is_trash_files_dir(Path::new(
            "/home/u/.local/share/Trash/files"
        )));
        assert!(is_trash_files_dir(Path::new("/mnt/d/.Trash-1000/files")));
        assert!(!is_trash_files_dir(Path::new("/home/u/Documents")));
        assert!(!is_trash_files_dir(Path::new(
            "/home/u/.local/share/Trash/info"
        )));
    }

    #[test]
    fn equal_usage_keeps_the_default_order() {
        let places = places_for_with(&system(false, true), &BTreeMap::new(), &dirs());
        assert_eq!(
            places
                .iter()
                .map(|place| place.id.as_str())
                .collect::<Vec<_>>(),
            [
                "home",
                "desktop",
                "documents",
                "downloads",
                "pictures",
                "music",
                "videos",
                "trash"
            ]
        );
    }

    #[test]
    fn missing_xdg_folders_still_appear_without_statting_them() {
        let missing = XdgDirs {
            documents: Some(PathBuf::from("/definitely/not/a/real/Documents")),
            ..XdgDirs::default()
        };
        let places = places_for_with(&system(false, true), &BTreeMap::new(), &missing);
        assert!(places.iter().any(|place| place.id == "documents"));
        assert!(places.iter().all(|place| place.id != "desktop"));
    }

    #[test]
    fn projects_place_uses_the_configured_directory() {
        let dirs = XdgDirs {
            projects: Some(PathBuf::from("/tmp/Projects")),
            ..XdgDirs::default()
        };
        let places = places_for_with(&system(false, true), &BTreeMap::new(), &dirs);
        assert!(
            places
                .iter()
                .any(|place| place.id == "projects" && place.path == Path::new("/tmp/Projects"))
        );
    }
}
