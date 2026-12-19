//! Classify/recount/open-watcher/device/trash polls and generic
//! off-thread operations.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc::Sender};

use super::{TaskEvent, WatcherSlot};

pub fn spawn_classify(tx: Sender<TaskEvent>, path: PathBuf) {
    std::thread::spawn(move || {
        let classified = aperture_core::entry::FileEntry::from_path(&path).map(|entry| {
            (
                entry.is_dir,
                entry.is_image(),
                entry.is_archive(),
                entry.kind == aperture_core::entry::FileKind::Executable,
                entry.kind == aperture_core::entry::FileKind::Desktop,
            )
        });
        let (is_dir, is_image, is_archive, is_executable, is_desktop) =
            classified.unwrap_or((false, false, false, false, false));
        let _ = tx.send(TaskEvent::Classified {
            path,
            is_dir,
            is_image,
            is_archive,
            is_executable,
            is_desktop,
        });
    });
}

/// Bounded folder-count pass for a completed listing. Runs entirely
/// on the worker (`read_dir` only, no per-child stat).
pub fn spawn_recount(
    tx: Sender<TaskEvent>,
    generation: u64,
    folders: Vec<(usize, PathBuf)>,
    show_hidden: bool,
) {
    std::thread::spawn(move || {
        let mut counts = Vec::with_capacity(folders.len());
        for (index, path) in &folders {
            let count =
                aperture_core::listing::item_count_bounded(path, show_hidden, &|| false, 4096);
            if count >= 0 {
                counts.push((*index, count));
            }
        }
        let _ = tx.send(TaskEvent::ItemCounts { generation, counts });
    });
}

/// Create the folder watcher for `path` and install it into the
/// shared slot, but only if `generation` is still the current
/// watcher generation (rapid navigation supersedes slow starts;
/// a superseded watcher drops here, stopping its thread).
/// Registration resolves the path in the kernel
/// (`inotify_add_watch`) and can block for seconds on a sleeping
/// drive, so this must never run on the UI thread — at startup it
/// delayed the very first paint until the drive answered.
pub fn spawn_folder_watcher(
    tx: Sender<TaskEvent>,
    slot: WatcherSlot,
    generation_counter: Arc<AtomicU64>,
    generation: u64,
    path: PathBuf,
) {
    std::thread::spawn(move || {
        let watcher = aperture_core::watch::FolderWatcher::start(&path, move |_batch| {
            let _ = tx.send(TaskEvent::WatchChanged);
        })
        .ok();
        if generation_counter.load(Ordering::SeqCst) == generation
            && let Ok(mut slot) = slot.lock()
            && generation_counter.load(Ordering::SeqCst) == generation
        {
            *slot = watcher;
        }
    });
}

/// Poll the compositor's window list until a new window appears
/// (Hyprland `clients -j`), then report `WindowOpened`. On
/// compositors without that IPC this simply times out after ~4 s.
/// Runs entirely on the worker thread.
pub fn spawn_open_watcher(tx: Sender<TaskEvent>, path: PathBuf) {
    std::thread::spawn(move || {
        let baseline = window_pids();
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let now = window_pids();
            if now.difference(&baseline).next().is_some() {
                break;
            }
        }
        let _ = tx.send(TaskEvent::WindowOpened { path });
    });
}

fn window_pids() -> std::collections::HashSet<i32> {
    let mut pids = std::collections::HashSet::new();
    let Ok(output) = std::process::Command::new("hyprctl")
        .args(["clients", "-j"])
        .output()
    else {
        return pids;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    for part in text.split("\"pid\":").skip(1) {
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(pid) = digits.parse::<i32>() {
            pids.insert(pid);
        }
    }
    pids
}

pub fn spawn_devices(tx: Sender<TaskEvent>) {
    std::thread::spawn(move || {
        let _ = tx.send(TaskEvent::Devices(aperture_core::devices::devices()));
    });
}

pub fn spawn_trash_empty(tx: Sender<TaskEvent>) {
    std::thread::spawn(move || {
        let _ = tx.send(TaskEvent::TrashEmpty(aperture_core::ops::trash_is_empty()));
    });
}

/// Run a mutating core operation off-thread and report its result.
pub fn spawn_op<F>(tx: Sender<TaskEvent>, label: &str, refresh: bool, work: F)
where
    F: FnOnce() -> Result<String, String> + Send + 'static,
{
    let label = label.to_owned();
    std::thread::spawn(move || {
        let result = work();
        let _ = tx.send(TaskEvent::OpDone {
            label,
            result,
            refresh,
        });
    });
}
