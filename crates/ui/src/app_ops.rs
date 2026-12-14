//! File operations invoked by the browser toolbar and context menus.

use core::pin::Pin;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use aperture_core::error::FsError;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};

use crate::app::qobject::AppController;
use crate::app_props::properties_text;
use crate::shared::{copy_uri_list, set_clipboard_bytes, to_paths};

/// Striped locks serializing mutating file operations per target area:
/// rapid successive actions on the same paths (rename-then-trash,
/// paste-then-paste) execute in issue order instead of racing, while
/// operations on unrelated paths proceed in parallel (a long copy no
/// longer blocks a rename elsewhere). Completions are additionally
/// sequenced by `op_generation`.
const OP_STRIPE_COUNT: usize = 32;

fn stripe_lock(key: &Path) -> Arc<Mutex<()>> {
    static STRIPES: OnceLock<Vec<Arc<Mutex<()>>>> = OnceLock::new();
    let stripes = STRIPES.get_or_init(|| {
        (0..OP_STRIPE_COUNT)
            .map(|_| Arc::new(Mutex::new(())))
            .collect()
    });
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.to_string_lossy().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    stripes[(hash % OP_STRIPE_COUNT as u64) as usize].clone()
}

impl AppController {
    pub fn copy_paths(mut self: Pin<&mut Self>, paths: &QStringList, cut: bool) {
        let paths = to_paths(paths);
        if paths.is_empty() {
            return;
        }
        let label = if cut { "Cut" } else { "Copied" };
        self.as_mut().notify(
            QString::from(format!(
                "{label} {} item{}",
                paths.len(),
                if paths.len() == 1 { "" } else { "s" }
            )),
            QString::from("info"),
        );
        self.as_mut().rust_mut().clipboard = paths.clone();
        self.as_mut().set_clipboard_count(paths.len() as i32);
        self.as_mut().set_clipboard_cut(cut);
        std::thread::spawn(move || copy_uri_list(&paths));
    }

    pub fn paste(mut self: Pin<&mut Self>) {
        let sources = self.clipboard.clone();
        if sources.is_empty() {
            return;
        }
        let cut = self.clipboard_cut;
        self.as_mut().transfer_paths(sources, cut, "Pasted");
    }

    pub fn drop_paths(mut self: Pin<&mut Self>, paths: &QStringList, move_items: bool) {
        let sources = to_paths(paths);
        if sources.is_empty() {
            return;
        }
        let label = if move_items { "Moved" } else { "Copied" };
        self.as_mut().transfer_paths(sources, move_items, label);
    }

    fn transfer_paths(
        mut self: Pin<&mut Self>,
        sources: Vec<PathBuf>,
        cut: bool,
        label: &'static str,
    ) {
        let destination = self.current.clone();
        let thread = self.qt_thread();
        let job = Arc::new(aperture_core::ops::Job::default());
        // Starting a new transfer cancels the tracked one: overwriting
        // `job` without cancelling would orphan the running operation
        // (uncancellable, and its completion would clear the new job).
        if let Some(previous) = self.job.as_ref() {
            previous
                .cancelled
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let op_generation = self.as_mut().rust_mut().op_generation.clone();
        let seq = op_generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        self.as_mut().rust_mut().job = Some(job.clone());
        self.as_mut().set_operation_busy(true);
        self.as_mut().set_operation_progress(-1.0);
        self.as_mut()
            .set_operation_label(QString::from(format!("{label} {} items", sources.len())));
        let started = Instant::now();
        let lock = stripe_lock(&destination);
        std::thread::spawn(move || {
            let _guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                aperture_core::ops::transfer_with(&sources, &destination, cut, &job)
            }))
            .unwrap_or_else(|_| Err(FsError::message("The operation failed unexpectedly")));
            let note = match &result {
                Ok(created) if !created.is_empty() => {
                    Some(format!("{label} {} items", created.len()))
                }
                Ok(_) => None,
                Err(error) => Some(format!("{label} failed: {error}")),
            };
            if let Some(note) = note {
                crate::shared::notify_if_long(started, &note);
            }
            let _ = thread.queue(move |mut object| {
                if op_generation.load(std::sync::atomic::Ordering::SeqCst) != seq {
                    return; // superseded; newer operation owns busy state
                }
                object.as_mut().set_operation_busy(false);
                object.as_mut().rust_mut().job = None;
                match result {
                    Ok(created) => {
                        // A drop into the same folder moves nothing. Stay quiet.
                        if created.is_empty() {
                            return;
                        }
                        object.as_mut().set_toast(QString::from(format!(
                            "{label} {} item{}",
                            created.len(),
                            if created.len() == 1 { "" } else { "s" }
                        )));
                        object.as_mut().set_toast_kind(QString::from("info"));
                        if cut {
                            object.as_mut().rust_mut().clipboard.clear();
                            object.as_mut().set_clipboard_count(0);
                            object.as_mut().set_clipboard_cut(false);
                        }
                        object.as_mut().reload();
                    }
                    Err(error) => object
                        .as_mut()
                        .notify(QString::from(error.to_string()), QString::from("error")),
                }
            });
        });
    }

    pub fn new_folder(self: Pin<&mut Self>, name: QString) {
        let parent = self.current.clone();
        let name = name.to_string();
        let lock_key = parent.clone();
        self.spawn_op(
            move || aperture_core::ops::create_folder(&parent, &name).map(|_| ()),
            Some("Folder created"),
            true,
            lock_key,
        );
    }

    pub fn rename_path(self: Pin<&mut Self>, path: QString, new_name: QString) {
        let path = PathBuf::from(path.to_string());
        let new_name = new_name.to_string();
        let lock_key = path.clone();
        self.spawn_op(
            move || aperture_core::ops::rename(&path, &new_name).map(|_| ()),
            Some("Renamed"),
            true,
            lock_key,
        );
    }

    pub fn trash_paths(self: Pin<&mut Self>, paths: &QStringList) {
        let paths = to_paths(paths);
        if paths.is_empty() {
            return;
        }
        let lock_key = paths.first().cloned().unwrap_or_default();
        self.spawn_trash_op(
            move || aperture_core::ops::trash(&paths),
            Some("Moved to trash"),
            lock_key,
        );
    }

    pub fn delete_paths(self: Pin<&mut Self>, paths: &QStringList) {
        let paths = to_paths(paths);
        if paths.is_empty() {
            return;
        }
        let lock_key = paths.first().cloned().unwrap_or_default();
        self.spawn_trash_op(
            move || aperture_core::ops::delete_permanent(&paths),
            Some("Deleted"),
            lock_key,
        );
    }

    pub fn empty_trash(self: Pin<&mut Self>) {
        self.spawn_trash_op(
            aperture_core::ops::empty_trash,
            Some("Trash emptied"),
            PathBuf::new(),
        );
    }

    pub fn restore_trash_paths(self: Pin<&mut Self>, paths: &QStringList) {
        let paths = to_paths(paths);
        if paths.is_empty() {
            return;
        }
        let lock_key = paths.first().cloned().unwrap_or_default();
        self.spawn_trash_op(
            move || aperture_core::ops::restore_from_trash(&paths),
            Some("Restored"),
            lock_key,
        );
    }

    pub fn restore_all_trash(self: Pin<&mut Self>) {
        self.spawn_trash_op(
            aperture_core::ops::restore_all_trashed,
            Some("Trash restored"),
            PathBuf::new(),
        );
    }

    pub fn cancel_operation(mut self: Pin<&mut Self>) {
        if let Some(job) = self.job.as_ref() {
            job.cancelled
                .store(true, std::sync::atomic::Ordering::Relaxed);
            self.as_mut()
                .notify(QString::from("Stopping operation…"), QString::from("info"));
        }
    }

    pub fn poll_operation(mut self: Pin<&mut Self>) {
        if let Some(job) = self.job.as_ref() {
            let progress = job.progress();
            self.as_mut().set_operation_progress(progress);
        }
    }

    pub fn copy_path(self: Pin<&mut Self>, path: QString) {
        let text = path.to_string();
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            set_clipboard_bytes("text/plain", text.as_bytes());
            let _ = thread.queue(|mut object| {
                object
                    .as_mut()
                    .notify(QString::from("Path copied"), QString::from("info"));
            });
        });
    }

    pub fn open_terminal(self: Pin<&mut Self>) {
        let dir = self.current.clone();
        let lock_key = dir.clone();
        self.spawn_open_op(
            move || aperture_core::ops::open_terminal_pid(&dir).map(Some),
            lock_key,
        );
    }

    pub fn open_terminal_at(self: Pin<&mut Self>, path: QString) {
        let dir = PathBuf::from(path.to_string());
        let lock_key = dir.clone();
        self.spawn_open_op(
            move || aperture_core::ops::open_terminal_pid(&dir).map(Some),
            lock_key,
        );
    }

    pub fn default_app_name(self: &AppController, path: QString) -> QString {
        let path = PathBuf::from(path.to_string());
        match aperture_core::desktop::default_app_name(&path) {
            Some(name) => QString::from(name.as_str()),
            None => QString::default(),
        }
    }

    pub fn create_file_named(self: Pin<&mut Self>, name: QString) {
        let parent = self.current.clone();
        let name = name.to_string();
        let lock_key = parent.clone();
        self.spawn_op(
            move || aperture_core::ops::create_file_named(&parent, &name).map(|_| ()),
            Some("File created"),
            true,
            lock_key,
        );
    }

    pub fn create_archive(self: Pin<&mut Self>, paths: &QStringList) {
        let paths = to_paths(paths);
        if paths.is_empty() {
            return;
        }
        let lock_key = paths
            .first()
            .and_then(|path| path.parent())
            .map(Path::to_path_buf)
            .unwrap_or_default();
        self.spawn_op(
            move || {
                let destination = aperture_core::ops::archive_destination(&paths)?;
                crate::archive_client::create_archive(&paths, &destination)
                    .map_err(|error| FsError::message(error.to_string()))
            },
            Some("Archive created"),
            true,
            lock_key,
        );
    }

    pub fn open_external(self: Pin<&mut Self>, path: QString) {
        let path = PathBuf::from(path.to_string());
        let lock_key = path.clone();
        self.spawn_open_op(
            move || aperture_core::ops::open_external(&path).map(|()| None),
            lock_key,
        );
    }

    pub fn open_in_new_instance(self: Pin<&mut Self>, path: QString) {
        let path = PathBuf::from(path.to_string());
        let lock_key = path.clone();
        self.spawn_open_op(
            move || aperture_core::ops::open_in_new_instance_pid(&path).map(Some),
            lock_key,
        );
    }

    pub fn show_properties(self: Pin<&mut Self>, path: QString) {
        let path = PathBuf::from(path.to_string());
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let title = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let text =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| properties_text(&path)))
                    .unwrap_or_else(|_| "Properties unavailable".into());
            let _ = thread.queue(move |mut object| {
                object.as_mut().set_properties_title(QString::from(&title));
                object.as_mut().set_properties_text(QString::from(&text));
                object.as_mut().set_properties_visible(true);
            });
        });
    }

    pub fn close_properties(self: Pin<&mut Self>) {
        self.set_properties_visible(false);
    }

    pub fn notify(mut self: Pin<&mut Self>, message: QString, kind: QString) {
        self.as_mut().set_toast(message);
        self.as_mut().set_toast_kind(kind);
    }

    pub fn clear_toast(self: Pin<&mut Self>) {
        self.set_toast(QString::default());
    }

    pub(crate) fn spawn_op<F>(
        self: Pin<&mut Self>,
        op: F,
        success: Option<&'static str>,
        reload: bool,
        lock_key: PathBuf,
    ) where
        F: FnOnce() -> Result<(), FsError> + Send + 'static,
    {
        self.spawn_op_with(
            move || op().map(|()| None),
            success,
            reload,
            false,
            false,
            lock_key,
        );
    }

    /// An operation that also changes what the Trash place should show.
    pub(crate) fn spawn_trash_op<F>(
        self: Pin<&mut Self>,
        op: F,
        success: Option<&'static str>,
        lock_key: PathBuf,
    ) where
        F: FnOnce() -> Result<(), FsError> + Send + 'static,
    {
        self.spawn_op_with(
            move || op().map(|()| None),
            success,
            true,
            true,
            false,
            lock_key,
        );
    }

    /// Launch/hand off to an external program. Marks `opening` (busy
    /// cursor) until a window from the launch appears, the process
    /// tree exits, or a timeout passes (see `wait_for_window`); on
    /// compositors we cannot query, until the spawn returns. `op`
    /// returns the spawned PID when it has one (`None` for `xdg-open`
    /// hand-offs, tracked by new-window/title-change instead).
    pub(crate) fn spawn_open_op<F>(self: Pin<&mut Self>, op: F, lock_key: PathBuf)
    where
        F: FnOnce() -> Result<Option<u32>, FsError> + Send + 'static,
    {
        self.spawn_op_with(op, None, false, false, true, lock_key);
    }

    fn spawn_op_with<F>(
        mut self: Pin<&mut Self>,
        op: F,
        success: Option<&'static str>,
        reload: bool,
        trash: bool,
        opening: bool,
        lock_key: PathBuf,
    ) where
        F: FnOnce() -> Result<Option<u32>, FsError> + Send + 'static,
    {
        if opening {
            self.as_mut().rust_mut().pending_openings += 1;
            self.as_mut().set_opening(true);
        }
        let thread = self.as_ref().qt_thread();
        let op_generation = self.as_mut().rust_mut().op_generation.clone();
        let seq = op_generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let started = Instant::now();
        let lock = stripe_lock(&lock_key);
        std::thread::spawn(move || {
            // Snapshot windows immediately before the spawn (still under
            // the lock, so the gap stays minimal), run the operation,
            // then release the lock before waiting for the window —
            // file operations must not queue behind a slow-starting app.
            let (before, result) = {
                let _guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                let before = if opening { hyprland_windows() } else { None };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(op))
                    .unwrap_or_else(|_| Err(FsError::message("The operation failed unexpectedly")));
                (before, result)
            };
            match (&before, &result) {
                (Some(before), Ok(pid)) if opening => wait_for_window(before, *pid),
                _ => {}
            }
            if !opening {
                // Long file operations notify on completion even when a
                // newer operation superseded the in-app toast.
                let label = success.unwrap_or("Operation");
                let body = match &result {
                    Ok(_) => label.to_string(),
                    Err(error) => format!("{label} failed: {error}"),
                };
                crate::shared::notify_if_long(started, &body);
            }
            let _ = thread.queue(move |mut object| {
                if opening {
                    // Decrement even for superseded launches: the count
                    // tracks launches in flight, not the latest operation.
                    let pending = {
                        let mut rust = object.as_mut().rust_mut();
                        rust.pending_openings = rust.pending_openings.saturating_sub(1);
                        rust.pending_openings
                    };
                    object.as_mut().set_opening(pending > 0);
                    if pending == 0 {
                        // Watcher reloads deferred during the launch:
                        // run one catch-up pass now that it is over.
                        let deferred = {
                            let mut rust = object.as_mut().rust_mut();
                            let deferred = rust.watcher_deferred;
                            rust.watcher_deferred = false;
                            deferred
                        };
                        if deferred {
                            object.as_mut().quiet_reload();
                        }
                    }
                }
                if op_generation.load(std::sync::atomic::Ordering::SeqCst) != seq {
                    return; // a newer operation owns feedback/reload now
                }
                match result {
                    Ok(_) => {
                        if let Some(message) = success {
                            object
                                .as_mut()
                                .notify(QString::from(message), QString::from("info"));
                        }
                        if reload {
                            object.as_mut().reload();
                            object.as_mut().recount_folders();
                        }
                        if trash {
                            object.as_mut().trash_changed();
                        }
                    }
                    Err(error) => object
                        .as_mut()
                        .notify(QString::from(error.to_string()), QString::from("error")),
                }
            });
        });
    }
}

/// One toplevel as reported by Hyprland's IPC (`j/clients`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct WinSnap {
    address: String,
    pid: u32,
    title: String,
}

/// Current toplevels via the Hyprland IPC socket, or `None` when not
/// running under Hyprland (or the query fails). Callers fall back to
/// spawn-return timing there.
fn hyprland_windows() -> Option<Vec<WinSnap>> {
    let signature = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let runtime = std::env::var("XDG_RUNTIME_DIR").ok()?;
    let path = PathBuf::from(runtime)
        .join("hypr")
        .join(signature)
        .join(".socket.sock");
    let mut stream = UnixStream::connect(path).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_millis(500)))
        .ok()?;
    stream.write_all(b"j/clients").ok()?;
    let mut buf = String::new();
    let mut chunk = [0u8; 65536];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.push_str(&String::from_utf8_lossy(&chunk[..n])),
            Err(_) => break,
        }
    }
    if buf.trim().is_empty() {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(&buf).ok()?;
    let items = value.as_array()?;
    let mut windows = Vec::new();
    for item in items {
        let (Some(address), Some(pid), Some(title)) = (
            item.get("address").and_then(|v| v.as_str()),
            item.get("pid").and_then(|v| v.as_u64()),
            item.get("title").and_then(|v| v.as_str()),
        ) else {
            continue;
        };
        windows.push(WinSnap {
            address: address.to_string(),
            pid: pid as u32,
            title: title.to_string(),
        });
    }
    Some(windows)
}

/// Did a window start since the snapshot? A new toplevel address, or an
/// existing window whose title changed — the latter is how
/// single-instance viewers (PDF readers, browsers) show a file they
/// opened in the window they already had.
fn window_started(before: &[WinSnap], now: &[WinSnap]) -> bool {
    now.iter()
        .any(|w| match before.iter().find(|b| b.address == w.address) {
            None => true,
            Some(b) => b.title != w.title,
        })
}

/// `root` plus every descendant in a pid→ppid map, including anything
/// already in `seed` (processes reparented mid-launch, e.g. Wine's
/// preloader forks, stay tracked once seen).
fn descendants_in_map(root: u32, seed: &HashSet<u32>, ppid: &HashMap<u32, u32>) -> HashSet<u32> {
    let mut result: HashSet<u32> = seed.iter().copied().collect();
    result.insert(root);
    loop {
        let mut grew = false;
        for (pid, parent) in ppid {
            if result.contains(parent) && result.insert(*pid) {
                grew = true;
            }
        }
        if !grew {
            return result;
        }
    }
}

fn descendant_pids(root: u32, seed: &HashSet<u32>) -> HashSet<u32> {
    let mut ppid: HashMap<u32, u32> = HashMap::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
                continue;
            };
            // comm is parenthesized and may contain spaces/parens; the
            // fields after the final ')' are state, ppid, …
            let Some((_, rest)) = stat.rsplit_once(')') else {
                continue;
            };
            let mut fields = rest.split_whitespace();
            let _state = fields.next();
            if let Some(parent) = fields.next().and_then(|s| s.parse().ok()) {
                ppid.insert(pid, parent);
            }
        }
    }
    descendants_in_map(root, seed, &ppid)
}

/// Wait until the launched program shows a window, its process tree
/// exits, or a timeout passes. Direct launches (PID known) get longer
/// to start (Wine prefix work, games); `xdg-open` hand-offs are capped
/// sooner because existing-window reuse there may never produce a new
/// toplevel — title changes usually reveal it quickly, and the timeout
/// is the backstop.
fn wait_for_window(before: &[WinSnap], pid: Option<u32>) {
    let timeout = if pid.is_some() {
        Duration::from_secs(20)
    } else {
        Duration::from_secs(10)
    };
    let deadline = Instant::now() + timeout;
    let mut seen: HashSet<u32> = pid.into_iter().collect();
    loop {
        if Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(Duration::from_millis(120));
        let Some(now) = hyprland_windows() else {
            return;
        };
        if window_started(before, &now) {
            return;
        }
        if let Some(root) = pid {
            seen.extend(descendant_pids(root, &seen));
            if now.iter().any(|w| seen.contains(&w.pid)) {
                return;
            }
            if !seen
                .iter()
                .any(|p| Path::new(&format!("/proc/{p}")).exists())
            {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(address: &str, pid: u32, title: &str) -> WinSnap {
        WinSnap {
            address: address.to_string(),
            pid,
            title: title.to_string(),
        }
    }

    #[test]
    fn new_window_or_title_change_means_started() {
        let before = vec![win("0x1", 10, "Term"), win("0x2", 20, "Doc")];
        // Nothing changed.
        assert!(!window_started(&before, &before));
        // New toplevel.
        let mut now = before.clone();
        now.push(win("0x3", 30, "New App"));
        assert!(window_started(&before, &now));
        // Existing window reused: title changed to the opened file.
        let now = vec![win("0x1", 10, "Term"), win("0x2", 20, "handbook.pdf")];
        assert!(window_started(&before, &now));
        // Unrelated same windows: no change.
        let now = vec![win("0x2", 20, "Doc"), win("0x1", 10, "Term")];
        assert!(!window_started(&before, &now));
    }

    #[test]
    fn descendants_follow_the_tree_and_seed() {
        // 100 (launcher) -> 101 (wine) -> 102 (app); 200 is unrelated.
        // 101 was already seen before its parent was reparented away.
        let ppid: HashMap<u32, u32> = [(101, 100), (102, 101), (200, 1)].into_iter().collect();
        let seed: HashSet<u32> = [101].into_iter().collect();
        let found = descendants_in_map(100, &seed, &ppid);
        assert!(found.contains(&100));
        assert!(found.contains(&101));
        assert!(found.contains(&102));
        assert!(!found.contains(&200));
    }
}
