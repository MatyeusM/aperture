use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

mod classify;
mod compact;
mod format;

pub use classify::{is_image_extension, kind_for};
pub use compact::{FLAG_HAS_MODIFIED, FLAG_HIDDEN, FLAG_IS_DIR, FLAG_IS_SYMLINK, ListingEntry};
pub use format::{format_modified, human_size};

use classify::kind_for_extension;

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
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub kind: FileKind,
    pub hidden: bool,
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
        Self::from_components(entry.path(), &entry.file_name())
    }

    /// File name as displayed (lossy). Derived from `path` instead of
    /// stored separately: keeping both duplicated the name bytes and a
    /// heap allocation for every entry in a listing.
    pub fn name(&self) -> std::borrow::Cow<'_, str> {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default()
    }

    /// Build the entry for one named child of `parent` directly (two
    /// stats on the child itself), without scanning the parent. Used to
    /// apply single-file watcher events.
    pub fn from_child(parent: &Path, name: &std::ffi::OsStr) -> Option<Self> {
        Self::from_components(parent.join(name), name)
    }

    fn from_components(path: PathBuf, file_name: &std::ffi::OsStr) -> Option<Self> {
        let hidden = file_name.to_string_lossy().starts_with('.');
        // Borrowed slice of the original-case extension: classification
        // compares case-insensitively, so no lowercased copy is allocated.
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

        Some(Self {
            path,
            is_dir,
            is_symlink,
            size,
            modified,
            kind,
            hidden,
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
            Self::from_components(path.to_path_buf(), file_name)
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
        rendered_hash_parts(
            self.path.parent().unwrap_or_else(|| Path::new("")),
            &name_bytes_of(&self.path),
            self.is_dir,
            self.is_symlink,
            self.size,
            self.modified,
            self.kind,
            self.hidden,
        )
    }

    /// Curated MDI icon name for this entry's kind (derived, not stored).
    pub fn icon(&self) -> &'static str {
        self.kind.icon()
    }

    /// Human-readable kind label (derived, not stored).
    pub fn description(&self) -> &'static str {
        self.kind.label()
    }

    pub fn is_image(&self) -> bool {
        self.kind.is_image()
    }

    pub fn is_archive(&self) -> bool {
        self.kind.is_archive()
    }
}

/// Raw bytes of a path's file name (exact on Unix, lossy elsewhere).
fn name_bytes_of(path: &Path) -> std::borrow::Cow<'_, [u8]> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.file_name()
            .map(|name| std::borrow::Cow::Borrowed(name.as_bytes()))
            .unwrap_or_default()
    }
    #[cfg(not(unix))]
    {
        path.file_name()
            .map(|name| std::borrow::Cow::Owned(name.to_string_lossy().into_owned().into_bytes()))
            .unwrap_or_default()
    }
}

/// Rendered-content hash from parts, shared by [`FileEntry`] and
/// [`ListingEntry`] so both forms hash identically for the same file.
#[allow(clippy::too_many_arguments)]
pub(crate) fn rendered_hash_parts(
    parent: &Path,
    name_bytes: &[u8],
    is_dir: bool,
    is_symlink: bool,
    size: u64,
    modified: Option<SystemTime>,
    kind: FileKind,
    hidden: bool,
) -> u64 {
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
    mix_path(&mut hash, parent);
    mix(&mut hash, name_bytes);
    mix(
        &mut hash,
        &[u8::from(is_dir), u8::from(is_symlink), u8::from(hidden)],
    );
    mix(&mut hash, human_size(size).as_bytes());
    mix(&mut hash, format_modified(modified).as_bytes());
    mix(&mut hash, &[kind as u8]);
    hash
}

#[cfg(test)]
mod tests {
    use super::format::civil_from_days;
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
    fn civil_from_days_known_values() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(47_541), (2100, 3, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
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
            .find(|entry| entry.name(&listing.names) == "demo.desktop")
            .unwrap();
        assert_eq!(entry.kind, FileKind::Desktop);
        // Aperture uses only its curated MDI set: a `.desktop` file's
        // declared `Icon=` is deliberately ignored for display.
        assert_eq!(entry.icon(), "application");
    }

    #[cfg(unix)]
    #[test]
    fn shell_scripts_and_appimages_respect_execute_bits() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        for name in ["run.sh", "run.SH", "Tool.AppImage"] {
            let path = dir.path().join(name);
            fs::write(&path, b"#!/bin/sh\n").unwrap();
            for mode in [0o755, 0o644] {
                fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
                let kind = kind_for(&path, false, &fs::metadata(&path).unwrap());
                assert_eq!(kind == FileKind::Executable, mode == 0o755, "{name}");
                if name == "run.sh" && mode == 0o644 {
                    assert_eq!(kind, FileKind::Code);
                }
            }
        }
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
            .find(|entry| entry.name(&listing.names) == "plain.desktop")
            .unwrap();
        assert_eq!(entry.kind, FileKind::Desktop);
        assert_eq!(entry.icon(), "application");
    }
}
