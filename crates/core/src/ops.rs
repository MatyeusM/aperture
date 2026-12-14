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

/// Spawn a new Aperture process initialised at `dir` (the binary takes
/// an optional initial folder as its first argument). The child is
/// reaped on a background thread like other launched executables.
pub fn open_in_new_instance(dir: &Path) -> Result<(), FsError> {
    open_in_new_instance_pid(dir).map(|_| ())
}

/// Like [`open_in_new_instance`], returning the child's PID so callers
/// can watch for its window.
pub fn open_in_new_instance_pid(dir: &Path) -> Result<u32, FsError> {
    let exe = std::env::current_exe().map_err(|error| FsError::io(dir, error))?;
    let mut command = Command::new(exe);
    command
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match command.spawn() {
        Ok(mut child) => {
            let pid = child.id();
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(pid)
        }
        Err(error) => Err(FsError::io(dir, error)),
    }
}

pub fn open_external(path: &Path) -> Result<(), FsError> {
    open::that_detached(path)
        .map_err(|error| FsError::message(format!("Could not open “{}”: {error}", path.display())))
}

/// Launch an executable directly instead of handing it to the desktop MIME
/// opener. AppImages need this: no handler is registered for them, so
/// `xdg-open` would offer to download the file in a browser. Windows
/// programs (`.exe`/`.msi`/`.bat`/`.cmd`) go through Wine for the same
/// reason: the desktop opener resolves `.exe` to an archiver (FileRoller
/// claims the MIME type) instead of running it, which surfaces as a
/// chooser popup rather than the program the user asked to run.
pub fn launch_executable(path: &Path) -> Result<(), FsError> {
    launch_executable_pid(path).map(|_| ())
}

/// Like [`launch_executable`], returning the child's PID so callers can
/// watch for its window.
pub fn launch_executable_pid(path: &Path) -> Result<u32, FsError> {
    let extension = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let via_wine = matches!(extension.as_str(), "exe" | "msi" | "bat" | "cmd" | "com");
    let mut command = if extension == "msi" {
        let mut command = Command::new("wine");
        command.arg("msiexec").arg("/i").arg(path);
        command
    } else if via_wine {
        let mut command = Command::new("wine");
        command.arg(path);
        command
    } else {
        Command::new(path)
    };
    if let Some(parent) = path.parent() {
        command.current_dir(parent);
    }
    match command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        // Reap in the background so finished children do not linger as
        // zombies for the whole session.
        Ok(mut child) => {
            let pid = child.id();
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(pid)
        }
        Err(error) if via_wine && error.kind() == std::io::ErrorKind::NotFound => {
            Err(FsError::message(format!(
                "Wine is not installed, so “{}” cannot be run",
                path.display()
            )))
        }
        Err(error) => Err(FsError::io(path, error)),
    }
}

/// Open the user's terminal in `dir`. Uses `$TERMINAL` first, then common
/// terminals. The child inherits `current_dir`, so no shell quoting is needed.
pub fn open_terminal(dir: &Path) -> Result<(), FsError> {
    open_terminal_pid(dir).map(|_| ())
}

/// Like [`open_terminal`], returning the child's PID so callers can watch
/// for its window.
pub fn open_terminal_pid(dir: &Path) -> Result<u32, FsError> {
    if !dir.is_dir() {
        return Err(FsError::NotADirectory(dir.to_path_buf()));
    }

    // Each candidate is (program, leading args). `$TERMINAL` may carry
    // flags ("kitty --single-instance"); keep them instead of discarding.
    let mut candidates: Vec<(String, Vec<String>)> = Vec::new();
    if let Ok(terminal) = std::env::var("TERMINAL") {
        let mut words = terminal.split_whitespace();
        if let Some(program) = words.next() {
            candidates.push((program.to_string(), words.map(str::to_string).collect()));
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
        candidates.push((terminal.into(), Vec::new()));
    }

    let mut last_error = None;
    for (terminal, args) in candidates {
        let mut command = Command::new(&terminal);
        command.current_dir(dir).args(&args);
        if terminal == "xdg-terminal-exec" {
            command.arg(format!("--dir={}", dir.display()));
        }
        match command.spawn() {
            // Reap in the background (see launch_executable). Note a
            // successful spawn whose terminal exits with an error is not
            // detected; trying the next candidate would need a wait that
            // would freeze the caller, so spawn success remains the signal.
            Ok(mut child) => {
                let pid = child.id();
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(pid);
            }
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
        .unwrap_or_else(|_| parent.join(format!("{stem} (extracted {})", std::process::id())))
}

/// Zip `sources` into a new archive beside them and return its path.
/// A single folder keeps its name (`sub/` → `sub.zip`); anything else
/// (multiple items, a single file) becomes `Archive.zip`. The name is
/// uniquified so an existing archive is never overwritten.
pub fn create_archive(sources: &[PathBuf]) -> Result<PathBuf, FsError> {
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
    let destination = unique_path(&parent.join(name))?;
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
