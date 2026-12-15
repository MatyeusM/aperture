//! Trash move/restore and permanent deletion.

use std::path::{Path, PathBuf};

use crate::error::FsError;

use super::transfer::remove_recursive;

/// Move paths to the desktop trash. Partial failure is reported; successful
/// items stay trashed.
pub fn trash(paths: &[PathBuf]) -> Result<(), FsError> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut first_error = None;
    for path in paths {
        if let Err(error) = trash::delete(path)
            && first_error.is_none()
        {
            first_error = Some(FsError::message(format!(
                "Could not move “{}” to trash: {error}",
                path.display()
            )));
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Whether the trash has no items. Blocking; call from a worker.
pub fn trash_is_empty() -> bool {
    // Enumeration failure must not claim "empty": that would offer to
    // empty a trash we simply failed to look at.
    trash::os_limited::is_empty().unwrap_or(false)
}

/// Permanently remove everything in the trash.
pub fn empty_trash() -> Result<(), FsError> {
    let items = trash::os_limited::list().map_err(|error| FsError::message(error.to_string()))?;
    if items.is_empty() {
        return Ok(());
    }
    trash::os_limited::purge_all(items).map_err(|error| FsError::message(error.to_string()))
}

/// Match a file shown in a trash `files` folder to its `.trashinfo` file.
/// Pure string work: no disk access and no locale assumptions.
pub(super) fn trash_info_path(path: &Path) -> Option<PathBuf> {
    let file = path.file_name()?;
    let files = path.parent()?;
    let root = files.parent()?;
    let mut info_name = file.to_os_string();
    info_name.push(".trashinfo");
    Some(root.join("info").join(info_name))
}

/// Restore the trashed items shown at `paths` in a trash `files` folder.
/// Blocking; call from a worker.
pub fn restore_from_trash(paths: &[PathBuf]) -> Result<(), FsError> {
    if paths.is_empty() {
        return Ok(());
    }
    let infos: Vec<Option<PathBuf>> = paths.iter().map(|path| trash_info_path(path)).collect();
    if infos.iter().any(Option::is_none) {
        return Err(FsError::message(
            "Some selected items are not directly in the trash",
        ));
    }
    let info_paths: Vec<PathBuf> = infos.into_iter().map(Option::unwrap).collect();
    let items = trash::os_limited::list().map_err(|error| FsError::message(error.to_string()))?;
    // Every selected path must map to a listed trash item before anything
    // is restored; silently skipping some would report success for work
    // that never happened (e.g. an item already restored by another program).
    let unmatched = info_paths.iter().any(|info| {
        !items
            .iter()
            .any(|item| Path::new(&item.id) == info.as_path())
    });
    if unmatched {
        return Err(FsError::message(
            "Some selected items are no longer in the trash",
        ));
    }
    let matched: Vec<_> = items
        .into_iter()
        .filter(|item| {
            info_paths
                .iter()
                .any(|info| info.as_path() == Path::new(&item.id))
        })
        .collect();
    if matched.is_empty() {
        return Err(FsError::message("Those items are no longer in the trash"));
    }
    trash::os_limited::restore_all(matched).map_err(|error| FsError::message(error.to_string()))
}

/// Restore every item in the trash. Blocking; call from a worker.
pub fn restore_all_trashed() -> Result<(), FsError> {
    let items = trash::os_limited::list().map_err(|error| FsError::message(error.to_string()))?;
    if items.is_empty() {
        return Ok(());
    }
    trash::os_limited::restore_all(items).map_err(|error| FsError::message(error.to_string()))
}

/// Permanently delete paths. Directories are removed recursively; symlinks
/// are unlinked rather than followed.
pub fn delete_permanent(paths: &[PathBuf]) -> Result<(), FsError> {
    for path in paths {
        // Guard the catastrophic inputs a caller bug could supply: the
        // filesystem root (no parent), the empty path, and `.` / `..`.
        let refused = path.as_os_str().is_empty()
            || path.parent().is_none()
            || matches!(
                path.file_name().and_then(|name| name.to_str()),
                Some(".") | Some("..")
            );
        if refused {
            return Err(FsError::message(format!(
                "Refusing to delete “{}”",
                path.display()
            )));
        }
        remove_recursive(path)?;
    }
    Ok(())
}
