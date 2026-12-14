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

mod error;
mod external;
mod path;
mod sevenz;
mod tar;
mod zip;

pub mod helper;

pub use error::ArchiveError;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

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

/// A complete archive listing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveInfo {
    pub path: PathBuf,
    pub format: ArchiveFormat,
    pub format_label: String,
    pub entries: Vec<ArchiveEntry>,
    pub total_size: u64,
    pub file_count: usize,
    pub folder_count: usize,
    pub encrypted: bool,
    pub unsafe_entries: usize,
}

impl ArchiveInfo {
    pub fn new(path: &Path, format: ArchiveFormat, entries: Vec<ArchiveEntry>) -> Self {
        let mut entries: Vec<ArchiveEntry> = entries
            .into_iter()
            .filter(|entry| !(entry.safe && entry.path == "/"))
            .collect();

        // Lowercase keys are computed once per entry, not twice per
        // comparison; indices are sorted so entries are not moved around.
        let lower: Vec<String> = entries
            .iter()
            .map(|entry| entry.path.to_lowercase())
            .collect();
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_by(|&a, &b| {
            natord::compare(&lower[a], &lower[b])
                .then_with(|| entries[a].path.cmp(&entries[b].path))
        });
        let mut taken: Vec<Option<ArchiveEntry>> = entries.drain(..).map(Some).collect();
        entries.extend(
            order
                .iter()
                .map(|&index| taken[index].take().expect("permutation")),
        );

        let total_size = entries
            .iter()
            .filter(|entry| !entry.is_dir)
            .fold(0u64, |total, entry| total.saturating_add(entry.size));
        let folder_count = entries.iter().filter(|entry| entry.is_dir).count();
        let file_count = entries.len() - folder_count;
        let encrypted = entries.iter().any(|entry| entry.encrypted);
        let unsafe_entries = entries.iter().filter(|entry| !entry.safe).count();

        Self {
            path: path.to_path_buf(),
            format,
            format_label: format.label().to_string(),
            entries,
            total_size,
            file_count,
            folder_count,
            encrypted,
            unsafe_entries,
        }
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.folder_count > 0 {
            parts.push(format!("{} folders", self.folder_count));
        }
        parts.push(format!("{} files", self.file_count));
        if self.encrypted {
            parts.push("encrypted".into());
        }
        parts.join(" · ")
    }

    /// One folder level inside the archive, as shown by the browser.
    ///
    /// Archives often omit explicit folder entries, so missing folders are
    /// synthesized from the paths of their children. Unsafe entries are never
    /// included; the UI surfaces them through [`ArchiveInfo::unsafe_entries`].
    pub fn browse(&self, path: &str) -> ArchiveListing {
        let current = normalize_archive_path(path);
        let current_parts = split_archive_path(&current);
        let mut folders: HashMap<String, ArchiveEntry> = HashMap::new();
        let mut files: HashMap<String, ArchiveEntry> = HashMap::new();

        for entry in &self.entries {
            if !entry.safe {
                continue;
            }
            let parts = split_archive_path(&entry.path);
            if parts.len() <= current_parts.len() {
                continue;
            }
            if parts[..current_parts.len()] != current_parts[..] {
                continue;
            }

            let rest = &parts[current_parts.len()..];
            let child_path = parts[..=current_parts.len()].join("/");
            let child_name = parts[current_parts.len()].to_string();

            if rest.len() > 1 || entry.is_dir {
                files.remove(&child_path);
                let folder = folders.entry(child_path.clone()).or_insert_with(|| {
                    let mut folder = ArchiveEntry::from_raw(&child_path);
                    folder.name = child_name;
                    folder.is_dir = true;
                    folder
                });
                if rest.len() == 1 && entry.is_dir {
                    folder.modified = entry.modified;
                    folder.mode = entry.mode;
                    folder.encrypted = entry.encrypted;
                    folder.is_symlink = entry.is_symlink;
                    folder.size = entry.size;
                    folder.compressed_size = entry.compressed_size;
                }
            } else if !folders.contains_key(&child_path) {
                let mut child = entry.clone();
                child.name = child_name;
                child.path = child_path.clone();
                files.insert(child_path, child);
            }
        }

        let mut entries: Vec<ArchiveEntry> =
            folders.into_values().chain(files.into_values()).collect();
        entries.sort_by(|a, b| {
            b.is_dir.cmp(&a.is_dir).then_with(|| {
                natord::compare(&a.name.to_lowercase(), &b.name.to_lowercase())
                    .then_with(|| a.name.cmp(&b.name))
            })
        });

        let folder_count = entries.iter().filter(|entry| entry.is_dir).count();
        let file_count = entries.len() - folder_count;
        let total_size = entries
            .iter()
            .filter(|entry| !entry.is_dir)
            .fold(0u64, |total, entry| total.saturating_add(entry.size));
        let hidden_count = entries
            .iter()
            .filter(|entry| entry.name.starts_with('.'))
            .count();

        ArchiveListing {
            path: current,
            entries,
            total_size,
            file_count,
            folder_count,
            hidden_count,
        }
    }

    pub fn unsafe_entries(&self) -> Vec<&ArchiveEntry> {
        self.entries.iter().filter(|entry| !entry.safe).collect()
    }
}

/// One folder level inside an archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveListing {
    /// Current folder inside the archive; empty at the root.
    pub path: String,
    pub entries: Vec<ArchiveEntry>,
    pub total_size: u64,
    pub file_count: usize,
    pub folder_count: usize,
    pub hidden_count: usize,
}

impl ArchiveListing {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Parent folder, or `None` at the archive root.
    pub fn parent(&self) -> Option<String> {
        if self.path.is_empty() {
            return None;
        }
        Some(
            self.path
                .rsplit_once('/')
                .map(|(parent, _)| parent.to_string())
                .unwrap_or_default(),
        )
    }

    pub fn summary(&self) -> String {
        match (self.folder_count, self.file_count) {
            (0, 0) => "Empty folder".into(),
            (0, 1) => "1 file".into(),
            (0, files) => format!("{files} files"),
            (1, 0) => "1 folder".into(),
            (folders, 0) => format!("{folders} folders"),
            (1, 1) => "1 folder · 1 file".into(),
            (1, files) => format!("1 folder · {files} files"),
            (folders, 1) => format!("{folders} folders · 1 file"),
            (folders, files) => format!("{folders} folders · {files} files"),
        }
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

/// The archive format for `path`, if the extension is supported.
pub fn detect(path: &Path) -> Option<ArchiveFormat> {
    ArchiveFormat::from_path(path)
}

/// Format for *opening* an archive: magic bytes win over the extension,
/// so a ZIP renamed `.rar` goes to the native ZIP handler (with its
/// symlink defenses) instead of an external content-sniffing tool, and a
/// renamed payload cannot smuggle a different parser past the listing
/// the UI showed. Falls back to the extension when no magic matches.
/// Only used on explicit open/extract paths — never during listing
/// classification, where opening every file would be wrong.
fn detect_for_open(path: &Path) -> Option<ArchiveFormat> {
    sniff_format(path).or_else(|| detect(path))
}

fn sniff_format(path: &Path) -> Option<ArchiveFormat> {
    use std::io::Read;
    let mut head = [0u8; 512];
    let read = fs::File::open(path).ok()?.read(&mut head).ok()?;
    let head = &head[..read];
    Some(match head {
        [0x50, 0x4B, 0x03, 0x04, ..]
        | [0x50, 0x4B, 0x05, 0x06, ..]
        | [0x50, 0x4B, 0x07, 0x08, ..] => ArchiveFormat::Zip,
        [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C, ..] => ArchiveFormat::SevenZ,
        [0x52, 0x61, 0x72, 0x21, 0x1A, 0x07, 0x00, ..]
        | [0x52, 0x61, 0x72, 0x21, 0x1A, 0x07, 0x01, 0x00, ..] => ArchiveFormat::Rar,
        [0x1F, 0x8B, ..] => ArchiveFormat::TarGz,
        [0xFD, 0x37, 0x7A, 0x58, 0x5A, 0x00, ..] => ArchiveFormat::TarXz,
        [0x42, 0x5A, 0x68, ..] => ArchiveFormat::TarBz2,
        [0x28, 0xB5, 0x2F, 0xFD, ..] => ArchiveFormat::TarZst,
        _ if head.len() >= 262 && &head[257..262] == b"ustar" => ArchiveFormat::Tar,
        _ => return None,
    })
}

pub fn is_archive(path: &Path) -> bool {
    detect(path).is_some()
}

/// List an archive. Listing never writes anything.
///
/// A password is only needed for archives with encrypted headers (7z/RAR) or
/// to inspect encrypted entries; ZIP listings work without one.
pub fn list(path: &Path, password: Option<&str>) -> Result<ArchiveInfo, ArchiveError> {
    let format = detect_for_open(path).ok_or_else(|| unsupported(path))?;
    if !path.is_file() {
        return Err(ArchiveError::io(
            path,
            std::io::Error::new(std::io::ErrorKind::NotFound, "archive not found"),
        ));
    }

    match format {
        ArchiveFormat::Zip => zip::list(path, format),
        format if format.is_tar() => tar::list(path, format),
        ArchiveFormat::SevenZ => sevenz::list(path, password),
        ArchiveFormat::Rar => external::list(path, password),
        _ => Err(unsupported(path)),
    }
}

/// Cache key includes the archive's content identity — path, size,
/// modification time, and inode — plus whether a password was supplied.
/// Keying by path alone served stale files after the archive at that
/// path was replaced, and served previously decrypted plaintext to a
/// later open that never provided the password.
fn archive_cache_dir(archive: &Path, password: Option<&str>) -> PathBuf {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    archive.hash(&mut hasher);
    password
        .is_some_and(|password| !password.is_empty())
        .hash(&mut hasher);
    if let Ok(metadata) = fs::metadata(archive) {
        metadata.len().hash(&mut hasher);
        metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos())
            .hash(&mut hasher);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            metadata.dev().hash(&mut hasher);
            metadata.ino().hash(&mut hasher);
        }
    }
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("aperture/archive-{:016x}", hasher.finish()))
}

fn cache_marker(directory: &Path) -> PathBuf {
    directory.join(".aperture-complete")
}

/// An exclusive advisory lock on a file inside the cache directory.
/// File locks (not in-process mutexes) so concurrent helper processes
/// extracting the same archive cannot interleave writes either.
struct FileLock {
    file: fs::File,
}

fn lock_cache_dir(directory: &Path) -> Result<FileLock, ArchiveError> {
    let file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(directory.join(".aperture-lock"))
        .map_err(|error| ArchiveError::io(directory, error))?;
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        // SAFETY: fd owned by `file`; flock on a valid fd.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err(ArchiveError::io(directory, std::io::Error::last_os_error()));
        }
    }
    Ok(FileLock { file })
}

impl Drop for FileLock {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            // SAFETY: fd still owned by `file` at drop time.
            unsafe { libc::flock(self.file.as_raw_fd(), libc::LOCK_UN) };
        }
    }
}

/// Extract the whole archive into the cache directory unless a previous
/// *successful* extraction is already there. The marker is written only
/// after `extract` returns Ok, so a partial tree is never served as
/// complete. Blocking; worker threads only.
fn ensure_extracted(
    archive: &Path,
    directory: &Path,
    password: Option<&str>,
) -> Result<(), ArchiveError> {
    fs::create_dir_all(directory).map_err(|error| ArchiveError::io(directory, error))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(directory, fs::Permissions::from_mode(0o700));
    }
    let _lock = lock_cache_dir(directory)?;
    let marker = cache_marker(directory);
    if marker.exists() {
        return Ok(());
    }
    extract(archive, directory, password)?;
    fs::write(&marker, b"").map_err(|error| ArchiveError::io(&marker, error))?;
    prune_old_caches(directory);
    Ok(())
}

/// Best-effort bound on cache growth: content-keyed directories are
/// never reused after the archive changes, so without pruning they
/// accumulate forever. Only *complete* caches older than 30 days are
/// removed (an in-progress extraction has no marker yet), and removing
/// one merely forces a re-extract if it is opened again.
fn prune_old_caches(current: &Path) {
    let Some(parent) = current.parent() else {
        return;
    };
    let Some(cutoff) = SystemTime::now().checked_sub(Duration::from_secs(30 * 24 * 3600)) else {
        return;
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == current
            || !path.is_dir()
            || !entry.file_name().to_string_lossy().starts_with("archive-")
            || !path.join(".aperture-complete").exists()
        {
            continue;
        }
        if entry
            .metadata()
            .ok()
            .and_then(|metadata| metadata.modified().ok())
            .is_some_and(|modified| modified < cutoff)
        {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

/// Resolve a cached entry and prove it really lives inside the cache
/// directory — a planted symlink component must not let a lookup read
/// outside files.
fn cached_entry(directory: &Path, relative: &Path) -> Result<PathBuf, ArchiveError> {
    let target = directory.join(relative);
    let canonical_dir =
        fs::canonicalize(directory).map_err(|error| ArchiveError::io(directory, error))?;
    let canonical_target = fs::canonicalize(&target).map_err(|_| {
        ArchiveError::message(format!(
            "Entry not found in archive: {}",
            relative.display()
        ))
    })?;
    if !canonical_target.starts_with(&canonical_dir) {
        return Err(ArchiveError::UnsafePath(relative.display().to_string()));
    }
    Ok(target)
}

/// Extract one entry into a private cache directory and return its path.
///
/// This extracts the whole archive once, then reuses the cached copy. It is a
/// blocking call and must run on a worker thread.
pub fn extract_temporary(
    archive: &Path,
    entry_path: &str,
    password: Option<&str>,
) -> Result<PathBuf, ArchiveError> {
    let relative = safe_relative_path(entry_path)?;
    if relative.as_os_str().is_empty() {
        return Err(ArchiveError::UnsafePath(entry_path.into()));
    }

    let directory = archive_cache_dir(archive, password);
    ensure_extracted(archive, &directory, password)?;
    cached_entry(&directory, &relative)
}

/// Resolve selected entries to their extracted cache paths, without
/// copying them anywhere. The caller copies the results to the final
/// destination (plain file operations, no parsing). Blocking.
pub fn cached_entry_sources(
    archive: &Path,
    entries: &[String],
    password: Option<&str>,
) -> Result<Vec<PathBuf>, ArchiveError> {
    let directory = archive_cache_dir(archive, password);
    ensure_extracted(archive, &directory, password)?;
    let mut sources = Vec::new();
    for raw in entries {
        let relative = safe_relative_path(raw)?;
        if relative.as_os_str().is_empty() {
            continue;
        }
        // `is_file` follows symlinks; a cached symlink entry points inside
        // the cache (validated at extraction) and transfer recreates the
        // link at the destination, which is the faithful copy.
        let source = cached_entry(&directory, &relative)
            .map_err(|_| ArchiveError::message(format!("Entry not found in archive: {raw}")))?;
        if !source.is_file() {
            return Err(ArchiveError::message(format!(
                "Entry not found in archive: {raw}"
            )));
        }
        sources.push(source);
    }
    Ok(sources)
}

/// The single top-level name shared by every entry, if there is exactly
/// one (a lone file or a lone folder tree). `None` for empty or
/// multi-root archives.
fn single_top_level_name(entries: &[ArchiveEntry]) -> Option<String> {
    let mut root: Option<String> = None;
    for entry in entries {
        let parts = split_archive_path(&entry.path);
        let Some(first) = parts.first() else {
            continue;
        };
        match &root {
            None => root = Some((*first).to_string()),
            Some(current) if current == first => {}
            Some(_) => return None,
        }
    }
    root
}

/// Where a user-initiated extraction should write.
///
/// An archive with a single top-level file or folder extracts directly
/// beside the archive — wrapping it in a folder named after the archive
/// would only duplicate the root (`my_stuff/my_stuff/…`). Archives with
/// several top-level entries keep the protective wrapper folder. The
/// wrapper is also kept when the archive's top-level name already
/// exists beside it, so extraction can never overwrite or merge into
/// unrelated sibling files. Listing failures (e.g. an encrypted archive
/// with no password yet) fall back to the wrapper.
/// A non-colliding destination folder for extracting `archive`.
pub fn default_extract_dir(archive: &Path) -> PathBuf {
    let parent = archive.parent().unwrap_or_else(|| Path::new("."));
    let name = archive
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archive".into());
    let lower = name.to_ascii_lowercase();
    let stem = [
        ".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tgz", ".txz", ".tbz2", ".tzst", ".zip",
        ".7z", ".rar", ".tar",
    ]
    .iter()
    .find_map(|suffix| {
        lower
            .strip_suffix(suffix)
            .map(|_| &name[..name.len() - suffix.len()])
    })
    .unwrap_or(&name);

    unique_extract_path(&parent.join(stem))
}

/// First free variant of `base` (`name`, `name (2)`, …), falling back to
/// a pid-suffixed name. Local copy of core's collision uniquifier so
/// this crate stays dependency-free of the filesystem-ops layer.
fn unique_extract_path(base: &Path) -> PathBuf {
    if fs::symlink_metadata(base).is_err() {
        return base.to_path_buf();
    }
    let parent = base.parent().unwrap_or_else(|| Path::new("."));
    let file_name = base
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archive".into());
    let (stem, suffix) = match file_name.rfind('.') {
        Some(at) if at > 0 => (&file_name[..at], &file_name[at..]),
        _ => (&file_name[..], ""),
    };
    for index in 2..10_000 {
        let candidate = parent.join(format!("{stem} ({index}){suffix}"));
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
    parent.join(format!("{stem} (extracted {}){suffix}", std::process::id()))
}

pub fn extraction_destination(archive: &Path, password: Option<&str>) -> PathBuf {
    match list(archive, password) {
        Ok(info) => extraction_destination_from_entries(archive, &info.entries),
        Err(_) => crate::default_extract_dir(archive),
    }
}

/// [`extraction_destination`] from an already-fetched listing (the UI
/// computes it from the helper-process listing without re-reading the
/// archive header in-process).
pub fn extraction_destination_from_entries(archive: &Path, entries: &[ArchiveEntry]) -> PathBuf {
    let parent = archive
        .parent()
        .map(|parent| parent.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let flattened = single_top_level_name(entries)
        .is_some_and(|top| fs::symlink_metadata(parent.join(&top)).is_err());
    if flattened {
        return parent;
    }
    crate::default_extract_dir(archive)
}

/// Write `sources` (files and folder trees) into a new ZIP archive at
/// `destination`, which the caller chooses (see `ops::create_archive`
/// for naming). Symlinks are skipped.
pub fn create_archive(sources: &[PathBuf], destination: &Path) -> Result<(), ArchiveError> {
    zip::create_archive(sources, destination)
}

pub fn extract(
    path: &Path,
    destination: &Path,
    password: Option<&str>,
) -> Result<ExtractReport, ArchiveError> {
    let format = detect_for_open(path).ok_or_else(|| unsupported(path))?;
    if !path.is_file() {
        return Err(ArchiveError::io(
            path,
            std::io::Error::new(std::io::ErrorKind::NotFound, "archive not found"),
        ));
    }

    fs::create_dir_all(destination).map_err(|error| ArchiveError::io(destination, error))?;
    if !destination.is_dir() {
        return Err(ArchiveError::message(format!(
            "“{}” is not a folder",
            destination.display()
        )));
    }

    match format {
        ArchiveFormat::Zip => zip::extract(path, destination, password),
        format if format.is_tar() => tar::extract(path, format, destination),
        ArchiveFormat::SevenZ => sevenz::extract(path, destination, password),
        ArchiveFormat::Rar => external::extract(path, destination, password),
        _ => Err(unsupported(path)),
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

/// DOS timestamps have no timezone. Treating them as UTC is predictable and
/// avoids DST ambiguity when the same archive is read in different sessions.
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

pub(crate) fn zip_time_to_system_time(time: ::zip::DateTime) -> Option<SystemTime> {
    let secs = crate::epoch_seconds_from_civil(
        time.year().into(),
        time.month().into(),
        time.day().into(),
        time.hour().into(),
        time.minute().into(),
        time.second().into(),
    )?;
    if secs >= 0 {
        SystemTime::UNIX_EPOCH.checked_add(Duration::new(secs as u64, 0))
    } else {
        SystemTime::UNIX_EPOCH.checked_sub(Duration::new(secs.unsigned_abs(), 0))
    }
}

/// Convert a Windows FILETIME (100 ns since 1601) without panicking.
pub(crate) fn nt_time_to_system_time(time: sevenz_rust2::NtTime) -> Option<SystemTime> {
    const TICKS_PER_SECOND: u64 = 10_000_000;
    const EPOCH_DIFFERENCE: u64 = 11_644_473_600;

    let ticks: u64 = time.into();
    if ticks == 0 {
        return None;
    }
    let seconds = (ticks / TICKS_PER_SECOND).checked_sub(EPOCH_DIFFERENCE)?;
    let nanos = ((ticks % TICKS_PER_SECOND) * 100) as u32;
    SystemTime::UNIX_EPOCH.checked_add(Duration::new(seconds, nanos))
}

#[cfg(test)]
mod tests {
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
