//! Moving paths without ever replacing: renameat2(RENAME_NOREPLACE)
//! fast path, cross-filesystem copy-then-remove fallback, and
//! partial-target cleanup.

use std::fs;
use std::path::Path;

use crate::error::FsError;

use super::Job;
use super::copy::{Manifest, copy_recursive};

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
    if super::super::taken(target) {
        return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists));
    }
    fs::rename(source, target)
}

pub(in crate::ops) fn rename_checked(source: &Path, target: &Path) -> Result<(), FsError> {
    rename_no_replace(source, target).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            FsError::AlreadyExists(target.into())
        } else {
            FsError::io(target, e)
        }
    })
}

pub(super) fn try_move(source: &Path, target: &Path) -> Result<bool, FsError> {
    match rename_no_replace(source, target) {
        Ok(()) => Ok(true),
        #[cfg(unix)]
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => Ok(false),
        Err(e) => Err(FsError::io(target, e)),
    }
}

pub(super) struct Staged {
    staging: tempfile::TempDir,
    manifest: Option<Manifest>,
}

/// Only the private staging directory belongs to us. Never roll back
/// a published name, including when source cleanup partially succeeds.
pub(super) fn stage(
    source: &Path,
    target: &Path,
    job: &Job,
    moving: bool,
) -> Result<Staged, FsError> {
    let parent = target
        .parent()
        .ok_or_else(|| FsError::message("Missing destination parent"))?;
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let staging = builder
        .prefix(".aperture-")
        .tempdir_in(parent)
        .map_err(|e| FsError::io(parent, e))?;
    let payload = staging.path().join("payload");
    let mut manifest = moving.then(Manifest::default);
    copy_recursive(source, &payload, job, &mut manifest)?;
    if job.is_cancelled() {
        return Err(FsError::Cancelled);
    }
    Ok(Staged { staging, manifest })
}

impl Staged {
    pub(super) fn publish(self, target: &Path) -> Result<(), FsError> {
        rename_checked(&self.staging.path().join("payload"), target)?;
        if let Some(manifest) = self.manifest {
            manifest.remove_sources().map_err(|e| {
                FsError::message(format!(
                    "Copy kept at {}. Source cleanup incomplete: {e}",
                    target.display()
                ))
            })?;
        }
        Ok(())
    }
}

pub(in crate::ops) fn remove_recursive(path: &Path) -> Result<(), FsError> {
    let metadata = fs::symlink_metadata(path).map_err(|error| FsError::io(path, error))?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path).map_err(|error| FsError::io(path, error))
    } else {
        fs::remove_file(path).map_err(|error| FsError::io(path, error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn collision_keeps_other_writers_tree() {
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("a");
        let b = root.path().join("b");
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        fs::write(b.join("other"), "safe").unwrap();
        assert!(
            stage(&a, &b, &Job::default(), true)
                .unwrap()
                .publish(&b)
                .is_err()
        );
        assert_eq!(fs::read(b.join("other")).unwrap(), b"safe");
        assert!(a.exists());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
    }
    #[test]
    fn changed_or_new_children_survive_cleanup() {
        for add in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let a = root.path().join("a");
            let b = root.path().join("b");
            fs::create_dir(&a).unwrap();
            fs::write(a.join("original"), "before").unwrap();
            let mut manifest = Some(Manifest::default());
            copy_recursive(&a, &b, &Job::default(), &mut manifest).unwrap();
            let changed = a.join(if add { "extra" } else { "original" });
            fs::write(&changed, "after").unwrap();
            assert!(manifest.unwrap().remove_sources().is_err());
            assert_eq!(fs::read(changed).unwrap(), b"after");
            assert_eq!(fs::read(b.join("original")).unwrap(), b"before");
        }
    }
    #[test]
    fn staged_move_publishes_and_removes_source() {
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("a");
        let b = root.path().join("b");
        fs::create_dir(&a).unwrap();
        fs::write(a.join("original"), "before").unwrap();
        stage(&a, &b, &Job::default(), true)
            .unwrap()
            .publish(&b)
            .unwrap();
        assert!(!a.exists());
        assert_eq!(fs::read(b.join("original")).unwrap(), b"before");
    }
    #[cfg(unix)]
    #[test]
    fn aliases_do_not_permit_replacement() {
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("a");
        fs::write(&a, "safe").unwrap();
        let b = root.path().join("link");
        let c = root.path().join("hard");
        std::os::unix::fs::symlink(&a, &b).unwrap();
        fs::hard_link(&a, &c).unwrap();
        for alias in [b, c] {
            assert!(crate::ops::rename(&alias, "a").is_err());
            assert!(alias.exists());
        }
        assert_eq!(fs::read(a).unwrap(), b"safe");
    }
}
