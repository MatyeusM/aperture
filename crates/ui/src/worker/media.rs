//! Image decode, hover-preview still/video streams, and archive
//! listing loads.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use super::TaskEvent;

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
/// or the pipe closes; ffmpeg is then killed and reaped, by the
/// reader thread or by a watchdog thread if the reader is blocked
/// mid-frame. ffprobe supplies the aspect so frames are not
/// letterboxed to a square.
pub fn spawn_preview_video(
    tx: Sender<TaskEvent>,
    path: PathBuf,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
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
        // Watchdog: the reader loop checks `cancel` between frames,
        // but a stalled ffmpeg would leave it blocked in read_exact
        // forever and the kill below unreachable. The watchdog
        // kills the child as soon as cancel is set (which also
        // unblocks the reader with EOF); it exits by itself when
        // the child ends on its own. The reader reaps via wait().
        let shared = Arc::new(Mutex::new(child));
        let watchdog_child = Arc::clone(&shared);
        let watchdog_cancel = Arc::clone(&cancel);
        std::thread::spawn(move || {
            while !watchdog_cancel.load(Ordering::Relaxed) {
                let ended = watchdog_child
                    .lock()
                    .ok()
                    .and_then(|mut child| child.try_wait().ok().flatten())
                    .is_some();
                if ended {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if let Ok(mut child) = watchdog_child.lock() {
                let _ = child.kill();
            }
        });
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
        if let Ok(mut child) = shared.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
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

/// Copy one archive entry out for the clipboard (Ctrl+C in an
/// archive tab): extract it via the archive cache, then copy the
/// cached result into a dedicated staging directory so the
/// clipboard holds ordinary on-disk paths the normal browser
/// paste can consume — from any folder, after the archive tab is
/// gone, and immune to archive-cache eviction. The staging dir
/// is replaced wholesale on each copy. Blocking; worker thread.
pub fn spawn_archive_copy(tx: Sender<TaskEvent>, id: u64, archive: PathBuf, entry_path: String) {
    std::thread::spawn(move || {
        let result = archive_entry_to_clipboard(&archive, &entry_path);
        let _ = tx.send(match result {
            Ok(paths) => TaskEvent::ArchiveCopied { id, paths },
            Err(error) => TaskEvent::ArchiveCopyFailed { id, error },
        });
    });
}

fn archive_entry_to_clipboard(archive: &Path, entry_path: &str) -> Result<Vec<PathBuf>, String> {
    let cached = aperture_core::archive::extract_temporary(archive, entry_path, None)
        .map_err(|e| e.to_string())?;
    let staging = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("aperture/archive-clipboard");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    aperture_core::ops::transfer(&[cached], &staging, false).map_err(|e| e.to_string())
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
