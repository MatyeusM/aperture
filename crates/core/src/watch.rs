//! Debounced notifications for the directory currently shown in the browser,
//! and for the settings file when another process edits it.
//!
//! Implemented directly on inotify: one fd per watcher, events drained on
//! the watcher thread and coalesced into at most one callback per tick.
//! Dropping the handle stops the thread, so a new navigation replaces the
//! old watcher without leaving threads behind.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(unix)]
fn identity_of(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.dev(), metadata.ino()))
}

/// Lexically normalize a path (`a/../b` → `b`, `.` dropped) and compare,
/// falling back to canonical paths when both exist. Used for file-event
/// matching, where the backend may report a resolved spelling of the path
/// we registered under an alias.
#[cfg_attr(not(unix), allow(dead_code))]
fn paths_match(left: &Path, right: &Path) -> bool {
    fn normalize(path: &Path) -> PathBuf {
        use std::path::Component;
        let mut out = PathBuf::new();
        for component in path.components() {
            match component {
                Component::RootDir => out.push("/"),
                Component::Prefix(prefix) => out.push(prefix.as_os_str()),
                Component::CurDir => {}
                Component::ParentDir => {
                    if !out.pop() {
                        out.push("..");
                    }
                }
                Component::Normal(part) => out.push(part),
            }
        }
        out
    }
    if normalize(left) == normalize(right) {
        return true;
    }
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// One coalesced tick of filesystem changes: the names (relative to the
/// watched directory) that changed, deduplicated. `overflow` means the
/// event stream overflowed, too many names arrived, or the watched
/// directory was replaced — receivers must fall back to a full resync.
#[derive(Debug, Default)]
pub struct WatchBatch {
    pub names: Vec<OsString>,
    pub overflow: bool,
    /// A name may have appeared, disappeared or been replaced.
    pub membership_changed: bool,
}

#[cfg(unix)]
mod raw;
#[cfg(unix)]
use raw::{RawWatcher, run_loop};

/// Watch one directory (non-recursively) and call `on_change` after changes
/// settle. Callbacks may arrive on the watcher thread; they must not touch UI
/// state directly.
pub struct FolderWatcher {
    stopped: Arc<AtomicBool>,
}

impl FolderWatcher {
    #[cfg(unix)]
    pub fn start(
        path: &Path,
        on_change: impl Fn(WatchBatch) + Send + 'static,
    ) -> Result<Self, String> {
        let watcher = RawWatcher::watch(path)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let thread_stopped = stopped.clone();
        let target = path.to_path_buf();
        std::thread::spawn(move || {
            run_loop(
                watcher,
                target,
                Duration::from_millis(250),
                true,
                |_| true,
                thread_stopped,
                on_change,
            );
        });
        Ok(Self { stopped })
    }

    #[cfg(not(unix))]
    pub fn start(
        _path: &Path,
        _on_change: impl Fn(WatchBatch) + Send + 'static,
    ) -> Result<Self, String> {
        Err("filesystem watching is unsupported on this platform".to_string())
    }
}

impl Drop for FolderWatcher {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
    }
}

/// Watch a single file. The parent directory is watched instead of the file
/// itself, because settings are saved by renaming a temporary file into place.
/// Events for unrelated siblings are filtered out.
pub struct FileWatcher {
    stopped: Arc<AtomicBool>,
}

impl FileWatcher {
    #[cfg(unix)]
    pub fn start(
        path: PathBuf,
        on_change: impl Fn(WatchBatch) + Send + 'static,
    ) -> Result<Self, String> {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let watcher = RawWatcher::watch(&parent)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let thread_stopped = stopped.clone();
        let watched_path = path.clone();
        std::thread::spawn(move || {
            run_loop(
                watcher,
                parent,
                Duration::from_millis(80),
                false,
                move |event_path: &Path| paths_match(event_path, &watched_path),
                thread_stopped,
                on_change,
            );
        });
        Ok(Self { stopped })
    }

    #[cfg(not(unix))]
    pub fn start(
        _path: PathBuf,
        _on_change: impl Fn(WatchBatch) + Send + 'static,
    ) -> Result<Self, String> {
        Err("filesystem watching is unsupported on this platform".to_string())
    }
}

impl Drop for FileWatcher {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn drop_stops_the_watcher() {
        let dir = tempfile::tempdir().unwrap();
        let watcher = FolderWatcher::start(dir.path(), |_| {}).unwrap();
        drop(watcher);
        std::thread::sleep(Duration::from_millis(10));
    }

    #[test]
    fn paths_match_normalizes_dotdot_and_curdir() {
        assert!(paths_match(Path::new("/a/b/../c"), Path::new("/a/c")));
        assert!(paths_match(Path::new("/a/./c"), Path::new("/a/c")));
        assert!(!paths_match(Path::new("/a/b"), Path::new("/a/c")));
    }

    #[test]
    fn panicking_callback_does_not_kill_watching() {
        let dir = tempfile::tempdir().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let watcher = FolderWatcher::start(dir.path(), move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            panic!("test callback panic");
        })
        .unwrap();
        std::fs::write(dir.path().join("a.txt"), b"x").unwrap();
        // Poll interval is 250 ms; the callback fires (and panics) at least
        // once, and the thread must survive to deliver a later event too.
        std::thread::sleep(Duration::from_millis(600));
        std::fs::write(dir.path().join("b.txt"), b"y").unwrap();
        std::thread::sleep(Duration::from_millis(600));
        drop(watcher);
        assert!(calls.load(Ordering::SeqCst) >= 2);
    }

    #[cfg(unix)]
    #[test]
    fn file_watcher_sees_atomic_replace() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("settings.toml");
        std::fs::write(&target, "a").unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let watcher = FileWatcher::start(target.clone(), move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        // Unrelated sibling writes must not fire.
        std::fs::write(dir.path().join("other.txt"), "x").unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        // Save-by-rename (temp file moved over the target) must fire.
        let tmp = dir.path().join(".tmp");
        std::fs::write(&tmp, "b").unwrap();
        std::fs::rename(&tmp, &target).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        drop(watcher);
        assert!(calls.load(Ordering::SeqCst) >= 1);
    }

    #[cfg(unix)]
    #[test]
    fn folder_watcher_delivers_changed_names() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<WatchBatch>();
        let watcher = FolderWatcher::start(dir.path(), move |batch| {
            let _ = tx.send(batch);
        })
        .unwrap();
        std::fs::write(dir.path().join("a.txt"), b"x").unwrap();
        let batch = rx
            .recv_timeout(Duration::from_secs(3))
            .expect("watch batch delivered");
        drop(watcher);
        assert!(!batch.overflow);
        assert!(batch.names.iter().any(|name| name == "a.txt"), "{batch:?}");
    }
}
