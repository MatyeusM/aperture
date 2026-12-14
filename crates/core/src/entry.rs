use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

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

    /// Build the entry for one named child of `parent` directly (two
    /// stats on the child itself), without scanning the parent. Used to
    /// apply single-file watcher events.
    pub fn from_child(parent: &Path, name: &std::ffi::OsStr) -> Option<Self> {
        Self::from_components(parent.join(name), name.to_os_string())
    }

    fn from_components(path: PathBuf, file_name: std::ffi::OsString) -> Option<Self> {
        let name = file_name.to_string_lossy().into_owned();
        let hidden = name.starts_with('.');
        // Borrowed slice of the original-case extension: classification
        // compares case-insensitively, so no lowercased copy is allocated
        // here (the stored field below is the only one).
        let extension_raw = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default();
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
                let kind = kind_for_extension(&path, extension_raw, is_dir, &metadata);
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

        let extension = extension_raw.to_ascii_lowercase();

        Some(Self {
            name,
            path,
            is_dir,
            is_symlink,
            size,
            modified,
            extension,
            kind,
            hidden,
            icon: kind.icon(),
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
            && let Some(found) = entries
                .filter_map(Result::ok)
                .find(|entry| entry.file_name() == file_name)
        {
            Self::from_dir_entry(&found)
        } else {
            // Execute-only parents (mode 0111) cannot be listed but the entry
            // itself is reachable by path: build directly from its metadata.
            Self::from_components(path.to_path_buf(), file_name.to_os_string())
        }
    }

    /// Hash of exactly the values a listing row renders (see
    /// `listing::same_listing`): path, name, type, displayed size and
    /// modified minute, kind/icon/description, hidden, and
    /// symlink-ness. `item_count` is excluded — it is filled in later by
    /// a background pass and must not by itself mark a listing changed.
    /// Used to fingerprint whole listings on worker threads so change
    /// detection never clones entries just to compare them.
    pub fn rendered_hash(&self) -> u64 {
        fn mix(state: &mut u64, bytes: &[u8]) {
            for byte in bytes {
                *state ^= u64::from(*byte);
                *state = state.wrapping_mul(0x0000_0100_0000_01b3);
            }
            *state ^= 0xff;
            *state = state.wrapping_mul(0x0000_0100_0000_01b3);
        }
        fn mix_path(state: &mut u64, path: &Path) {
            #[cfg(unix)]
            {
                use std::os::unix::ffi::OsStrExt;
                mix(state, path.as_os_str().as_bytes());
            }
            #[cfg(not(unix))]
            {
                mix(state, path.to_string_lossy().as_bytes());
            }
        }

        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        mix_path(&mut hash, &self.path);
        mix(&mut hash, self.name.as_bytes());
        mix(
            &mut hash,
            &[
                u8::from(self.is_dir),
                u8::from(self.is_symlink),
                u8::from(self.hidden),
            ],
        );
        mix(&mut hash, human_size(self.size).as_bytes());
        mix(&mut hash, format_modified(self.modified).as_bytes());
        mix(&mut hash, &[self.kind as u8]);
        mix(&mut hash, self.icon.as_bytes());
        mix(&mut hash, self.description.as_bytes());
        hash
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

/// Case-insensitive extension match without allocating a lowercased copy:
/// classification runs for every entry in a listing.
fn extension_is(extension: &str, choices: &[&str]) -> bool {
    choices
        .iter()
        .any(|choice| extension.eq_ignore_ascii_case(choice))
}

/// Classify a path by extension, with a MIME fallback for unknown types.
pub fn kind_for(path: &Path, is_dir: bool, metadata: &fs::Metadata) -> FileKind {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    kind_for_extension(path, extension, is_dir, metadata)
}

fn kind_for_extension(
    path: &Path,
    extension: &str,
    is_dir: bool,
    metadata: &fs::Metadata,
) -> FileKind {
    if is_dir {
        return FileKind::Folder;
    }

    if crate::archive::detect(path).is_some() {
        return FileKind::Archive;
    }

    if extension.eq_ignore_ascii_case("desktop") {
        return FileKind::Desktop;
    }

    if is_image_extension(extension) {
        return FileKind::Image;
    }
    if extension_is(
        extension,
        &[
            "mp4", "mkv", "webm", "mov", "avi", "m4v", "mpg", "mpeg", "ogv",
        ],
    ) {
        return FileKind::Video;
    }
    if extension_is(
        extension,
        &[
            "mp3", "flac", "ogg", "oga", "wav", "m4a", "opus", "aac", "wma", "mid",
        ],
    ) {
        return FileKind::Audio;
    }
    if extension.eq_ignore_ascii_case("pdf") {
        return FileKind::Pdf;
    }
    if extension_is(extension, &["xls", "xlsx", "ods", "csv"]) {
        return FileKind::Spreadsheet;
    }
    if extension_is(extension, &["ppt", "pptx", "odp"]) {
        return FileKind::Presentation;
    }
    if extension_is(extension, &["doc", "docx", "odt", "rtf", "pages", "epub"]) {
        return FileKind::Document;
    }
    if extension_is(
        extension,
        &[
            "rs", "py", "js", "mjs", "cjs", "ts", "tsx", "jsx", "c", "h", "cc", "cpp", "cxx",
            "hpp", "cs", "go", "java", "kt", "kts", "rb", "php", "sh", "bash", "zsh", "fish",
            "lua", "sql", "html", "htm", "css", "scss", "sass", "json", "yaml", "yml", "toml",
            "xml", "ini", "conf", "nix", "vue", "svelte", "swift", "dart", "zig", "ex", "exs",
            "erl", "hrl", "hs", "ml", "clj", "cljs", "vim",
        ],
    ) {
        return FileKind::Code;
    }
    if extension_is(
        extension,
        &["txt", "md", "markdown", "rst", "log", "org", "tex", "adoc"],
    ) {
        return FileKind::Text;
    }
    if extension_is(extension, &["ttf", "otf", "woff", "woff2"]) {
        return FileKind::Font;
    }
    if extension_is(extension, &["iso", "img", "dmg", "vhd", "vhdx"]) {
        return FileKind::DiskImage;
    }

    // Windows programs run here via Wine (see `launch_executable`); they
    // need no +x bit, and must not fall through to the desktop opener,
    // which resolves `.exe` to an archiver on some systems.
    if extension_is(extension, &["exe", "msi", "bat", "cmd", "com"]) {
        return FileKind::Executable;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 != 0 {
            return FileKind::Executable;
        }
    }

    if let Some(mime) = cached_mime(extension, path) {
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
    extension_is(
        extension,
        &[
            "png", "jpg", "jpeg", "jpe", "gif", "webp", "bmp", "tif", "tiff", "ico", "svg", "svgz",
            "avif", "heic", "heif", "qoi", "jxl", "exr", "hdr", "tga", "pnm", "ppm", "pgm", "pbm",
            "dds",
        ],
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

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's
/// algorithm). Callers validate month/day ranges first.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = ((month + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Inverse of [`days_from_civil`].
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Seconds since the Unix epoch for a UTC civil date-time, with range
/// validation (including month lengths and leap years).
pub(crate) fn epoch_seconds_from_civil(
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
) -> Option<i64> {
    if !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return None,
    };
    if day == 0 || day > days_in_month {
        return None;
    }
    Some(
        days_from_civil(year, month, day) * 86_400
            + hour as i64 * 3_600
            + minute as i64 * 60
            + second as i64,
    )
}

pub fn format_modified(time: Option<SystemTime>) -> String {
    let Some(time) = time else {
        return "—".into();
    };
    let secs = match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(duration) => duration.as_secs().min(i64::MAX as u64) as i64,
        Err(error) => -(error.duration().as_secs() as i64),
    };
    #[cfg(unix)]
    {
        let t = secs as libc::time_t;
        // SAFETY: localtime_r writes into the caller-provided tm and
        // returns null on failure (out-of-range time), handled below.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let result = unsafe { libc::localtime_r(&t, &mut tm) };
        if !result.is_null() {
            return format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                tm.tm_year + 1900,
                tm.tm_mon + 1,
                tm.tm_mday,
                tm.tm_hour,
                tm.tm_min
            );
        }
    }
    // Fallback (non-unix, or localtime failure): UTC civil time.
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        rem / 3_600,
        rem % 3_600 / 60
    )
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
    fn civil_conversions_round_trip_and_validate() {
        assert_eq!(epoch_seconds_from_civil(1970, 1, 1, 0, 0, 0), Some(0));
        assert_eq!(
            epoch_seconds_from_civil(2000, 1, 1, 0, 0, 0),
            Some(946_684_800)
        );
        assert!(epoch_seconds_from_civil(2024, 2, 29, 12, 30, 15).is_some());
        assert_eq!(epoch_seconds_from_civil(2023, 2, 29, 0, 0, 0), None);
        assert_eq!(epoch_seconds_from_civil(2024, 13, 1, 0, 0, 0), None);
        assert_eq!(epoch_seconds_from_civil(2024, 1, 1, 24, 0, 0), None);
        for (year, month, day) in [(1970, 1, 1), (1999, 12, 31), (2024, 2, 29), (2100, 3, 1)] {
            let secs = epoch_seconds_from_civil(year, month, day, 0, 0, 0).unwrap();
            assert_eq!(civil_from_days(secs.div_euclid(86_400)), (year, month, day));
        }
    }

    #[test]
    fn archive_extensions_win_over_image_mime() {
        assert!(is_image_extension("png"));
        assert!(!is_image_extension("zip"));
    }

    #[test]
    fn desktop_files_use_generic_mdi_icon() {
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
        // Aperture uses only its curated MDI set: a `.desktop` file's
        // declared `Icon=` is deliberately ignored for display.
        assert_eq!(entry.icon, "application");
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
        assert_eq!(entry.icon, "application");
    }
}
