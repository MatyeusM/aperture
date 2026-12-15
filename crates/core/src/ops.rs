use std::fs;
use std::path::{Path, PathBuf};

use crate::error::FsError;

pub use aperture_archive::default_extract_dir;

mod launch;
mod transfer;
mod trash;

pub use launch::{
    launch_executable, launch_executable_pid, open_external, open_in_new_instance,
    open_in_new_instance_pid, open_terminal, open_terminal_pid,
};
pub use transfer::{Job, transfer, transfer_with};
pub use trash::{
    delete_permanent, empty_trash, restore_all_trashed, restore_from_trash, trash, trash_is_empty,
};

/// Reject names that would escape the parent or create ambiguous paths.
pub fn validate_name(name: &str) -> Result<&str, FsError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(FsError::InvalidName("the name is empty".into()));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(FsError::InvalidName("“.” and “..” are reserved".into()));
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains('\0') {
        return Err(FsError::InvalidName(
            "the name cannot contain path separators".into(),
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(FsError::InvalidName(
            "the name cannot contain control characters".into(),
        ));
    }
    // NAME_MAX is 255 bytes on virtually every Linux filesystem; rejecting
    // longer names here gives a clear error instead of a raw ENAMETOOLONG.
    if trimmed.len() > 255 {
        return Err(FsError::InvalidName(
            "the name is longer than 255 bytes".into(),
        ));
    }
    Ok(trimmed)
}

pub fn create_folder(parent: &Path, name: &str) -> Result<PathBuf, FsError> {
    let name = validate_name(name)?;
    let target = parent.join(name);
    if taken(&target) {
        return Err(FsError::AlreadyExists(target));
    }
    fs::create_dir(&target).map_err(|error| FsError::io(&target, error))?;
    Ok(target)
}

/// Create an empty file named `name` in `parent`. The caller supplies
/// the name from its inline editor, so nothing is created until the
/// user actually types one.
pub fn create_file_named(parent: &Path, name: &str) -> Result<PathBuf, FsError> {
    let name = validate_name(name)?;
    let target = parent.join(name);
    if taken(&target) {
        return Err(FsError::AlreadyExists(target));
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|error| FsError::io(&target, error))?;
    Ok(target)
}

pub fn rename(path: &Path, new_name: &str) -> Result<PathBuf, FsError> {
    let new_name = validate_name(new_name)?;
    let parent = path
        .parent()
        .ok_or_else(|| FsError::message("Cannot rename the filesystem root"))?;
    let target = parent.join(new_name);
    if target == path {
        return Ok(target);
    }
    // `taken` (symlink_metadata) sees dangling links that `exists()` misses.
    // A case-only rename on a case-insensitive volume resolves to the same
    // file, which is exactly the rename the user asked for, not a collision.
    if taken(&target) && !same_file(path, &target) {
        return Err(FsError::AlreadyExists(target));
    }
    fs::rename(path, &target).map_err(|error| FsError::io(&target, error))?;
    Ok(target)
}

/// Destination for a new archive of `sources`: beside them, keeping a
/// single folder's name (`sub/` → `sub.zip`), anything else becomes
/// `Archive.zip`. Uniquified so an existing archive is never overwritten.
pub fn archive_destination(sources: &[PathBuf]) -> Result<PathBuf, FsError> {
    let Some(first) = sources.first() else {
        return Err(FsError::message("Nothing to archive"));
    };
    let parent = first.parent().unwrap_or_else(|| Path::new("."));
    let name = if sources.len() == 1 && first.is_dir() {
        let stem = first
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Archive".into());
        format!("{stem}.zip")
    } else {
        "Archive.zip".to_string()
    };
    unique_path(&parent.join(name))
}

/// Zip `sources` into a new archive beside them and return its path.
/// Only available in builds with native archive backends (the helper
/// process); the UI routes creation through the helper instead.
pub fn create_archive(sources: &[PathBuf]) -> Result<PathBuf, FsError> {
    let destination = archive_destination(sources)?;
    crate::archive::create_archive(sources, &destination)
        .map_err(|error| FsError::message(error.to_string()))?;
    Ok(destination)
}

/// A dangling symlink still occupies its name, so `exists()` is not enough.
fn taken(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Whether both paths refer to the same filesystem object (device + inode).
#[cfg(unix)]
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (fs::metadata(a), fs::metadata(b)) {
        (Ok(left), Ok(right)) => left.dev() == right.dev() && left.ino() == right.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_file(a: &Path, b: &Path) -> bool {
    fs::canonicalize(a).ok().as_deref() == fs::canonicalize(b).ok().as_deref()
        && fs::canonicalize(a).is_ok()
}

/// Split a filename into stem and suffix, keeping compound suffixes like
/// `.tar.gz` intact when inserting a collision number.
fn name_parts(name: &str) -> (&str, &str) {
    let lower = name.to_ascii_lowercase();
    for suffix in [
        ".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tgz", ".txz", ".tbz2", ".tzst", ".zip",
        ".7z", ".rar", ".tar",
    ] {
        if lower.ends_with(suffix) && name.len() > suffix.len() {
            return (&name[..name.len() - suffix.len()], suffix);
        }
    }
    match name.rfind('.') {
        Some(at) if at > 0 => (&name[..at], &name[at..]),
        _ => (name, ""),
    }
}

/// Append ` (2)`, ` (3)`, … before the suffix until the name is free.
///
/// Never returns a taken path: falling back to `base` would make the
/// caller's copy/rename silently overwrite the existing file. Non-UTF-8
/// names are handled byte-wise on Unix so their collisions also uniquify.
pub fn unique_path(base: &Path) -> Result<PathBuf, FsError> {
    if !taken(base) {
        return Ok(base.to_path_buf());
    }
    let parent = base.parent().unwrap_or_else(|| Path::new("."));
    let file_name = base
        .file_name()
        .ok_or_else(|| FsError::InvalidName(format!("“{}” has no file name", base.display())))?;

    #[cfg(unix)]
    {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        let bytes = file_name.as_bytes();
        let (stem, suffix): (Vec<u8>, Vec<u8>) = match file_name.to_str() {
            Some(name) => {
                let (stem, suffix) = name_parts(name);
                (stem.as_bytes().to_vec(), suffix.as_bytes().to_vec())
            }
            None => match bytes.iter().rposition(|byte| *byte == b'.') {
                Some(at) if at > 0 => (bytes[..at].to_vec(), bytes[at..].to_vec()),
                _ => (bytes.to_vec(), Vec::new()),
            },
        };
        for index in 2..10_000 {
            let mut candidate = std::ffi::OsString::from_vec(stem.clone());
            candidate.push(format!(" ({index})"));
            candidate.push(std::ffi::OsString::from_vec(suffix.clone()));
            let path = parent.join(candidate);
            if !taken(&path) {
                return Ok(path);
            }
        }
    }
    #[cfg(not(unix))]
    {
        let name = file_name.to_str().ok_or_else(|| {
            FsError::InvalidName(format!("“{}” is not valid text", base.display()))
        })?;
        let (stem, suffix) = name_parts(name);
        for index in 2..10_000 {
            let candidate = parent.join(format!("{stem} ({index}){suffix}"));
            if !taken(&candidate) {
                return Ok(candidate);
            }
        }
    }
    Err(FsError::message(format!(
        "Could not find a free name for “{}” after 9998 tries",
        base.display()
    )))
}

/// Resolve a path through symlinks for the parts that exist, keeping the
/// remaining lexical tail. Used for dest-inside-source checks, where the
/// destination (or a component of it) may not exist yet.
fn resolved(path: &Path) -> PathBuf {
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut current = path;
    loop {
        if let Ok(canonical) = fs::canonicalize(current) {
            let mut resolved = canonical;
            for part in tail.iter().rev() {
                resolved.push(part);
            }
            return resolved;
        }
        match (current.parent(), current.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name.to_os_string());
                current = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::trash::trash_info_path;
    use super::*;
    use std::fs::File;
    use std::io::Write;

    #[test]
    fn rejects_path_like_names() {
        assert!(validate_name("").is_err());
        assert!(validate_name(".").is_err());
        assert!(validate_name("..").is_err());
        assert!(validate_name("a/b").is_err());
        assert!(validate_name("a\\b").is_err());
        assert_eq!(validate_name("  notes.txt  ").unwrap(), "notes.txt");
    }

    #[test]
    fn creates_named_files_and_rejects_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let created = create_file_named(dir.path(), "hello.txt").unwrap();
        assert_eq!(created.file_name().unwrap(), "hello.txt");
        assert!(created.is_file());
        assert_eq!(fs::metadata(&created).unwrap().len(), 0);
        assert!(create_file_named(dir.path(), "hello.txt").is_err());
        assert!(create_file_named(dir.path(), "..").is_err());
        assert!(create_file_named(dir.path(), "  ").is_err());
    }

    #[test]
    fn creates_archives_next_to_sources() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("sub");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a.txt"), b"a").unwrap();
        let archive = create_archive(std::slice::from_ref(&folder)).unwrap();
        assert_eq!(archive, dir.path().join("sub.zip"));
        let info = crate::archive::list(&archive, None).unwrap();
        assert!(info.entries.iter().any(|e| e.path == "sub/a.txt"));

        let other = folder.join("other.txt");
        fs::write(&other, b"o").unwrap();
        let both = create_archive(&[folder.join("a.txt"), other]).unwrap();
        assert_eq!(both, folder.join("Archive.zip"));
        assert!(both.is_file());
    }

    #[test]
    fn creates_and_renames_folders() {
        let dir = tempfile::tempdir().unwrap();
        let folder = create_folder(dir.path(), "New Folder").unwrap();
        assert!(folder.is_dir());
        assert!(create_folder(dir.path(), "New Folder").is_err());

        let renamed = rename(&folder, "Renamed").unwrap();
        assert!(renamed.is_dir());
        assert!(!folder.exists());
    }

    #[test]
    fn extracts_to_a_unique_folder() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("photos.tar.gz");
        File::create(&archive).unwrap();
        let first = default_extract_dir(&archive);
        assert_eq!(first, dir.path().join("photos"));
        fs::create_dir(&first).unwrap();
        let second = default_extract_dir(&archive);
        assert_eq!(second, dir.path().join("photos (2)"));
    }

    #[test]
    fn copies_trees_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        fs::create_dir(&source).unwrap();
        let mut file = File::create(source.join("hello.txt")).unwrap();
        writeln!(file, "hello").unwrap();
        let destination = dir.path().join("destination");
        fs::create_dir(&destination).unwrap();

        let first = transfer(std::slice::from_ref(&source), &destination, false).unwrap();
        assert_eq!(first[0], destination.join("source"));
        assert!(first[0].join("hello.txt").exists());

        let second = transfer(&[source], &destination, false).unwrap();
        assert_eq!(second[0], destination.join("source (2)"));
    }

    #[test]
    fn collision_names_keep_compound_suffixes_and_dangling_links() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("photos.tar.gz");
        File::create(&archive).unwrap();
        assert_eq!(
            unique_path(&archive).unwrap(),
            dir.path().join("photos (2).tar.gz")
        );

        let link = dir.path().join("stale.txt");
        std::os::unix::fs::symlink(dir.path().join("missing"), &link).unwrap();
        assert_eq!(
            unique_path(&link).unwrap(),
            dir.path().join("stale (2).txt")
        );
    }

    #[test]
    fn same_folder_moves_are_no_ops_but_copies_keep_both() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.txt");
        fs::write(&file, b"hello").unwrap();

        let moved = transfer(std::slice::from_ref(&file), dir.path(), true).unwrap();
        assert!(moved.is_empty());
        assert!(file.exists());
        assert!(!dir.path().join("notes (2).txt").exists());

        let copied = transfer(std::slice::from_ref(&file), dir.path(), false).unwrap();
        assert_eq!(copied, [dir.path().join("notes (2).txt")]);
        assert!(file.exists());
        assert!(copied[0].exists());

        let nested = dir.path().join("nested");
        fs::create_dir(&nested).unwrap();
        let parent = dir.path().to_path_buf();
        let created = transfer(std::slice::from_ref(&parent), &nested, true).unwrap();
        assert!(created.is_empty());
        assert!(dir.path().exists());
    }

    #[test]
    fn trash_files_map_to_their_info_sidecars() {
        let path = Path::new("/home/user/.local/share/Trash/files/report (2).pdf");
        assert_eq!(
            trash_info_path(path),
            Some(PathBuf::from(
                "/home/user/.local/share/Trash/info/report (2).pdf.trashinfo"
            ))
        );
        assert_eq!(trash_info_path(Path::new("/")), None);
    }

    #[test]
    fn launches_an_executable_script_directly() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("run-me");
        fs::write(&script, b"#!/bin/sh\nexit 0\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        launch_executable(&script).unwrap();
    }

    #[test]
    fn permanent_delete_removes_files_and_trees() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file.txt");
        fs::write(&file, b"hello").unwrap();
        let tree = dir.path().join("tree");
        fs::create_dir(&tree).unwrap();
        fs::write(tree.join("nested.txt"), b"nested").unwrap();

        delete_permanent(&[file.clone(), tree.clone()]).unwrap();
        assert!(!file.exists());
        assert!(!tree.exists());
        assert!(dir.path().exists());
    }

    #[cfg(unix)]
    #[test]
    fn broken_symlinks_can_be_copied_and_moved() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("dangling");
        std::os::unix::fs::symlink(dir.path().join("missing-target"), &source).unwrap();
        let destination = dir.path().join("dest");
        fs::create_dir(&destination).unwrap();

        let copied = transfer(std::slice::from_ref(&source), &destination, false).unwrap();
        assert!(destination.join("dangling").symlink_metadata().is_ok());
        assert_eq!(copied.len(), 1);

        let moved = transfer(std::slice::from_ref(&source), &destination, true).unwrap();
        assert_eq!(moved.len(), 1);
        assert!(!source.symlink_metadata().is_ok());
        assert!(destination.join("dangling (2)").symlink_metadata().is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_collisions_uniquify_instead_of_overwriting() {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join(std::ffi::OsStr::from_bytes(b"bad\xff.txt"));
        fs::write(&existing, b"original").unwrap();
        let source_dir = dir.path().join("src");
        fs::create_dir(&source_dir).unwrap();
        let source = source_dir.join(std::ffi::OsStr::from_bytes(b"bad\xff.txt"));
        fs::write(&source, b"replacement").unwrap();

        transfer(std::slice::from_ref(&source), dir.path(), false).unwrap();
        assert_eq!(fs::read(&existing).unwrap(), b"original");
        let numbered = dir
            .path()
            .join(std::ffi::OsStr::from_bytes(b"bad\xff (2).txt"));
        assert_eq!(fs::read(&numbered).unwrap(), b"replacement");
    }

    #[cfg(unix)]
    #[test]
    fn destination_inside_source_through_symlink_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("A");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("file.txt"), b"x").unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&source, &link).unwrap();
        let destination = dir.path().join("link/sub");
        fs::create_dir(&destination).unwrap();

        let created = transfer(std::slice::from_ref(&source), &destination, false).unwrap();
        assert!(
            created.is_empty(),
            "copying into itself via alias must be a no-op"
        );
    }

    #[cfg(unix)]
    #[test]
    fn copying_a_fifo_is_refused_instead_of_hanging() {
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("pipe");
        unsafe {
            assert_eq!(
                libc::mkfifo(
                    std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes())
                        .unwrap()
                        .as_ptr(),
                    0o644
                ),
                0
            );
        }
        let destination = dir.path().join("dest");
        fs::create_dir(&destination).unwrap();
        let result = transfer(std::slice::from_ref(&fifo), &destination, false);
        assert!(result.is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rename_onto_dangling_symlink_is_a_collision() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        fs::write(&file, b"a").unwrap();
        std::os::unix::fs::symlink(dir.path().join("missing"), dir.path().join("b.txt")).unwrap();
        assert!(matches!(
            rename(&file, "b.txt"),
            Err(FsError::AlreadyExists(_))
        ));
        assert_eq!(fs::read(&file).unwrap(), b"a");
    }

    #[cfg(unix)]
    #[test]
    fn copied_directory_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("private");
        fs::create_dir(&source).unwrap();
        fs::set_permissions(&source, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(source.join("secret.txt"), b"s").unwrap();
        let destination = dir.path().join("dest");
        fs::create_dir(&destination).unwrap();
        transfer(std::slice::from_ref(&source), &destination, false).unwrap();
        let mode = fs::metadata(destination.join("private"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700);
    }

    #[test]
    fn permanent_delete_refuses_the_root() {
        assert!(delete_permanent(&[PathBuf::from("/")]).is_err());
        assert!(delete_permanent(&[PathBuf::from("")]).is_err());
    }
}
