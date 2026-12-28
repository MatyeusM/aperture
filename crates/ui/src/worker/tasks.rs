//! Folder recounts, launch tracking, filesystem watchers and operations.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc::Sender};

use super::{Outcome, TaskEvent, WatcherSlot};

/// Bounded folder-count pass for a completed listing. Runs entirely
/// on the worker (`read_dir` only, no per-child stat).
pub fn spawn_recount(
    tx: Sender<TaskEvent>,
    generation: u64,
    folders: Vec<(usize, PathBuf)>,
    show_hidden: bool,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
) {
    // A slow mount must not hold back the counts of unrelated siblings.
    let workers = folders.len().min(4);
    let work = Arc::new(std::sync::Mutex::new(folders.into_iter()));
    for _ in 0..workers {
        let (tx, work, cancelled) = (tx.clone(), work.clone(), cancelled.clone());
        std::thread::spawn(move || {
            let mut counts = Vec::new();
            while !cancelled.load(Ordering::Relaxed) {
                let next = work.lock().expect("folder count queue").next();
                let Some((index, path)) = next else {
                    break;
                };
                let count = aperture_core::listing::item_count_bounded(
                    &path,
                    show_hidden,
                    &|| cancelled.load(Ordering::Relaxed),
                    4096,
                );
                if count >= 0 {
                    counts.push((index, count));
                    if counts.len() == 32
                        && tx
                            .send(TaskEvent::ItemCounts {
                                generation,
                                counts: std::mem::take(&mut counts),
                            })
                            .is_err()
                    {
                        return;
                    }
                }
            }
            if !counts.is_empty() && !cancelled.load(Ordering::Relaxed) {
                let _ = tx.send(TaskEvent::ItemCounts { generation, counts });
            }
        });
    }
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
            let _ = tx.send(TaskEvent::WatchChanged(generation));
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

/// Run a mutating core operation off-thread and report its result,
/// tagged with the UI-registered op `id` so concurrent operations
/// each retire their own status chip.
pub fn spawn_op<F>(tx: Sender<TaskEvent>, id: u64, refresh: bool, work: F)
where
    F: FnOnce() -> Result<String, String> + Send + 'static,
{
    std::thread::spawn(move || {
        let result = work();
        let _ = tx.send(TaskEvent::OpDone {
            id,
            outcome: result.into(),
            moved: Vec::new(),
            refresh,
        });
    });
}

/// Run a paste transfer (copy or move) off-thread with progress
/// and cancellation through the shared `Job` atomics (the UI
/// reads them directly for its chip; no progress events needed).
/// Copies preflight free space against the measured total and
/// refuse to start when the destination cannot hold them.
pub fn spawn_transfer(
    tx: Sender<TaskEvent>,
    id: u64,
    sources: Vec<PathBuf>,
    dest: PathBuf,
    cut: bool,
    job: std::sync::Arc<aperture_core::ops::Job>,
) {
    std::thread::spawn(move || {
        let totals = aperture_core::ops::plan_transfer(&sources, cut, &job);
        let mut moved = Vec::new();
        let result = (|| -> Result<_, aperture_core::FsError> {
            if job.is_cancelled() {
                return Err(aperture_core::FsError::Cancelled);
            }
            if !cut
                && let Some(free) = aperture_core::ops::available_space(&dest)
                && totals.1 > free
            {
                let needed =
                    aperture_core::ops::required_copy_space(&sources, &dest, totals.1, &job)?;
                if needed > free {
                    return Err(aperture_core::FsError::message(format!(
                        "Not enough free space in {}: {} needed, {} free",
                        dest.display(),
                        crate::state::format_size(needed),
                        crate::state::format_size(free)
                    )));
                }
            }
            aperture_core::ops::transfer_reporting(&sources, &dest, cut, &job, totals, |source| {
                if cut {
                    moved.push(source.to_owned());
                }
            })
        })();
        let skipped = job.skipped.load(Ordering::Relaxed);
        let outcome = match result {
            Ok(created) if skipped > 0 => Outcome::Done(format!(
                "{} copied · {skipped} identical skipped",
                created.len()
            )),
            Ok(created) => Outcome::Done(format!("{} item(s) ready", created.len())),
            Err(aperture_core::FsError::Cancelled) => Outcome::Cancelled(if cut {
                "Move cancelled. Originals restored."
            } else {
                "Copy cancelled"
            }),
            Err(error) => Outcome::Failed(error.to_string()),
        };
        let _ = tx.send(TaskEvent::OpDone {
            id,
            outcome,
            moved,
            refresh: true,
        });
    });
}

/// Extract one archive entry and report it back classified
/// (`is_image` decided here, off the UI thread), so the UI can
/// open images in the internal viewer instead of externally.
pub fn spawn_archive_open(tx: Sender<TaskEvent>, id: u64, archive: PathBuf, entry_path: String) {
    std::thread::spawn(move || {
        let event = match aperture_core::archive::extract_temporary(&archive, &entry_path, None) {
            Ok(path) => {
                let is_image = aperture_core::entry::FileEntry::from_path(&path)
                    .map(|entry| entry.is_image())
                    .unwrap_or(false);
                TaskEvent::ArchiveOpened {
                    id,
                    archive,
                    entry_path,
                    path,
                    is_image,
                }
            }
            Err(error) => TaskEvent::ArchiveOpenFailed {
                id,
                error: error.to_string(),
            },
        };
        let _ = tx.send(event);
    });
}
