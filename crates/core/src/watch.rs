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
use std::time::{Duration, Instant};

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
}

#[cfg(unix)]
const WATCH_MASK: u32 = libc::IN_CREATE
    | libc::IN_DELETE
    | libc::IN_MODIFY
    | libc::IN_CLOSE_WRITE
    | libc::IN_MOVED_FROM
    | libc::IN_MOVED_TO
    | libc::IN_ATTRIB
    | libc::IN_DELETE_SELF
    | libc::IN_MOVE_SELF;

#[cfg(unix)]
struct RawWatcher {
    fd: libc::c_int,
    wd: libc::c_int,
}

#[cfg(unix)]
impl RawWatcher {
    fn watch(path: &Path) -> Result<Self, String> {
        // SAFETY: inotify_init1 with fixed flags; fd is owned by Self.
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        match Self::add(fd, path) {
            Ok(wd) => Ok(Self { fd, wd }),
            Err(error) => {
                // SAFETY: fd is valid and still owned by this stack frame.
                unsafe { libc::close(fd) };
                Err(error)
            }
        }
    }

    fn add(fd: libc::c_int, path: &Path) -> Result<libc::c_int, String> {
        use std::os::unix::ffi::OsStrExt;
        let c_path = std::ffi::CString::new(path.as_os_str().as_bytes())
            .map_err(|_| "path contains NUL".to_string())?;
        // SAFETY: fd valid, c_path NUL-terminated and alive for the call.
        let wd = unsafe { libc::inotify_add_watch(fd, c_path.as_ptr(), WATCH_MASK) };
        if wd < 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(wd)
    }

    fn rewatch(&mut self, path: &Path) -> bool {
        // SAFETY: fd/wd owned by Self. Removing a stale watch may fail
        // (already gone); the add decides success.
        unsafe { libc::inotify_rm_watch(self.fd, self.wd) };
        match Self::add(self.fd, path) {
            Ok(wd) => {
                self.wd = wd;
                true
            }
            Err(_) => false,
        }
    }
}

#[cfg(unix)]
impl Drop for RawWatcher {
    fn drop(&mut self) {
        // SAFETY: fd owned by Self and closed exactly once here.
        unsafe { libc::close(self.fd) };
    }
}

/// Wait up to `timeout` for the watch fd to become readable.
#[cfg(unix)]
fn wait_readable(watcher: &RawWatcher, timeout: Duration) -> bool {
    let mut pfd = libc::pollfd {
        fd: watcher.fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let millis = timeout.as_millis().min(i32::MAX as u128) as libc::c_int;
    loop {
        // SAFETY: pfd points to valid stack storage for the call.
        let rc = unsafe { libc::poll(&mut pfd, 1, millis) };
        if rc >= 0 {
            return rc > 0 && pfd.revents & libc::POLLIN != 0;
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return false;
        }
    }
}

/// Drain all pending inotify events into a batch. `filter` decides which
/// events contribute their name; an overflow always marks the batch
/// (acting on it as a full resync is the safe response).
#[cfg(unix)]
fn drain_events(
    watcher: &RawWatcher,
    watch_dir: &Path,
    filter: &dyn Fn(&Path) -> bool,
) -> WatchBatch {
    use std::os::unix::ffi::OsStrExt;
    fn u32_at(buf: &[u8], offset: usize) -> u32 {
        u32::from_ne_bytes(buf[offset..offset + 4].try_into().expect("4 bytes"))
    }

    let mut batch = WatchBatch::default();
    let mut buf = [0u8; 8192];
    loop {
        // SAFETY: fd valid and nonblocking; buf is writable stack storage.
        let count = unsafe {
            libc::read(
                watcher.fd,
                buf.as_mut_ptr().cast::<libc::c_void>(),
                buf.len(),
            )
        };
        if count < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break; // WouldBlock (drained) or a real error: resync elsewhere
        }
        if count == 0 {
            break;
        }
        let count = count as usize;
        let mut offset = 0;
        while offset + 16 <= count {
            let mask = u32_at(&buf, offset + 4);
            let len = u32_at(&buf, offset + 12) as usize;
            if offset + 16 + len > count {
                break;
            }
            if mask & libc::IN_Q_OVERFLOW != 0 {
                batch.overflow = true;
            } else {
                let raw_name = &buf[offset + 16..offset + 16 + len];
                let name_len = raw_name.iter().position(|byte| *byte == 0).unwrap_or(len);
                if name_len > 0 {
                    let name = std::ffi::OsStr::from_bytes(&raw_name[..name_len]);
                    if filter(&watch_dir.join(name)) && batch.names.len() < 4096 {
                        batch.names.push(name.to_os_string());
                    }
                }
            }
            offset += 16 + len;
        }
        if count < buf.len() {
            break;
        }
    }
    batch
}

/// Debounce loop shared by both watchers: events are collected over one
/// tick (`poll`), then the callback fires at most once. Replacing the
/// watched directory re-registers the watch and resyncs once.
#[cfg(unix)]
fn run_loop(
    mut watcher: RawWatcher,
    watch_target: PathBuf,
    poll: Duration,
    rewatch_on_replace: bool,
    filter: impl Fn(&Path) -> bool,
    stopped: Arc<AtomicBool>,
    on_change: impl Fn(WatchBatch),
) {
    let mut identity = identity_of(&watch_target);
    loop {
        if stopped.load(Ordering::SeqCst) {
            return;
        }
        let tick_start = Instant::now();
        let mut batch = WatchBatch::default();
        while tick_start.elapsed() < poll {
            if stopped.load(Ordering::SeqCst) {
                return;
            }
            let remaining = poll.saturating_sub(tick_start.elapsed());
            if remaining.is_zero() {
                break;
            }
            let slice = remaining.min(Duration::from_millis(25));
            if wait_readable(&watcher, slice) {
                let drained = drain_events(&watcher, &watch_target, &filter);
                batch.overflow |= drained.overflow;
                if batch.names.len() < 4096 {
                    batch.names.extend(drained.names);
                }
            }
        }
        if batch.names.len() > 4096 {
            // Absurd burst in one tick: receivers resync wholesale.
            batch.names.clear();
            batch.overflow = true;
        }

        if rewatch_on_replace {
            let current = identity_of(&watch_target);
            if current != identity {
                // The directory was replaced (rm -rf + mkdir) or removed:
                // the OS watch follows the old inode. Re-register against
                // the path and resync once the new directory is watched.
                if watcher.rewatch(&watch_target) {
                    batch.overflow = true;
                }
                identity = identity_of(&watch_target);
            }
        }

        if (!batch.names.is_empty() || batch.overflow) && !stopped.load(Ordering::SeqCst) {
            // Deduplicate preserving order: receivers apply final-state
            // per name, so repeats within a tick carry no information.
            let mut seen = std::collections::HashSet::new();
            batch.names.retain(|name| seen.insert(name.clone()));
            // A panicking callback must not kill the watcher thread (which
            // owns the watch fd) and strand the UI without updates.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                on_change(batch);
            }));
        }
    }
}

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
