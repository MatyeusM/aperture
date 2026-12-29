//! Raw inotify backend for [`super`]: fd setup, event draining, and
//! the shared debounce loop. Unix-only; the public watcher types in
//! the parent module spawn `run_loop` on a thread.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::{WatchBatch, identity_of};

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
pub(super) struct RawWatcher {
    fd: libc::c_int,
    wd: libc::c_int,
}

#[cfg(unix)]
impl RawWatcher {
    pub(super) fn watch(path: &Path) -> Result<Self, String> {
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
                batch.membership_changed |= mask
                    & (libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO)
                    != 0;
                let raw_name = &buf[offset + 16..offset + 16 + len];
                let name_len = raw_name.iter().position(|byte| *byte == 0).unwrap_or(len);
                if name_len > 0 {
                    let name = std::ffi::OsStr::from_bytes(&raw_name[..name_len]);
                    if filter(&watch_dir.join(name)) {
                        if batch.names.len() < 4096 {
                            batch.names.push(name.to_os_string());
                        } else {
                            batch.overflow = true;
                        }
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
pub(super) fn run_loop(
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
                batch.membership_changed |= drained.membership_changed;
                if batch.names.len() < 4096 {
                    batch.names.extend(drained.names);
                } else if !drained.names.is_empty() {
                    batch.overflow = true;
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
