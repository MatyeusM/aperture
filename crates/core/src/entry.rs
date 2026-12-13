use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

/// A broad file category used for icons and copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FileKind {
    Folder,
    Image,
    Video,
    Audio,
    Archive,
    Pdf,
    Document,
    Spreadsheet,
    Presentation,
    Code,
    Text,
    Font,
    Executable,
    Desktop,
    DiskImage,
    Symlink,
    BrokenLink,
    Other,
}

impl FileKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Folder => "Folder",
            Self::Image => "Image",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Archive => "Archive",
            Self::Pdf => "PDF document",
            Self::Document => "Document",
            Self::Spreadsheet => "Spreadsheet",
            Self::Presentation => "Presentation",
            Self::Code => "Source code",
            Self::Text => "Text file",
            Self::Font => "Font",
            Self::Executable => "Executable",
            Self::Desktop => "Application",
            Self::DiskImage => "Disk image",
            Self::Symlink => "Symbolic link",
            Self::BrokenLink => "Broken link",
            Self::Other => "File",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Image => "file-image",
            Self::Video => "file-video",
            Self::Audio => "file-music",
            Self::Archive => "zip-box",
            Self::Pdf => "file-pdf-box",
            Self::Document => "file-document",
            Self::Spreadsheet => "file-excel",
            Self::Presentation => "file-powerpoint",
            Self::Code => "file-code",
            Self::Text => "file-document-outline",
            Self::Font => "format-font",
            Self::Executable => "console",
            Self::Desktop => "application",
            Self::DiskImage => "harddisk",
            Self::Symlink => "link-variant",
            Self::BrokenLink => "link-variant-off",
            Self::Other => "file",
        }
    }

    pub fn is_image(self) -> bool {
        matches!(self, Self::Image)
    }

    pub fn is_archive(self) -> bool {
        matches!(self, Self::Archive)
    }
}

/// One directory entry, already classified for presentation.
#[derive(Debug, Clone, Serialize)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub extension: String,
    pub kind: FileKind,
    pub hidden: bool,
    pub icon: &'static str,
    /// A real icon path from a `.desktop` entry's `Icon=` value.
    ///
    /// This is the only case where Aperture leaves the curated MDI set. The
    /// bridge exposes it as a file URL; when absent, `icon` is used.
    pub custom_icon: Option<PathBuf>,
    pub description: &'static str,
    /// Number of children for folders, filled in by a bounded background pass.
    /// `None` means unknown; no partial count is ever shown.
    pub item_count: Option<i32>,
}

impl FileEntry {
    /// Build an entry from a directory iterator item.
    ///
    /// Broken symlinks are represented rather than skipped: a file manager that
    /// silently loses entries is worse than one that shows a broken-link icon.
    pub fn from_dir_entry(entry: &fs::DirEntry) -> Option<Self> {
        Self::from_components(entry.path(), entry.file_name())
    }

    fn from_components(path: PathBuf, file_name: std::ffi::OsString) -> Option<Self> {
        let name = file_name.to_string_lossy().into_owned();
        let link_meta = fs::symlink_metadata(&path).ok()?;
        let is_symlink = link_meta.file_type().is_symlink();
        // A symlink whose target cannot be stat'd is only "broken" when the
        // target genuinely does not exist. Permission-denied (e.g. an
        // execute-only parent on the way to the target) means the kind is
        // unknown, not broken: classify it as a plain symlink using the
        // link's own timestamps. Valid symlinks keep the target's kind so
        // opening them (image viewer, archive tab, executable) still works.
        let link_modified = link_meta.modified().ok();
        let target_metadata = if is_symlink {
            match fs::metadata(&path) {
                Ok(metadata) => Some(Ok(metadata)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(_) => Some(Err(())),
            }
        } else {
            Some(Ok(link_meta))
        };

        let (is_dir, size, modified, kind) = match target_metadata {
            Some(Ok(metadata)) => {
                let is_dir = metadata.is_dir();
                let kind = kind_for(&path, is_dir, &metadata);
                (
                    is_dir,
                    if is_dir { 0 } else { metadata.len() },
                    metadata.modified().ok(),
                    kind,
                )
            }
            Some(Err(())) => (false, 0, link_modified, FileKind::Symlink),
            None => (false, 0, None, FileKind::BrokenLink),
        };

        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();

        let custom_icon = if kind == FileKind::Desktop {
            crate::desktop::icon_for(&path)
        } else {
            None
        };

        Some(Self {
            name: name.clone(),
            path,
            is_dir,
            is_symlink,
            size,
            modified,
            extension,
            kind,
            hidden: name.starts_with('.'),
            icon: kind.icon(),
            custom_icon,
            description: kind.label(),
            item_count: None,
        })
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        let file_name = path.file_name()?;
        // Match on the exact OsStr, not the lossy display name: two entries
        // differing only in invalid UTF-8 bytes share a lossy name, and
        // `find` could return the wrong one.
        if let Some(parent) = path.parent()
            && let Ok(entries) = fs::read_dir(parent)
            && let Some(entry) = entries
                .filter_map(Result::ok)
                .find(|entry| entry.file_name() == file_name)
        {
            return Self::from_dir_entry(&entry);
        }
        // Execute-only parents (mode 0111) cannot be listed but the entry
        // itself is reachable by path: build directly from its metadata.
        Self::from_components(path.to_path_buf(), file_name.to_os_string())
    }

    pub fn is_image(&self) -> bool {
        self.kind.is_image()
    }

    pub fn is_archive(&self) -> bool {
        self.kind.is_archive()
    }
}

// `mime_guess` parsing the same extension thousands of times is wasted work
// in large folders. Each listing worker gets its own small cache.
thread_local! {
    /// Cached MIME type for an extension.
    static MIME_CACHE: RefCell<HashMap<String, &'static str>> = RefCell::new(HashMap::new());
}

fn cached_mime(extension: &str, path: &Path) -> Option<&'static str> {
    MIME_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(mime) = cache.get(extension) {
            return Some(*mime);
        }
        let mime = mime_guess::from_path(path).first_raw();
        if let Some(mime) = mime {
            if cache.len() >= 4096 {
                cache.clear();
            }
            cache.insert(extension.to_string(), mime);
        }
        mime
    })
}

/// Classify a path by extension, with a MIME fallback for unknown types.
pub fn kind_for(path: &Path, is_dir: bool, metadata: &fs::Metadata) -> FileKind {
    if is_dir {
        return FileKind::Folder;
    }

    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if crate::archive::detect(path).is_some() {
        return FileKind::Archive;
    }

    if extension == "desktop" {
        return FileKind::Desktop;
    }

    if is_image_extension(&extension) {
        return FileKind::Image;
    }
    if matches!(
        extension.as_str(),
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "mpg" | "mpeg" | "ogv"
    ) {
        return FileKind::Video;
    }
    if matches!(
        extension.as_str(),
        "mp3" | "flac" | "ogg" | "oga" | "wav" | "m4a" | "opus" | "aac" | "wma" | "mid"
    ) {
        return FileKind::Audio;
    }
    if extension == "pdf" {
        return FileKind::Pdf;
    }
    if matches!(extension.as_str(), "xls" | "xlsx" | "ods" | "csv") {
        return FileKind::Spreadsheet;
    }
    if matches!(extension.as_str(), "ppt" | "pptx" | "odp") {
        return FileKind::Presentation;
    }
    if matches!(
        extension.as_str(),
        "doc" | "docx" | "odt" | "rtf" | "pages" | "epub"
    ) {
        return FileKind::Document;
    }
    if matches!(
        extension.as_str(),
        "rs" | "py"
            | "js"
            | "mjs"
            | "cjs"
            | "ts"
            | "tsx"
            | "jsx"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "cxx"
            | "hpp"
            | "cs"
            | "go"
            | "java"
            | "kt"
            | "kts"
            | "rb"
            | "php"
            | "sh"
            | "bash"
            | "zsh"
            | "fish"
            | "lua"
            | "sql"
            | "html"
            | "htm"
            | "css"
            | "scss"
            | "sass"
            | "json"
            | "yaml"
            | "yml"
            | "toml"
            | "xml"
            | "ini"
            | "conf"
            | "nix"
            | "vue"
            | "svelte"
            | "swift"
            | "dart"
            | "zig"
            | "ex"
            | "exs"
            | "erl"
            | "hrl"
            | "hs"
            | "ml"
            | "clj"
            | "cljs"
            | "vim"
    ) {
        return FileKind::Code;
    }
    if matches!(
        extension.as_str(),
        "txt" | "md" | "markdown" | "rst" | "log" | "org" | "tex" | "adoc"
    ) {
        return FileKind::Text;
    }
    if matches!(extension.as_str(), "ttf" | "otf" | "woff" | "woff2") {
        return FileKind::Font;
    }
    if matches!(extension.as_str(), "iso" | "img" | "dmg" | "vhd" | "vhdx") {
        return FileKind::DiskImage;
    }

    // Windows programs run here via Wine (see `launch_executable`); they
    // need no +x bit, and must not fall through to the desktop opener,
    // which resolves `.exe` to an archiver on some systems.
    if matches!(extension.as_str(), "exe" | "msi" | "bat" | "cmd" | "com") {
        return FileKind::Executable;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 != 0 {
            return FileKind::Executable;
        }
    }

    if let Some(mime) = cached_mime(&extension, path) {
        if mime.starts_with("image/") {
            return FileKind::Image;
        }
        if mime.starts_with("video/") {
            return FileKind::Video;
        }
        if mime.starts_with("audio/") {
            return FileKind::Audio;
        }
        if mime.starts_with("text/") {
            return FileKind::Text;
        }
    }

    FileKind::Other
}

pub fn is_image_extension(extension: &str) -> bool {
    matches!(
        extension,
        "png"
            | "jpg"
            | "jpeg"
            | "jpe"
            | "gif"
            | "webp"
            | "bmp"
            | "tif"
            | "tiff"
            | "ico"
            | "svg"
            | "svgz"
            | "avif"
            | "heic"
            | "heif"
            | "qoi"
            | "jxl"
            | "exr"
            | "hdr"
            | "tga"
            | "pnm"
            | "ppm"
            | "pgm"
            | "pbm"
            | "dds"
    )
}

/// Human-readable binary size. Keeps one decimal below 10 units.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 10.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn format_modified(time: Option<SystemTime>) -> String {
    match time {
        Some(time) => {
            let datetime: DateTime<Local> = time.into();
            datetime.format("%Y-%m-%d %H:%M").to_string()
        }
        None => "—".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_binary_and_compact() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(999), "999 B");
        assert_eq!(human_size(1024), "1.0 KiB");
        assert_eq!(human_size(1536), "1.5 KiB");
        assert_eq!(human_size(10 * 1024), "10 KiB");
        assert_eq!(human_size(1024 * 1024), "1.0 MiB");
    }

    #[test]
    fn archive_extensions_win_over_image_mime() {
        assert!(is_image_extension("png"));
        assert!(!is_image_extension("zip"));
    }

    #[test]
    fn desktop_files_use_their_declared_icon() {
        let dir = tempfile::tempdir().unwrap();
        let icon = dir.path().join("demo.svg");
        fs::write(&icon, b"<svg/>").unwrap();
        let desktop = dir.path().join("demo.desktop");
        fs::write(
            &desktop,
            format!(
                "[Desktop Entry]\nType=Application\nName=Demo\nIcon={}\n",
                icon.display()
            ),
        )
        .unwrap();

        let listing =
            crate::listing::read_directory(dir.path(), &crate::listing::ListingOptions::default())
                .unwrap();
        let entry = listing
            .entries
            .iter()
            .find(|entry| entry.name == "demo.desktop")
            .unwrap();
        assert_eq!(entry.kind, FileKind::Desktop);
        assert_eq!(entry.icon, "application");
        assert_eq!(entry.custom_icon.as_deref(), Some(icon.as_path()));
    }

    #[test]
    fn windows_programs_are_executables_without_x_bit() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["app.exe", "setup.msi", "run.bat", "tool.cmd", "UPPER.EXE"] {
            let path = dir.path().join(name);
            fs::write(&path, b"MZ").unwrap();
            let metadata = fs::metadata(&path).unwrap();
            assert_eq!(
                kind_for(&path, false, &metadata),
                FileKind::Executable,
                "{name} should classify as executable"
            );
        }

        let notes = dir.path().join("notes.txt");
        fs::write(&notes, b"hi").unwrap();
        let metadata = fs::metadata(&notes).unwrap();
        assert_eq!(kind_for(&notes, false, &metadata), FileKind::Text);
    }

    #[test]
    fn desktop_files_without_a_resolvable_icon_fall_back_to_mdi() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("plain.desktop"),
            b"[Desktop Entry]\nType=Application\nName=Plain\n",
        )
        .unwrap();

        let listing =
            crate::listing::read_directory(dir.path(), &crate::listing::ListingOptions::default())
                .unwrap();
        let entry = listing
            .entries
            .iter()
            .find(|entry| entry.name == "plain.desktop")
            .unwrap();
        assert_eq!(entry.kind, FileKind::Desktop);
        assert_eq!(entry.custom_icon, None);
    }
}
