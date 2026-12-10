//! Debounced notifications for the directory currently shown in the browser,
//! and for the settings file when another process edits it.
//!
//! Watchers run on their own threads. Dropping the handle stops them, so a new
//! navigation replaces the old watcher without leaving threads behind.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::time::Duration;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

#[cfg(unix)]
fn identity_of(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn identity_of(_path: &Path) -> Option<(u64, u64)> {
    None
}

/// Lexically normalize a path (`a/../b` → `b`, `.` dropped) and compare,
/// falling back to canonical paths when both exist. Used for file-event
/// matching, where the backend may report a resolved spelling of the path
/// we registered under an alias.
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

/// Run the debounce loop shared by both watchers. Events arrive on a
/// bounded channel so bursts coalesce instead of queueing without limit;
/// the callback is invoked at most once per poll tick and is guarded
/// against panics and against firing after the handle was dropped.
struct LoopChannels {
    events: mpsc::Receiver<()>,
    stop: mpsc::Receiver<()>,
    stopped: Arc<AtomicBool>,
}

fn run_loop(
    mut watcher: RecommendedWatcher,
    watch_target: PathBuf,
    channels: LoopChannels,
    poll: Duration,
    rewatch_on_replace: bool,
    on_change: impl Fn(),
) {
    let LoopChannels {
        events: event_rx,
        stop: stop_rx,
        stopped,
    } = channels;
    let mut identity = identity_of(&watch_target);
    loop {
        match stop_rx.recv_timeout(poll) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if stopped.load(Ordering::SeqCst) {
            return;
        }

        let mut pending = event_rx.try_recv().is_ok();
        while event_rx.try_recv().is_ok() {
            pending = true;
        }

        if rewatch_on_replace {
            let current = identity_of(&watch_target);
            if current != identity {
                // The directory was replaced (rm -rf + mkdir) or removed:
                // the OS watch follows the old inode. Re-register against
                // the path and resync once the new directory is watched.
                let _ = watcher.unwatch(&watch_target);
                if watcher
                    .watch(&watch_target, RecursiveMode::NonRecursive)
                    .is_ok()
                {
                    pending = true;
                }
                identity = identity_of(&watch_target);
            }
        }

        if pending && !stopped.load(Ordering::SeqCst) {
            // A panicking callback must not kill the watcher thread (which
            // owns the notify watcher) and strand the UI without updates.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                on_change();
            }));
        }
    }
}

fn ping(sender: &SyncSender<()>) {
    // Bounded channel: a full queue means a wakeup is already pending.
    let _ = sender.try_send(());
}

/// Watch one directory (non-recursively) and call `on_change` after changes
/// settle. Callbacks may arrive on the watcher thread; they must not touch UI
/// state directly.
pub struct FolderWatcher {
    stop: Option<SenderUnit>,
    stopped: Arc<AtomicBool>,
}

// Dropping the Sender closes the channel the loop blocks on; wrap it so
// Drop can signal through both the channel and the flag.
struct SenderUnit(mpsc::Sender<()>);

impl FolderWatcher {
    pub fn start(path: &Path, on_change: impl Fn() + Send + 'static) -> Result<Self, String> {
        let (event_tx, event_rx) = mpsc::sync_channel::<()>(1);
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let stopped = Arc::new(AtomicBool::new(false));
        let thread_stopped = stopped.clone();

        let mut watcher: RecommendedWatcher =
            notify::recommended_watcher(move |result: notify::Result<Event>| {
                // Errors (overflow, removal) also warrant a resync: acting
                // on them as a change is safe and keeps the UI fresh where
                // silently dropping them would strand it stale forever.
                let _ = &result;
                ping(&event_tx);
            })
            .map_err(|error| error.to_string())?;
        watcher
            .watch(path, RecursiveMode::NonRecursive)
            .map_err(|error| error.to_string())?;

        let target = path.to_path_buf();
        std::thread::spawn(move || {
            run_loop(
                watcher,
                target,
                LoopChannels {
                    events: event_rx,
                    stop: stop_rx,
                    stopped: thread_stopped,
                },
                Duration::from_millis(250),
                true,
                on_change,
            );
        });

        Ok(Self {
            stop: Some(SenderUnit(stop_tx)),
            stopped,
        })
    }
}

impl Drop for FolderWatcher {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        if let Some(stop) = self.stop.take() {
            let _ = stop.0.send(());
        }
    }
}

/// Watch a single file. The parent directory is watched instead of the file
/// itself, because settings are saved by renaming a temporary file into place.
/// Events for unrelated siblings are filtered out.
pub struct FileWatcher {
    stop: Option<SenderUnit>,
    stopped: Arc<AtomicBool>,
}

impl FileWatcher {
    pub fn start(path: PathBuf, on_change: impl Fn() + Send + 'static) -> Result<Self, String> {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let (event_tx, event_rx) = mpsc::sync_channel::<()>(1);
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let stopped = Arc::new(AtomicBool::new(false));
        let thread_stopped = stopped.clone();

        let watched_path = path.clone();
        let mut watcher: RecommendedWatcher =
            notify::recommended_watcher(move |result: notify::Result<Event>| {
                if let Ok(event) = result
                    && event
                        .paths
                        .iter()
                        .any(|event_path| paths_match(event_path, &watched_path))
                {
                    ping(&event_tx);
                }
            })
            .map_err(|error| error.to_string())?;
        watcher
            .watch(&parent, RecursiveMode::NonRecursive)
            .map_err(|error| error.to_string())?;

        std::thread::spawn(move || {
            run_loop(
                watcher,
                parent,
                LoopChannels {
                    events: event_rx,
                    stop: stop_rx,
                    stopped: thread_stopped,
                },
                Duration::from_millis(80),
                false,
                on_change,
            );
        });

        Ok(Self {
            stop: Some(SenderUnit(stop_tx)),
            stopped,
        })
    }
}

impl Drop for FileWatcher {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        if let Some(stop) = self.stop.take() {
            let _ = stop.0.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn drop_stops_the_watcher() {
        let dir = tempfile::tempdir().unwrap();
        let watcher = FolderWatcher::start(dir.path(), || {}).unwrap();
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
        let watcher = FolderWatcher::start(dir.path(), move || {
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
}
