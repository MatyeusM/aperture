//! Archive detection, listing, and safe extraction.
//!
//! ZIP, TAR (plain, gzip, xz, bzip2, zstd), and 7z are handled natively. RAR
//! uses `7z` when installed and falls back to `unrar`; a missing tool produces
//! [`ArchiveError::MissingTool`] so the UI can explain what to install.
//!
//! This crate is linked into the shipped binary for its
//! `--archive-helper` child-process mode (see `helper`): the UI process
//! itself never parses archives, it delegates here via a one-shot
//! child of the same executable.

mod cache;
mod detect;
mod error;
mod external;
mod extract;
mod info;
mod path;
mod sevenz;
mod tar;
mod time;
mod zip;

pub mod helper;

pub use cache::{cached_entry_sources, extract_temporary};
pub use detect::{detect, is_archive, list};
pub use error::ArchiveError;
pub use extract::{
    create_archive, default_extract_dir, extract, extraction_destination,
    extraction_destination_from_entries,
};
pub use info::{ArchiveInfo, ArchiveListing};
pub(crate) use time::{epoch_seconds_from_civil, nt_time_to_system_time, zip_time_to_system_time};

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

pub use path::{safe_join, safe_relative_path, sanitize_display_name};

/// Hard limits applied to every backend's declared metadata before any
/// bytes are written. Without them a few-hundred-byte `.tar.zst` or `.7z`
/// can expand to hundreds of gigabytes (or a listing to millions of
/// entries) with no cancellation path.
pub(crate) const MAX_ENTRIES: usize = 100_000;
pub(crate) const MAX_TOTAL_BYTES: u64 = 8 * 1024 * 1024 * 1024;
pub(crate) const MAX_SYMLINK_TARGET_BYTES: u64 = 4096;

/// Reject a listing whose declared entry count or total size exceeds the
/// safety budgets. Called by every backend's `list` and by extraction
/// pre-passes over declared sizes.
pub(crate) fn enforce_limits(entries: &[ArchiveEntry]) -> Result<(), ArchiveError> {
    if entries.len() > MAX_ENTRIES {
        return Err(ArchiveError::Corrupt(format!(
            "archive has more than {MAX_ENTRIES} entries"
        )));
    }
    let total: u64 = entries.iter().fold(0u64, |total, entry| {
        total.saturating_add(if entry.is_dir { 0 } else { entry.size })
    });
    if total > MAX_TOTAL_BYTES {
        return Err(ArchiveError::Corrupt(format!(
            "archive expands to more than {} bytes",
            MAX_TOTAL_BYTES
        )));
    }
    Ok(())
}

/// A supported archive container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArchiveFormat {
    Zip,
    Tar,
    TarGz,
    TarXz,
    TarBz2,
    TarZst,
    SevenZ,
    Rar,
}

impl ArchiveFormat {
    /// Detect by file name. Longest suffixes win: `.tar.gz` before `.gz`.
    /// Compares raw bytes case-insensitively: classification runs per
    /// directory entry, so no lowercased copy of the name is allocated.
    pub fn from_path(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_string_lossy();
        let bytes = name.as_bytes();
        let ends_with = |suffix: &str| {
            bytes.len() >= suffix.len()
                && bytes[bytes.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes())
        };

        for (suffix, format) in [
            (".tar.gz", Self::TarGz),
            (".tar.xz", Self::TarXz),
            (".tar.bz2", Self::TarBz2),
            (".tar.zst", Self::TarZst),
            (".tgz", Self::TarGz),
            (".txz", Self::TarXz),
            (".tbz2", Self::TarBz2),
            (".tbz", Self::TarBz2),
            (".tzst", Self::TarZst),
        ] {
            if ends_with(suffix) {
                return Some(format);
            }
        }

        let extension = &bytes[bytes.iter().rposition(|byte| *byte == b'.')? + 1..];
        if extension.eq_ignore_ascii_case(b"zip") {
            Some(Self::Zip)
        } else if extension.eq_ignore_ascii_case(b"tar") {
            Some(Self::Tar)
        } else if extension.eq_ignore_ascii_case(b"7z") {
            Some(Self::SevenZ)
        } else if extension.eq_ignore_ascii_case(b"rar") {
            Some(Self::Rar)
        } else {
            None
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Zip => "ZIP",
            Self::Tar => "TAR",
            Self::TarGz => "TAR.GZ",
            Self::TarXz => "TAR.XZ",
            Self::TarBz2 => "TAR.BZ2",
            Self::TarZst => "TAR.ZST",
            Self::SevenZ => "7Z",
            Self::Rar => "RAR",
        }
    }

    pub fn is_tar(self) -> bool {
        matches!(
            self,
            Self::Tar | Self::TarGz | Self::TarXz | Self::TarBz2 | Self::TarZst
        )
    }

    pub fn is_external(self) -> bool {
        matches!(self, Self::Rar)
    }
}

/// One entry inside an archive, already prepared for display.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveEntry {
    /// Safe-for-display path using `/` separators.
    pub path: String,
    /// Last component of `path`.
    pub name: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub compressed_size: Option<u64>,
    pub modified: Option<SystemTime>,
    pub encrypted: bool,
    /// False when the original name would escape the extraction root.
    pub safe: bool,
    /// Unix permissions, when the container stores them.
    pub mode: Option<u32>,
}

impl ArchiveEntry {
    /// Build an entry from a raw archive name, sanitizing only for display.
    pub fn from_raw(raw: &str) -> Self {
        let path = sanitize_display_name(raw);
        let name = path
            .rsplit_once('/')
            .map(|(_, name)| name.to_string())
            .unwrap_or_else(|| path.clone());
        Self {
            path,
            name,
            is_dir: false,
            is_symlink: false,
            size: 0,
            compressed_size: None,
            modified: None,
            encrypted: false,
            safe: safe_relative_path(raw).is_ok(),
            mode: None,
        }
    }

    /// Number of path separators, used to indent tree-style listings.
    pub fn depth(&self) -> u32 {
        self.path.matches('/').count() as u32
    }
}

fn normalize_archive_path(path: &str) -> String {
    split_archive_path(path).join("/")
}

fn split_archive_path(path: &str) -> Vec<&str> {
    path.split('/')
        .filter(|part| !part.is_empty() && *part != "." && *part != "..")
        .collect()
}

/// What one extraction actually wrote.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExtractReport {
    pub destination: PathBuf,
    pub files: usize,
    pub folders: usize,
    pub bytes: u64,
    /// Entries deliberately not written (unsafe or unsupported symlinks).
    pub skipped: Vec<String>,
}

impl ExtractReport {
    pub fn new(destination: &Path) -> Self {
        Self {
            destination: destination.to_path_buf(),
            ..Self::default()
        }
    }

    pub fn summary(&self) -> String {
        if self.files == 0 && self.folders == 0 {
            return "Nothing to extract".into();
        }
        let mut parts = vec![format!("{} files", self.files)];
        if self.folders > 0 {
            parts.push(format!("{} folders", self.folders));
        }
        if !self.skipped.is_empty() {
            parts.push(format!("{} skipped", self.skipped.len()));
        }
        parts.join(" · ")
    }
}

fn unsupported(path: &Path) -> ArchiveError {
    ArchiveError::Unsupported(
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string()),
    )
}

pub(crate) fn password_or_empty(password: Option<&str>) -> sevenz_rust2::Password {
    match password {
        Some(password) if !password.is_empty() => sevenz_rust2::Password::from(password),
        _ => sevenz_rust2::Password::empty(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::extract::single_top_level_name;
    use super::*;

    #[test]
    fn detects_compound_suffixes_before_simple_ones() {
        assert_eq!(
            ArchiveFormat::from_path(Path::new("photos.TAR.GZ")),
            Some(ArchiveFormat::TarGz)
        );
        assert_eq!(
            ArchiveFormat::from_path(Path::new("backup.tgz")),
            Some(ArchiveFormat::TarGz)
        );
        assert_eq!(
            ArchiveFormat::from_path(Path::new("source.tar.zst")),
            Some(ArchiveFormat::TarZst)
        );
        assert_eq!(ArchiveFormat::from_path(Path::new("notes.txt")), None);
        assert_eq!(
            ArchiveFormat::from_path(Path::new("thing.ZIP")),
            Some(ArchiveFormat::Zip)
        );
    }

    #[test]
    fn info_counts_and_sorts() {
        let mut folder = ArchiveEntry::from_raw("b/");
        folder.is_dir = true;
        let mut file = ArchiveEntry::from_raw("b/file10.txt");
        file.size = 10;
        let mut unsafe_entry = ArchiveEntry::from_raw("../escape.txt");
        unsafe_entry.size = 5;

        let info = ArchiveInfo::new(
            Path::new("x.zip"),
            ArchiveFormat::Zip,
            vec![file, folder, unsafe_entry],
        );
        assert_eq!(info.folder_count, 1);
        assert_eq!(info.file_count, 2);
        assert_eq!(info.total_size, 15);
        assert_eq!(info.unsafe_entries, 1);
        assert_eq!(
            info.entries
                .iter()
                .find(|entry| entry.is_dir)
                .map(|entry| entry.path.as_str()),
            Some("b")
        );
    }

    #[test]
    fn root_entries_are_hidden() {
        let root = ArchiveEntry::from_raw("./");
        let file = ArchiveEntry::from_raw("./a.txt");
        let info = ArchiveInfo::new(Path::new("x.tar"), ArchiveFormat::Tar, vec![root, file]);
        assert_eq!(info.entries.len(), 1);
        assert_eq!(info.entries[0].path, "a.txt");
    }

    #[test]
    fn browsing_synthesizes_missing_folders() {
        let mut folder = ArchiveEntry::from_raw("folder/");
        folder.is_dir = true;
        folder.mode = Some(0o040755);
        folder.modified = Some(SystemTime::UNIX_EPOCH);

        let mut b = ArchiveEntry::from_raw("folder/b.txt");
        b.size = 4;
        let mut c = ArchiveEntry::from_raw("folder/deep/c.txt");
        c.size = 5;
        let mut e = ArchiveEntry::from_raw("other/e.txt");
        e.size = 6;
        let mut a = ArchiveEntry::from_raw("a.txt");
        a.size = 3;
        let escape = ArchiveEntry::from_raw("../escape.txt");

        let info = ArchiveInfo::new(
            Path::new("x.zip"),
            ArchiveFormat::Zip,
            vec![folder, b, c, e, a, escape],
        );

        let root = info.browse("");
        assert_eq!(root.entries.len(), 3);
        assert_eq!(root.folder_count, 2);
        assert_eq!(root.file_count, 1);
        assert_eq!(root.total_size, 3);
        assert_eq!(
            root.entries
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            ["folder", "other", "a.txt"]
        );
        assert_eq!(root.entries[0].mode, Some(0o040755));
        assert_eq!(root.entries[0].modified, Some(SystemTime::UNIX_EPOCH));
        assert_eq!(info.unsafe_entries().len(), 1);

        let folder_listing = info.browse("folder/");
        assert_eq!(folder_listing.path, "folder");
        assert_eq!(folder_listing.folder_count, 1);
        assert_eq!(folder_listing.file_count, 1);
        assert_eq!(
            folder_listing
                .entries
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            ["deep", "b.txt"]
        );
        assert_eq!(folder_listing.entries[1].size, 4);

        let deep = info.browse("folder/deep");
        assert_eq!(deep.file_count, 1);
        assert_eq!(deep.entries[0].path, "folder/deep/c.txt");
        assert_eq!(deep.parent().as_deref(), Some("folder"));

        let missing = info.browse("missing");
        assert!(missing.is_empty());
        assert_eq!(missing.summary(), "Empty folder");
        assert_eq!(missing.parent().as_deref(), Some(""));
    }

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        use ::zip::write::SimpleFileOptions;
        use ::zip::{CompressionMethod, ZipWriter};
        use std::io::Write;

        let file = fs::File::create(path).unwrap();
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for (name, data) in entries {
            if name.ends_with('/') {
                writer.add_directory(*name, options).unwrap();
            } else {
                writer.start_file(*name, options).unwrap();
                writer.write_all(data).unwrap();
            }
        }
        writer.finish().unwrap();
    }

    #[test]
    fn single_top_level_name_spots_one_root() {
        let folder = ArchiveEntry::from_raw("my_stuff/");
        let file = ArchiveEntry::from_raw("my_stuff/a.txt");
        let deep = ArchiveEntry::from_raw("my_stuff/sub/b.txt");
        assert_eq!(
            single_top_level_name(&[folder, file, deep]).as_deref(),
            Some("my_stuff")
        );

        let lone = ArchiveEntry::from_raw("readme.txt");
        assert_eq!(
            single_top_level_name(&[lone]).as_deref(),
            Some("readme.txt")
        );

        let a = ArchiveEntry::from_raw("a.txt");
        let b = ArchiveEntry::from_raw("b.txt");
        assert_eq!(single_top_level_name(&[a, b]), None);
        assert_eq!(single_top_level_name(&[]), None);
    }

    #[test]
    fn extraction_destination_flattens_single_root_archives() {
        let dir = tempfile::tempdir().unwrap();

        // One top-level folder matching the archive stem: extracting
        // beside the archive must not invent `my_stuff/my_stuff/`.
        let archive = dir.path().join("my_stuff.zip");
        make_zip(
            &archive,
            &[
                ("my_stuff/", b""),
                ("my_stuff/a.txt", b"a"),
                ("my_stuff/sub/b.txt", b"b"),
            ],
        );
        assert_eq!(extraction_destination(&archive, None), dir.path());

        // One top-level file: no wrapper folder either.
        let single = dir.path().join("notes.zip");
        make_zip(&single, &[("readme.txt", b"hi")]);
        assert_eq!(extraction_destination(&single, None), dir.path());

        // Several top-level entries keep the protective named folder.
        let multi = dir.path().join("multi.zip");
        make_zip(&multi, &[("a.txt", b"a"), ("b.txt", b"b")]);
        assert_eq!(
            extraction_destination(&multi, None),
            dir.path().join("multi")
        );

        // Single root whose name is already taken beside the archive:
        // fall back to a unique sibling folder rather than merging into
        // or overwriting the existing item.
        fs::create_dir(dir.path().join("clash")).unwrap();
        let clash = dir.path().join("clash.zip");
        make_zip(&clash, &[("clash/", b""), ("clash/a.txt", b"a")]);
        let destination = extraction_destination(&clash, None);
        assert_ne!(destination, dir.path());
        assert_eq!(destination.parent(), Some(dir.path()));
    }

    #[test]
    fn browsing_hides_unsafe_paths_and_counts_hidden_entries() {
        let hidden = ArchiveEntry::from_raw(".config/settings.toml");
        let escape = ArchiveEntry::from_raw("../../etc/passwd");
        let info = ArchiveInfo::new(Path::new("x.tar"), ArchiveFormat::Tar, vec![hidden, escape]);

        let root = info.browse("");
        assert_eq!(root.folder_count, 1);
        assert_eq!(root.hidden_count, 1);
        assert_eq!(root.entries[0].name, ".config");
        assert!(!root.entries.iter().any(|entry| entry.path.contains("..")));
    }

    #[test]
    fn civil_conversions_validate() {
        assert_eq!(epoch_seconds_from_civil(1970, 1, 1, 0, 0, 0), Some(0));
        assert_eq!(
            epoch_seconds_from_civil(2000, 1, 1, 0, 0, 0),
            Some(946_684_800)
        );
        assert!(epoch_seconds_from_civil(2024, 2, 29, 12, 30, 15).is_some());
        assert_eq!(epoch_seconds_from_civil(2023, 2, 29, 0, 0, 0), None);
        assert_eq!(epoch_seconds_from_civil(2024, 13, 1, 0, 0, 0), None);
        assert_eq!(epoch_seconds_from_civil(2024, 1, 1, 24, 0, 0), None);
    }
}
