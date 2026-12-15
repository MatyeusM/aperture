//! Extraction cache: content-keyed private cache directories with
//! advisory file locks, completion markers, and old-cache pruning.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::{ArchiveError, extract, safe_relative_path};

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
