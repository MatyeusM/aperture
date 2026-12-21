//! Recursive copying for transfers: reflink fast path plus a
//! chunked byte copy that reports progress and honours
//! cancellation mid-file.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::Ordering;

use crate::error::FsError;

use super::Job;

pub(super) fn copy_recursive(source: &Path, target: &Path, job: &Job) -> Result<(), FsError> {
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
        job.done.fetch_add(1, Ordering::Relaxed);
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
    if try_reflink(&reader, &writer) {
        job.bytes
            .fetch_add(metadata.len() as i64, Ordering::Relaxed);
    } else {
        // Chunked copy (not io::copy): progress and cancellation
        // must land mid-file — a multi-hundred-GB file otherwise
        // shows no movement for hours and ignores cancel until
        // it finishes. 1 MiB chunks keep syscall overhead trivial.
        let mut buffer = vec![0u8; 1024 * 1024];
        loop {
            if job.is_cancelled() {
                return Err(FsError::message("Operation cancelled"));
            }
            let read = reader
                .read(&mut buffer)
                .map_err(|error| FsError::io(source, error))?;
            if read == 0 {
                break;
            }
            writer
                .write_all(&buffer[..read])
                .map_err(|error| FsError::io(target, error))?;
            job.bytes.fetch_add(read as i64, Ordering::Relaxed);
        }
    }
    drop(writer);
    fs::set_permissions(target, metadata.permissions())
        .map_err(|error| FsError::io(target, error))?;
    job.done.fetch_add(1, Ordering::Relaxed);
    Ok(())
}
