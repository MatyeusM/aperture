//! Recursive copying for transfers: reflink fast path plus a
//! chunked byte copy that reports progress and honours
//! cancellation mid-file.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::Ordering;

use crate::error::FsError;

use super::Job;

pub(super) fn copy_recursive(
    source: &Path,
    target: &Path,
    job: &Job,
    manifest: &mut Option<Manifest>,
) -> Result<(), FsError> {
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
        return Err(FsError::Cancelled);
    }
    let metadata = fs::symlink_metadata(source).map_err(|error| FsError::io(source, error))?;

    if let Some(entries) = manifest {
        entries.0.push((source.to_owned(), metadata.clone()));
    }
    if metadata.file_type().is_symlink() {
        let link = fs::read_link(source).map_err(|error| FsError::io(source, error))?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(link, target).map_err(|error| FsError::io(target, error))?;
        #[cfg(not(unix))]
        fs::copy(source, target).map_err(|error| FsError::io(source, error))?;
        if manifest.is_none() {
            job.done.fetch_add(1, Ordering::Relaxed);
        }
        return Ok(());
    }

    if metadata.is_dir() {
        fs::create_dir(target).map_err(|error| FsError::io(target, error))?;
        for child in fs::read_dir(source).map_err(|error| FsError::io(source, error))? {
            let child = child.map_err(|error| FsError::io(source, error))?;
            let child_target = target.join(child.file_name());
            copy_recursive(&child.path(), &child_target, job, manifest)?;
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
                return Err(FsError::Cancelled);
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
    if manifest.is_some() {
        writer.sync_all().map_err(|e| FsError::io(target, e))?;
    }
    drop(writer);
    fs::set_permissions(target, metadata.permissions())
        .map_err(|error| FsError::io(target, error))?;
    if manifest.is_none() {
        job.done.fetch_add(1, Ordering::Relaxed);
    }
    Ok(())
}

/// Record sources before reading. Verify the whole tree before deleting
/// anything, then recheck each leaf and only remove empty directories.
#[derive(Default)]
pub(super) struct Manifest(Vec<(std::path::PathBuf, fs::Metadata)>);
impl Manifest {
    pub(super) fn remove_sources(self) -> Result<(), FsError> {
        self.remove_with(|path, is_dir| {
            if is_dir {
                fs::remove_dir(path)
            } else {
                fs::remove_file(path)
            }
        })
    }

    fn remove_with(
        self,
        mut remove: impl FnMut(&Path, bool) -> std::io::Result<()>,
    ) -> Result<(), FsError> {
        for (path, before) in &self.0 {
            verify(path, before, false)?;
        }
        for (path, before) in self.0.into_iter().rev() {
            verify(&path, &before, before.is_dir())?;
            remove(&path, before.is_dir()).map_err(|e| FsError::io(&path, e))?;
        }
        Ok(())
    }
}
fn verify(path: &Path, before: &fs::Metadata, children_removed: bool) -> Result<(), FsError> {
    let now = fs::symlink_metadata(path).map_err(|e| FsError::io(path, e))?;
    #[cfg(unix)]
    let same = {
        use std::os::unix::fs::MetadataExt;
        now.dev() == before.dev() && now.ino() == before.ino()
    };
    #[cfg(not(unix))]
    let same = now.file_type() == before.file_type();
    if same
        && (children_removed
            || (now.len() == before.len()
                && now.modified().is_ok()
                && now.modified().ok() == before.modified().ok()))
    {
        Ok(())
    } else {
        Err(FsError::message(format!(
            "{} changed during the move",
            path.display()
        )))
    }
}

#[test]
fn failure_halfway_through_cleanup_keeps_published_files() {
    let root = tempfile::tempdir().unwrap();
    let src = root.path().join("source");
    let dst = root.path().join("published");
    fs::create_dir(&src).unwrap();
    for name in ["one", "two"] {
        fs::write(src.join(name), name).unwrap();
    }
    let mut manifest = Some(Manifest::default());
    copy_recursive(&src, &dst, &Job::default(), &mut manifest).unwrap();
    let mut removed = false;
    let result = manifest.unwrap().remove_with(|path, _| {
        if removed {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        removed = true;
        fs::remove_file(path)
    });
    assert!(result.is_err());
    assert_eq!(fs::read_dir(src).unwrap().count(), 1);
    for name in ["one", "two"] {
        assert_eq!(fs::read_to_string(dst.join(name)).unwrap(), name);
    }
}
