//! Background work.
//!
//! Everything that can block — directory scans, file operations,
//! device enumeration, image decode, archive listing — runs on
//! `std::thread` workers and reports back over `mpsc` channels. The
//! UI thread only drains channels and paints; it never calls `fs`.
//!
//! Scan protocol: a worker streams `Batch` chunks as the OS returns
//! them (first paint does not wait for a slow volume), then sends one
//! `Final` with the sorted listing once the scan completes. Every
//! message carries the navigation generation; stale generations are
//! discarded by the UI, so rapid navigation never waits on a stuck
//! scan.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use aperture_core::archive::ArchiveInfo;
use aperture_core::listing::{DirectoryListing, DirectoryScanner, ListingOptions};
use aperture_core::{Device, ListingEntry};

#[derive(Debug)]
pub enum ScanEvent {
    Batch {
        generation: u64,
        entries: Vec<ListingEntry>,
        names: Vec<u8>,
        hidden_count: usize,
        total_size: u64,
        done: bool,
    },
    Final {
        generation: u64,
        listing: DirectoryListing,
    },
    Error {
        generation: u64,
        message: String,
    },
    /// The navigation target is a file, not a folder: the UI should
    /// open it instead of showing a listing error.
    File {
        generation: u64,
        path: PathBuf,
    },
}

#[derive(Debug)]
pub enum TaskEvent {
    Devices(Vec<Device>),
    TrashEmpty(bool),
    WatchChanged,
    ImageLoaded {
        path: PathBuf,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    ImageInfo {
        path: PathBuf,
        width: u32,
        height: u32,
    },
    ArchiveLoaded {
        path: PathBuf,
        info: Option<ArchiveInfo>,
        error: Option<String>,
    },
    /// Folder child counts for the completed listing (entry index →
    /// visible child count), from the bounded background pass.
    ItemCounts {
        generation: u64,
        counts: Vec<(usize, i32)>,
    },
    /// Classification of a path to open (from `FileEntry::from_path`
    /// on a worker): kind flags without touching the UI thread.
    Classified {
        path: PathBuf,
        is_dir: bool,
        is_image: bool,
        is_archive: bool,
        is_executable: bool,
        is_desktop: bool,
    },
    /// Hover-preview image decoded (downscaled).
    PreviewLoaded {
        path: PathBuf,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    /// One video preview frame (480 px wide, realtime ffmpeg stream).
    PreviewFrame {
        path: PathBuf,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    /// A new top-level window appeared after a launch (or the
    /// watcher timed out): the busy-cursor opening state for `path`
    /// can clear.
    WindowOpened {
        path: PathBuf,
    },
    /// A filesystem operation finished. `refresh` reloads the current
    /// folder quietly (the watcher would also catch most changes, but
    /// an explicit reload keeps the UI honest on slow volumes).
    OpDone {
        label: String,
        result: Result<String, String>,
        refresh: bool,
    },
}

pub fn spawn_scan(tx: Sender<ScanEvent>, generation: u64, path: PathBuf, options: ListingOptions) {
    std::thread::spawn(move || {
        if let Ok(metadata) = std::fs::metadata(&path)
            && !metadata.is_dir()
        {
            let _ = tx.send(ScanEvent::File { generation, path });
            return;
        }
        let mut scanner = match DirectoryScanner::open(&path, &options) {
            Ok(scanner) => scanner,
            Err(error) => {
                let _ = tx.send(ScanEvent::Error {
                    generation,
                    message: error.to_string(),
                });
                return;
            }
        };
        let mut entries: Vec<ListingEntry> = Vec::new();
        let mut names: Vec<u8> = Vec::new();
        loop {
            let batch = scanner.next_batch(256);
            let done = batch.done;
            let BatchClone {
                entries: batch_entries,
                names: batch_names,
                hidden_count,
                total_size,
                fingerprint,
                errors,
            } = BatchClone::from(batch);
            // Accumulate for the final sorted listing.
            let base = names.len() as u32;
            for entry in &batch_entries {
                let mut copied = *entry;
                copied.name_start += base;
                entries.push(copied);
            }
            names.extend_from_slice(&batch_names);
            send_batch(
                &tx,
                ScanEvent::Batch {
                    generation,
                    entries: batch_entries,
                    names: batch_names,
                    hidden_count,
                    total_size,
                    done,
                },
            );
            if done {
                aperture_core::sort::sort_entries(
                    &mut entries,
                    &names,
                    options.sort,
                    options.ascending,
                );
                let _ = tx.send(ScanEvent::Final {
                    generation,
                    listing: DirectoryListing {
                        path: path.clone(),
                        entries,
                        names,
                        hidden_count,
                        total_size,
                        fingerprint,
                    },
                });
                let _ = errors;
                return;
            }
        }
    });
}

fn send_batch(tx: &Sender<ScanEvent>, event: ScanEvent) {
    let _ = tx.send(event);
}

/// Local copy of a batch's fields so the accumulator and the UI each
/// get their own `names` arena without cloning twice.
struct BatchClone {
    entries: Vec<ListingEntry>,
    names: Vec<u8>,
    hidden_count: usize,
    total_size: u64,
    fingerprint: aperture_core::listing::ListingFingerprint,
    errors: usize,
}

impl From<aperture_core::listing::ListingBatch> for BatchClone {
    fn from(batch: aperture_core::listing::ListingBatch) -> Self {
        Self {
            entries: batch.entries,
            names: batch.names,
            hidden_count: batch.hidden_count,
            total_size: batch.total_size,
            fingerprint: batch.fingerprint,
            errors: batch.errors,
        }
    }
}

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

/// Decode an image for the viewer off-thread, downscaled to fit
/// 2048 px on the long side (the viewer can zoom past that, but a
/// 12k-pixel decode held in memory is not worth it for a spike).
pub fn spawn_image_load(tx: Sender<TaskEvent>, path: PathBuf) {
    std::thread::spawn(move || {
        let loaded = load_image_rgba(&path);
        if let Some((width, height, rgba)) = loaded {
            let _ = tx.send(TaskEvent::ImageLoaded {
                path,
                width,
                height,
                rgba,
            });
        }
    });
}

fn load_image_rgba(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    load_image_rgba_max(path, 2048)
}

fn load_image_rgba_max(path: &Path, max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    let image = image::ImageReader::open(path).ok()?.decode().ok()?;
    let image = if image.width().max(image.height()) > max_dim {
        image.thumbnail(max_dim, max_dim)
    } else {
        image
    };
    let rgba = image.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    Some((w, h, rgba.into_raw()))
}

/// Decode a downscaled still image for the hover preview.
pub fn spawn_preview_image(tx: Sender<TaskEvent>, path: PathBuf) {
    std::thread::spawn(move || {
        if let Some((width, height, rgba)) = load_image_rgba_max(&path, 640) {
            let _ = tx.send(TaskEvent::PreviewLoaded {
                path,
                width,
                height,
                rgba,
            });
        }
    });
}

/// Stream a looping video preview via ffmpeg (`-re` realtime input,
/// 15 fps, 480 px wide raw RGBA frames). Runs until `cancel` is set
/// or the pipe closes. ffprobe supplies the aspect so frames are
/// not letterboxed to a square.
pub fn spawn_preview_video(
    tx: Sender<TaskEvent>,
    path: PathBuf,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::sync::atomic::Ordering;
    std::thread::spawn(move || {
        let Some((out_w, out_h)) = probe_video_dims(&path) else {
            return;
        };
        let filter = format!("scale={out_w}:{out_h},fps=15");
        let mut child = match Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-re",
                "-stream_loop",
                "-1",
                "-i",
            ])
            .arg(&path)
            .args(["-vf", &filter, "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(_) => return,
        };
        let Some(mut stdout) = child.stdout.take() else {
            return;
        };
        let frame_size = (out_w * out_h * 4) as usize;
        let mut frame = vec![0u8; frame_size];
        while !cancel.load(Ordering::Relaxed) {
            match stdout.read_exact(&mut frame) {
                Ok(()) => {
                    let event = TaskEvent::PreviewFrame {
                        path: path.clone(),
                        width: out_w,
                        height: out_h,
                        rgba: frame.clone(),
                    };
                    if tx.send(event).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    });
}

/// Output size for preview frames: ≤480 px wide, aspect preserved,
/// even dimensions (rawvideo/ffmpeg scale requirement).
fn probe_video_dims(path: &Path) -> Option<(u32, u32)> {
    let output = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut parts = text.trim().split(',');
    let width: u32 = parts.next()?.trim().parse().ok()?;
    let height: u32 = parts.next()?.trim().parse().ok()?;
    if width == 0 || height == 0 {
        return None;
    }
    let out_w = width.min(480);
    let out_h = ((out_w as f64 * height as f64 / width as f64) / 2.0).round() * 2.0;
    Some((out_w, (out_h as u32).max(2)))
}

pub fn spawn_archive_load(tx: Sender<TaskEvent>, path: PathBuf) {
    spawn_archive_load_pw(tx, path, None);
}

pub fn spawn_archive_load_pw(tx: Sender<TaskEvent>, path: PathBuf, password: Option<String>) {
    std::thread::spawn(
        move || match aperture_core::archive::list(&path, password.as_deref()) {
            Ok(info) => {
                let _ = tx.send(TaskEvent::ArchiveLoaded {
                    path,
                    info: Some(info),
                    error: None,
                });
            }
            Err(error) => {
                let _ = tx.send(TaskEvent::ArchiveLoaded {
                    path,
                    info: None,
                    error: Some(error.to_string()),
                });
            }
        },
    );
}
