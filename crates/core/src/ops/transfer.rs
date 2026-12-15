//! Copy/move transfers with progress, cancellation, reflink fast
//! path, and no-replace rename.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering};

use crate::error::FsError;

use super::{resolved, taken, unique_path};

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

/// `transfer` with a progress/cancellation handle.
pub fn transfer_with(
    sources: &[PathBuf],
    destination: &Path,
    move_items: bool,
    job: &Job,
) -> Result<Vec<PathBuf>, FsError> {
    if !destination.is_dir() {
        return Err(FsError::NotADirectory(destination.to_path_buf()));
    }
    // Reset so a reused Job cannot report the previous operation's counts.
    job.done.store(0, Ordering::Relaxed);
    job.bytes.store(0, Ordering::Relaxed);
    job.total_bytes.store(0, Ordering::Relaxed);
    job.total.store(sources.len() as i32, Ordering::Relaxed);
    if !move_items {
        let total: u64 = sources
            .iter()
            .filter_map(|source| fs::metadata(source).ok())
            .filter(|metadata| metadata.is_file())
            .map(|metadata| metadata.len())
            .sum();
        job.total_bytes.store(total as i64, Ordering::Relaxed);
    }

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
        job.done.fetch_add(1, Ordering::Relaxed);
        created.push(target);
    }
    Ok(created)
}

/// Rename without ever replacing an existing destination. Plain
/// `fs::rename` would silently overwrite a file created at the uniquified
/// target after the check; `renameat2(RENAME_NOREPLACE)` makes the
/// collision an error instead.
#[cfg(unix)]
fn rename_no_replace(source: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c_source = std::ffi::CString::new(source.as_os_str().as_bytes())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "NUL in path"))?;
    let c_target = std::ffi::CString::new(target.as_os_str().as_bytes())
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "NUL in path"))?;
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            c_source.as_ptr(),
            libc::AT_FDCWD,
            c_target.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(unix))]
fn rename_no_replace(source: &Path, target: &Path) -> std::io::Result<()> {
    if taken(target) {
        return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists));
    }
    fs::rename(source, target)
}

fn move_path(source: &Path, target: &Path, job: &Job) -> Result<(), FsError> {
    match rename_no_replace(source, target) {
        Ok(()) => Ok(()),
        // EXDEV: source and target are on different filesystems; copy then
        // remove. Only then — every other rename failure (permission,
        // collision) must surface, not be retried as a copy that could
        // partially succeed and then delete the source.
        Err(error) if error.raw_os_error() == Some(libc_exdev()) => {
            // Snapshot a regular file's identity before copying. If the
            // source changed during the copy (another process appended
            // after we read EOF), deleting it would lose that data:
            // remove the copy and report the race instead. (Directory
            // trees cannot be snapshotted this cheaply; the residual
            // window there is documented in the audit.)
            let before = fs::symlink_metadata(source).ok();
            copy_recursive(source, target, job)?;
            let unchanged = match &before {
                Some(metadata) if metadata.is_file() => match fs::symlink_metadata(source) {
                    Ok(now) => {
                        now.len() == metadata.len()
                            && now.modified().ok() == metadata.modified().ok()
                    }
                    Err(_) => false,
                },
                _ => true,
            };
            if !unchanged {
                let _ = remove_recursive(target);
                return Err(FsError::message(format!(
                    "“{}” changed while moving; left in place",
                    source.display()
                )));
            }
            remove_recursive(source)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(FsError::AlreadyExists(target.to_path_buf()))
        }
        // Filesystems without renameat2 support: fall back to a checked
        // rename if the target is still free.
        Err(error) if matches!(error.raw_os_error(), Some(38) | Some(22)) => {
            #[cfg(unix)]
            {
                if taken(target) {
                    return Err(FsError::AlreadyExists(target.to_path_buf()));
                }
                fs::rename(source, target).map_err(|error| FsError::io(target, error))
            }
            #[cfg(not(unix))]
            {
                let _ = error;
                Err(FsError::io(target, error))
            }
        }
        Err(error) => Err(FsError::io(target, error)),
    }
}

#[cfg(unix)]
fn libc_exdev() -> i32 {
    libc::EXDEV
}

#[cfg(not(unix))]
fn libc_exdev() -> i32 {
    18
}

/// Try a filesystem reflink (CoW clone) of `reader`'s file into the
/// freshly created empty `writer`. Returns false on any failure —
/// unsupported filesystem, cross-device, read-only target — leaving
/// both files untouched for the byte-copy fallback.
#[cfg(unix)]
fn try_reflink(reader: &fs::File, writer: &fs::File) -> bool {
    use std::os::unix::io::AsRawFd;
    // Linux FICLONE: clone the entire source file into the destination.
    const FICLONE: libc::c_ulong = 0x4004_9409;
    // SAFETY: both fds are valid open files for the call duration; the
    // kernel copies no user memory beyond the fd values passed by pointer.
    unsafe { libc::ioctl(writer.as_raw_fd(), FICLONE, reader.as_raw_fd()) == 0 }
}

#[cfg(not(unix))]
fn try_reflink(_reader: &fs::File, _writer: &fs::File) -> bool {
    false
}

fn copy_recursive(source: &Path, target: &Path, job: &Job) -> Result<(), FsError> {
    if job.is_cancelled() {
        return Err(FsError::message("Operation cancelled"));
    }
    let metadata = fs::symlink_metadata(source).map_err(|error| FsError::io(source, error))?;

    if metadata.file_type().is_symlink() {
        let link = fs::read_link(source).map_err(|error| FsError::io(source, error))?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(link, target).map_err(|error| FsError::io(target, error))?;
        #[cfg(not(unix))]
        fs::copy(source, target).map_err(|error| FsError::io(source, error))?;
        return Ok(());
    }

    if metadata.is_dir() {
        fs::create_dir(target).map_err(|error| FsError::io(target, error))?;
        for child in fs::read_dir(source).map_err(|error| FsError::io(source, error))? {
            let child = child.map_err(|error| FsError::io(source, error))?;
            let child_target = target.join(child.file_name());
            copy_recursive(&child.path(), &child_target, job)?;
        }
        // Preserve the directory's own mode (a private 0700 folder must not
        // silently become world-traversable under a 022 umask). Applied
        // after copying children so a restrictive mode cannot block the
        // copy itself.
        fs::set_permissions(target, metadata.permissions())
            .map_err(|error| FsError::io(target, error))?;
        return Ok(());
    }

    if !metadata.is_file() {
        // FIFOs, sockets, and devices: `fs::copy` would block opening a
        // FIFO or read /dev/zero forever, with cancellation unable to
        // interrupt it. Refuse instead.
        return Err(FsError::message(format!(
            "Cannot copy the special file “{}”",
            source.display()
        )));
    }

    // create_new: never truncate a file that appeared at the target after
    // uniquification. Permissions are applied explicitly (the std copy
    // would have preserved them, a bare create would not).
    let mut reader = fs::File::open(source).map_err(|error| FsError::io(source, error))?;
    let mut writer = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
        .map_err(|error| FsError::io(target, error))?;
    // Reflink first (btrfs/xfs CoW clone): on supporting filesystems this
    // turns the copy into a metadata operation and preserves sparseness.
    // The ioctl either clones the whole file or fails without copying, so
    // falling back to a byte copy from offset 0 is always safe.
    let copied = if try_reflink(&reader, &writer) {
        metadata.len()
    } else {
        std::io::copy(&mut reader, &mut writer).map_err(|error| FsError::io(target, error))?
    };
    drop(writer);
    fs::set_permissions(target, metadata.permissions())
        .map_err(|error| FsError::io(target, error))?;
    job.bytes.fetch_add(copied as i64, Ordering::Relaxed);
    Ok(())
}

pub(super) fn remove_recursive(path: &Path) -> Result<(), FsError> {
    let metadata = fs::symlink_metadata(path).map_err(|error| FsError::io(path, error))?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path).map_err(|error| FsError::io(path, error))
    } else {
        fs::remove_file(path).map_err(|error| FsError::io(path, error))
    }
}
