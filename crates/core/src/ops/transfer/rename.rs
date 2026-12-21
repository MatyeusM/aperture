//! Moving paths without ever replacing: renameat2(RENAME_NOREPLACE)
//! fast path, cross-filesystem copy-then-remove fallback, and
//! partial-target cleanup.

use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;

use crate::error::FsError;

use super::super::taken;
use super::copy::copy_recursive;
use super::{Job, transfer_totals};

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

fn count_done(job: &Job, path: &Path) {
    job.done.fetch_add(
        transfer_totals(&[path.to_path_buf()])
            .0
            .min(i32::MAX as u64) as i32,
        Ordering::Relaxed,
    );
}

pub(super) fn move_path(source: &Path, target: &Path, job: &Job) -> Result<(), FsError> {
    match rename_no_replace(source, target) {
        Ok(()) => {
            count_done(job, target);
            Ok(())
        }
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
                match fs::rename(source, target) {
                    Ok(()) => {
                        count_done(job, target);
                        Ok(())
                    }
                    Err(error) => Err(FsError::io(target, error)),
                }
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

pub(in crate::ops) fn remove_recursive(path: &Path) -> Result<(), FsError> {
    let metadata = fs::symlink_metadata(path).map_err(|error| FsError::io(path, error))?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path).map_err(|error| FsError::io(path, error))
    } else {
        fs::remove_file(path).map_err(|error| FsError::io(path, error))
    }
}
