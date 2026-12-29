//! Copy/move transfers with progress, cancellation, reflink fast
//! path, and no-replace rename.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, AtomicI64, AtomicU8, Ordering};

use crate::error::FsError;

use super::{resolved, taken, unique_path};

mod collision;
mod copy;
mod moves;
mod queue;
pub use collision::required_copy_space;
mod rename;

use moves::Moves;
pub(super) use rename::remove_recursive;
pub(super) use rename::rename_checked;

/// Shared progress state for one file operation. The worker updates the
/// atomics; the UI thread only reads them, so no filesystem work happens
/// there.
#[derive(Default)]
pub struct Job {
    phase: AtomicU8,
    pub skipped: AtomicI32,
    pub done: AtomicI32,
    pub total: AtomicI32,
    pub bytes: AtomicI64,
    pub total_bytes: AtomicI64,
}

const ACTIVE: u8 = 0;
const CANCELLED: u8 = 1;
const COMMITTING: u8 = 2;

impl Job {
    /// A cancellation accepted here rules out source cleanup.
    pub fn cancel(&self) -> bool {
        self.phase
            .compare_exchange(ACTIVE, CANCELLED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    pub fn can_cancel(&self) -> bool {
        self.phase.load(Ordering::Acquire) == ACTIVE
    }
    fn commit(&self) -> bool {
        self.phase
            .compare_exchange(ACTIVE, COMMITTING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    /// -1 means measuring or a single item with no known byte total.
    pub fn progress(&self) -> f64 {
        let bytes = self.total_bytes.load(Ordering::Relaxed);
        if bytes > 0 {
            // Nested-tree bytes can exceed the top-level total estimate;
            // never report more than complete.
            return (self.bytes.load(Ordering::Relaxed) as f64 / bytes as f64).min(1.0);
        }
        let total = self.total.load(Ordering::Relaxed);
        if total > 1 {
            return (self.done.load(Ordering::Relaxed) as f64 / total as f64).min(1.0);
        }
        -1.0
    }

    pub fn is_cancelled(&self) -> bool {
        self.phase.load(Ordering::Acquire) == CANCELLED
    }
}

/// Copy or move multiple sources into a destination directory.
///
/// Skip identical files across folders and number other collisions. Returned paths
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
    measure(sources, &Job::default())
}

pub fn plan_transfer(sources: &[PathBuf], moving: bool, job: &Job) -> (u64, u64) {
    if moving {
        (sources.len() as u64, 0)
    } else {
        measure(sources, job)
    }
}

fn measure(sources: &[PathBuf], job: &Job) -> (u64, u64) {
    fn walk(path: &Path, files: &mut u64, bytes: &mut u64, job: &Job) {
        if job.is_cancelled() {
            return;
        }
        let Ok(metadata) = fs::symlink_metadata(path) else {
            return;
        };
        let kind = metadata.file_type();
        if kind.is_symlink() {
            *files += 1;
        } else if kind.is_dir() {
            if let Ok(entries) = fs::read_dir(path) {
                for entry in entries.flatten() {
                    if job.is_cancelled() {
                        break;
                    }
                    walk(&entry.path(), files, bytes, job);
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
        if job.is_cancelled() {
            break;
        }
        walk(source, &mut files, &mut bytes, job);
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
        plan_transfer(sources, move_items, job),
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
    transfer_reporting(sources, destination, move_items, job, totals, |_| {})
}

/// Report completed sources once their results are final, including partial success.
/// Skipped sources never count as completed moves.
pub fn transfer_reporting(
    sources: &[PathBuf],
    destination: &Path,
    move_items: bool,
    job: &Job,
    totals: (u64, u64),
    mut completed: impl FnMut(&Path),
) -> Result<Vec<PathBuf>, FsError> {
    if job.is_cancelled() {
        return Err(FsError::Cancelled);
    }
    if !destination.is_dir() {
        return Err(FsError::NotADirectory(destination.to_path_buf()));
    }
    // A caller may reuse a completed job sequentially. Never clear a
    // pending cancellation, including a request made during planning.
    let _ = job
        .phase
        .compare_exchange(COMMITTING, ACTIVE, Ordering::AcqRel, Ordering::Acquire);
    job.done.store(0, Ordering::Relaxed);
    job.bytes.store(0, Ordering::Relaxed);
    job.total.store(0, Ordering::Relaxed);
    job.total_bytes.store(0, Ordering::Relaxed);
    let estimates = if move_items {
        moves::estimate(sources, destination, job)
    } else {
        job.total_bytes.store(totals.1 as i64, Ordering::Relaxed);
        Vec::new()
    };
    job.total
        .store(totals.0.min(i32::MAX as u64) as i32, Ordering::Relaxed);

    job.skipped.store(0, Ordering::Relaxed);
    let mut moves = Moves::default();
    if !move_items {
        return queue::copy_batch(sources, destination, job, &mut completed);
    }
    let result = (|| -> Result<(), FsError> {
        let dest = resolved(destination);
        for (source, estimate) in sources.iter().zip(estimates) {
            let Some(name) = eligible(source, &dest, true, job)? else {
                if let Some(size) = estimate {
                    job.total_bytes.fetch_sub(size, Ordering::Relaxed);
                }
                continue;
            };
            moves.prepare(source, &destination.join(name), job, estimate)?;
            job.done.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    })();
    moves.finish(job, result, &mut completed)
}

fn eligible<'a>(
    source: &'a Path,
    dest: &Path,
    moving: bool,
    job: &Job,
) -> Result<Option<&'a std::ffi::OsStr>, FsError> {
    if job.is_cancelled() {
        return Err(FsError::Cancelled);
    }
    // Resolve parent aliases and prevent recursive copies into the source.
    if (moving
        && source
            .parent()
            .is_some_and(|parent| resolved(parent) == dest))
        || dest.starts_with(resolved(source))
    {
        return Ok(None);
    }
    if !taken(source) {
        return Err(FsError::NotFound(source.into()));
    }
    source
        .file_name()
        .map(Some)
        .ok_or_else(|| FsError::message("Cannot transfer the filesystem root"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_plan_counts_roots_and_cancelled_copy_skips_walk() {
        let src = tempfile::tempdir().unwrap();
        for name in ["a", "b"] {
            fs::write(src.path().join(name), b"data").unwrap();
        }
        let sources = [src.path().to_owned()];
        let job = Job::default();
        assert_eq!(plan_transfer(&sources, true, &job), (1, 0));
        assert_eq!(plan_transfer(&sources, false, &job), (2, 8));
        assert!(job.cancel());
        assert_eq!(plan_transfer(&sources, false, &job), (0, 0));
    }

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
        assert!(job.cancel());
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
