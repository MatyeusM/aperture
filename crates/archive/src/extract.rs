//! User-initiated extraction: destination choice, archive creation,
//! and dispatch to the per-format backends.

use std::fs;
use std::path::{Path, PathBuf};

use super::detect::detect_for_open;
use super::{
    ArchiveEntry, ArchiveError, ArchiveFormat, ExtractReport, external, list, sevenz,
    split_archive_path, tar, unsupported, zip,
};

/// The single top-level name shared by every entry, if there is exactly
/// one (a lone file or a lone folder tree). `None` for empty or
/// multi-root archives.
pub(super) fn single_top_level_name(entries: &[ArchiveEntry]) -> Option<String> {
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
