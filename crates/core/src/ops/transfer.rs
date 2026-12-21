//! Copy/move transfers with progress, cancellation, reflink fast
//! path, and no-replace rename.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering};

use crate::error::FsError;

use super::{resolved, taken, unique_path};

mod copy;
mod rename;

use copy::copy_recursive;
use rename::move_path;
pub(super) use rename::remove_recursive;

/// Shared progress state for one file operation. The worker updates the
/// atomics; the Qt thread only reads them, so no filesystem work happens
/// there.
#[derive(Default)]
pub struct Job {
    pub cancelled: AtomicBool,
    pub done: AtomicI32,
    pub total: AtomicI32,
    pub bytes: AtomicI64,
    pub total_bytes: AtomicI64,
}

impl Job {
    /// -1 means indeterminate (measuring, or a single item).
    pub fn progress(&self) -> f64 {
        let bytes = self.total_bytes.load(Ordering::Relaxed);
        if bytes > 0 {
            // Nested-tree bytes can exceed the top-level total estimate;
            // never report more than complete.
            return (self.bytes.load(Ordering::Relaxed) as f64 / bytes as f64).min(1.0);
        }
        let total = self.total.load(Ordering::Relaxed);
        if total > 1 {
            return self.done.load(Ordering::Relaxed) as f64 / total as f64;
        }
        -1.0
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

/// Copy or move multiple sources into a destination directory.
///
/// Collisions get a numbered name rather than overwriting. The returned paths
/// are the actual destinations.
pub fn transfer(
    sources: &[PathBuf],
    destination: &Path,
    move_items: bool,
) -> Result<Vec<PathBuf>, FsError> {
    if !destination.is_dir() {
        return Err(FsError::NotADirectory(destination.to_path_buf()));
    }

    transfer_with(sources, destination, move_items, &Job::default())
}

/// File/byte totals for a transfer, by walking the sources
/// (metadata only; symlinks count as one file with no bytes).
/// Used for progress denominators and free-space preflight —
/// run on a worker, never the UI thread.
pub fn transfer_totals(sources: &[PathBuf]) -> (u64, u64) {
    fn walk(path: &Path, files: &mut u64, bytes: &mut u64) {
        let Ok(metadata) = fs::symlink_metadata(path) else {
            return;
        };
        let kind = metadata.file_type();
        if kind.is_symlink() {
            *files += 1;
        } else if kind.is_dir() {
            if let Ok(entries) = fs::read_dir(path) {
                for entry in entries.flatten() {
                    walk(&entry.path(), files, bytes);
                }
            }
        } else {
            *files += 1;
            if metadata.is_file() {
                *bytes += metadata.len();
            }
        }
    }
    let (mut files, mut bytes) = (0u64, 0u64);
    for source in sources {
        walk(source, &mut files, &mut bytes);
    }
    (files, bytes)
}

/// Free bytes on the filesystem holding `path` (statvfs), or
/// `None` where unsupported/unreadable. For copy preflight:
/// refuse to start a copy the destination cannot hold.
pub fn available_space(path: &Path) -> Option<u64> {
    crate::devices::statfs_spaces(path).map(|(_, available)| available)
}

/// `transfer` with a progress/cancellation handle. Totals are
/// measured here; use [`transfer_planned`] to reuse totals
/// measured by a caller (e.g. its free-space preflight).
pub fn transfer_with(
    sources: &[PathBuf],
    destination: &Path,
    move_items: bool,
    job: &Job,
) -> Result<Vec<PathBuf>, FsError> {
    transfer_planned(
        sources,
        destination,
        move_items,
        job,
        transfer_totals(sources),
    )
}

/// [`transfer_with`] with pre-measured `(files, bytes)` totals.
pub fn transfer_planned(
    sources: &[PathBuf],
    destination: &Path,
    move_items: bool,
    job: &Job,
    totals: (u64, u64),
) -> Result<Vec<PathBuf>, FsError> {
    if !destination.is_dir() {
        return Err(FsError::NotADirectory(destination.to_path_buf()));
    }
    // Reset so a reused Job cannot report the previous operation's counts.
    job.done.store(0, Ordering::Relaxed);
    job.bytes.store(0, Ordering::Relaxed);
    job.total
        .store(totals.0.min(i32::MAX as u64) as i32, Ordering::Relaxed);
    job.total_bytes.store(totals.1 as i64, Ordering::Relaxed);

    let mut created = Vec::new();
    for source in sources {
        if job.is_cancelled() {
            return Err(FsError::message("Operation cancelled"));
        }
        // Moving an item back onto its own folder is a no-op. Copying there is
        // meaningful and keeps both files via the numbered name. A destination
        // inside the source would recurse for copies, so always skip that.
        // Compare resolved paths so a destination reached through a symlink
        // alias of the source cannot bypass the guard.
        let source_resolved = resolved(source);
        let destination_resolved = resolved(destination);
        let same_folder = (move_items && source.parent() == Some(destination))
            || (move_items
                && source
                    .parent()
                    .is_some_and(|parent| resolved(parent) == destination_resolved));
        if same_folder
            || destination_resolved == source_resolved
            || destination_resolved.starts_with(&source_resolved)
        {
            continue;
        }
        // `taken` sees dangling symlinks, which this operation must be able
        // to copy/move; `exists()` would report them missing.
        if !taken(source) {
            return Err(FsError::NotFound(source.clone()));
        }
        let name = source
            .file_name()
            .ok_or_else(|| FsError::message("Cannot transfer the filesystem root"))?;
        let target = unique_path(&destination.join(name))?;
        let target_preexisted = taken(&target);

        let result = if move_items {
            move_path(source, &target, job)
        } else {
            copy_recursive(source, &target, job)
        };
        if let Err(error) = result {
            // Remove a partial target this operation created (never a
            // pre-existing file a racer placed at the uniquified name),
            // so a retry does not have to step over half a tree.
            if !target_preexisted && taken(&target) {
                let _ = remove_recursive(&target);
            }
            return Err(error);
        }
        created.push(target);
    }
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_count_tree_files_and_bytes() {
        let src = tempfile::tempdir().unwrap();
        let sub = src.path().join("sub");
        fs::create_dir(&sub).unwrap();
        fs::write(src.path().join("a.txt"), b"abc").unwrap();
        fs::write(sub.join("b.bin"), b"12345").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("a.txt", src.path().join("link")).unwrap();
        let (files, bytes) = transfer_totals(&[src.path().to_path_buf()]);
        #[cfg(unix)]
        assert_eq!((files, bytes), (3, 8));
        #[cfg(not(unix))]
        assert_eq!((files, bytes), (2, 8));
    }

    #[test]
    fn precancelled_transfer_copies_nothing() {
        let src = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        fs::write(src.path().join("a.txt"), b"data").unwrap();
        let job = Job::default();
        job.cancelled.store(true, Ordering::Relaxed);
        let result = transfer_with(&[src.path().join("a.txt")], dest.path(), false, &job);
        assert!(result.is_err());
        assert_eq!(fs::read_dir(dest.path()).unwrap().count(), 0);
    }

    #[test]
    fn available_space_reports_tempdir() {
        let dir = tempfile::tempdir().unwrap();
        assert!(available_space(dir.path()).is_some_and(|free| free > 0));
    }

    #[test]
    fn completed_copy_reports_full_progress() {
        let src = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        fs::write(src.path().join("a.bin"), vec![7u8; 4096]).unwrap();
        let job = Job::default();
        let created = transfer_with(&[src.path().join("a.bin")], dest.path(), false, &job).unwrap();
        assert_eq!(created.len(), 1);
        assert_eq!(job.progress(), 1.0);
        assert_eq!(job.done.load(Ordering::Relaxed), 1);
    }
}
