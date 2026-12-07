use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering};

use crate::error::FsError;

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
    Ok(trimmed)
}

pub fn create_folder(parent: &Path, name: &str) -> Result<PathBuf, FsError> {
    let name = validate_name(name)?;
    let target = parent.join(name);
    if target.exists() {
        return Err(FsError::AlreadyExists(target));
    }
    fs::create_dir(&target).map_err(|error| FsError::io(&target, error))?;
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
    if target.exists() {
        return Err(FsError::AlreadyExists(target));
    }
    fs::rename(path, &target).map_err(|error| FsError::io(path, error))?;
    Ok(target)
}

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
    trash::os_limited::is_empty().unwrap_or(true)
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
fn trash_info_path(path: &Path) -> Option<PathBuf> {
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
    let info_paths: Vec<PathBuf> = paths
        .iter()
        .filter_map(|path| trash_info_path(path))
        .collect();
    let items = trash::os_limited::list().map_err(|error| FsError::message(error.to_string()))?;
    let matched: Vec<_> = items
        .into_iter()
        .filter(|item| {
            info_paths
                .iter()
                .any(|info| info == &PathBuf::from(&item.id))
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
        remove_recursive(path)?;
    }
    Ok(())
}

pub fn open_external(path: &Path) -> Result<(), FsError> {
    open::that_detached(path)
        .map_err(|error| FsError::message(format!("Could not open “{}”: {error}", path.display())))
}

/// Launch an executable directly instead of handing it to the desktop MIME
/// opener. AppImages need this: no handler is registered for them, so
/// `xdg-open` would offer to download the file in a browser.
pub fn launch_executable(path: &Path) -> Result<(), FsError> {
    let mut command = Command::new(path);
    if let Some(parent) = path.parent() {
        command.current_dir(parent);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| FsError::io(path, error))
}

/// Open the user's terminal in `dir`. Uses `$TERMINAL` first, then common
/// terminals. The child inherits `current_dir`, so no shell quoting is needed.
pub fn open_terminal(dir: &Path) -> Result<(), FsError> {
    if !dir.is_dir() {
        return Err(FsError::NotADirectory(dir.to_path_buf()));
    }

    let mut candidates: Vec<String> = Vec::new();
    if let Ok(terminal) = std::env::var("TERMINAL") {
        let first = terminal.split_whitespace().next().unwrap_or_default();
        if !first.is_empty() {
            candidates.push(first.to_string());
        }
    }
    for terminal in [
        "xdg-terminal-exec",
        "kitty",
        "ghostty",
        "alacritty",
        "foot",
        "wezterm",
        "konsole",
        "gnome-terminal",
        "xfce4-terminal",
        "xterm",
    ] {
        candidates.push(terminal.into());
    }

    let mut last_error = None;
    for terminal in candidates {
        let mut command = Command::new(&terminal);
        command.current_dir(dir);
        if terminal == "xdg-terminal-exec" {
            command.arg(format!("--dir={}", dir.display()));
        }
        match command.spawn() {
            Ok(_) => return Ok(()),
            Err(error) => last_error = Some(error),
        }
    }

    Err(FsError::message(match last_error {
        Some(error) => format!("Could not start a terminal: {error}"),
        None => "Could not find a terminal emulator".into(),
    }))
}

/// A non-colliding destination folder for extracting `archive`.
pub fn default_extract_dir(archive: &Path) -> PathBuf {
    let parent = archive.parent().unwrap_or_else(|| Path::new("."));
    let name = archive
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archive".into());
    let lower = name.to_ascii_lowercase();
    let stem = [
        ".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tgz", ".txz", ".tbz2", ".tzst", ".zip",
        ".7z", ".rar", ".tar",
    ]
    .iter()
    .find_map(|suffix| {
        lower
            .strip_suffix(suffix)
            .map(|_| &name[..name.len() - suffix.len()])
    })
    .unwrap_or(&name);

    unique_path(&parent.join(stem))
}

/// A dangling symlink still occupies its name, so `exists()` is not enough.
fn taken(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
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
pub fn unique_path(base: &Path) -> PathBuf {
    if !taken(base) {
        return base.to_path_buf();
    }
    let Some(name) = base.file_name().and_then(|name| name.to_str()) else {
        return base.to_path_buf();
    };
    let (stem, suffix) = name_parts(name);
    let parent = base.parent().unwrap_or_else(|| Path::new("."));

    for index in 2..10_000 {
        let candidate = parent.join(format!("{stem} ({index}){suffix}"));
        if !taken(&candidate) {
            return candidate;
        }
    }
    base.to_path_buf()
}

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
            return self.bytes.load(Ordering::Relaxed) as f64 / bytes as f64;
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
        if (move_items && source.parent() == Some(destination)) || destination.starts_with(source) {
            continue;
        }
        if !source.exists() {
            return Err(FsError::NotFound(source.clone()));
        }
        let name = source
            .file_name()
            .ok_or_else(|| FsError::message("Cannot transfer the filesystem root"))?;
        let target = unique_path(&destination.join(name));

        if move_items {
            move_path(source, &target, job)?;
        } else {
            copy_recursive(source, &target, job)?;
        }
        job.done.fetch_add(1, Ordering::Relaxed);
        created.push(target);
    }
    Ok(created)
}

fn move_path(source: &Path, target: &Path, job: &Job) -> Result<(), FsError> {
    match fs::rename(source, target) {
        Ok(()) => Ok(()),
        Err(_) => {
            copy_recursive(source, target, job)?;
            remove_recursive(source)
        }
    }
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
        return Ok(());
    }

    let copied = fs::copy(source, target).map_err(|error| FsError::io(source, error))?;
    job.bytes.fetch_add(copied as i64, Ordering::Relaxed);
    Ok(())
}

fn remove_recursive(path: &Path) -> Result<(), FsError> {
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
        assert_eq!(unique_path(&archive), dir.path().join("photos (2).tar.gz"));

        let link = dir.path().join("stale.txt");
        std::os::unix::fs::symlink(dir.path().join("missing"), &link).unwrap();
        assert_eq!(unique_path(&link), dir.path().join("stale (2).txt"));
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
}
