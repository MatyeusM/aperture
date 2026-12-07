//! Debounced notifications for the directory currently shown in the browser,
//! and for the settings file when another process edits it.
//!
//! Watchers run on their own threads. Dropping the handle stops them, so a new
//! navigation replaces the old watcher without leaving threads behind.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

/// Watch one directory (non-recursively) and call `on_change` after changes
/// settle. Callbacks may arrive on the watcher thread; they must not touch UI
/// state directly.
pub struct FolderWatcher {
    stop: Sender<()>,
}

impl FolderWatcher {
    pub fn start(path: &Path, on_change: impl Fn() + Send + 'static) -> Result<Self, String> {
        let (event_tx, event_rx) = mpsc::channel::<()>();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();

        let mut watcher: RecommendedWatcher =
            notify::recommended_watcher(move |result: notify::Result<Event>| {
                if result.is_ok() {
                    let _ = event_tx.send(());
                }
            })
            .map_err(|error| error.to_string())?;
        watcher
            .watch(path, RecursiveMode::NonRecursive)
            .map_err(|error| error.to_string())?;

        std::thread::spawn(move || {
            let _watcher = watcher;
            loop {
                match stop_rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                if event_rx.try_recv().is_ok() {
                    while event_rx.try_recv().is_ok() {}
                    on_change();
                }
            }
        });

        Ok(Self { stop: stop_tx })
    }
}

impl Drop for FolderWatcher {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

/// Watch a single file. The parent directory is watched instead of the file
/// itself, because settings are saved by renaming a temporary file into place.
/// Events for unrelated siblings are filtered out.
pub struct FileWatcher {
    stop: Sender<()>,
}

impl FileWatcher {
    pub fn start(path: PathBuf, on_change: impl Fn() + Send + 'static) -> Result<Self, String> {
        let parent = path
            .parent()
            .ok_or_else(|| "settings path has no parent directory".to_string())?
            .to_path_buf();
        let (event_tx, event_rx) = mpsc::channel::<()>();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();

        let mut watcher: RecommendedWatcher =
            notify::recommended_watcher(move |result: notify::Result<Event>| {
                if let Ok(event) = result
                    && event.paths.iter().any(|event_path| event_path == &path)
                {
                    let _ = event_tx.send(());
                }
            })
            .map_err(|error| error.to_string())?;
        watcher
            .watch(&parent, RecursiveMode::NonRecursive)
            .map_err(|error| error.to_string())?;

        std::thread::spawn(move || {
            let _watcher = watcher;
            loop {
                match stop_rx.recv_timeout(Duration::from_millis(80)) {
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                if event_rx.try_recv().is_ok() {
                    while event_rx.try_recv().is_ok() {}
                    on_change();
                }
            }
        });

        Ok(Self { stop: stop_tx })
    }
}

impl Drop for FileWatcher {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_stops_the_watcher() {
        let dir = tempfile::tempdir().unwrap();
        let watcher = FolderWatcher::start(dir.path(), || {}).unwrap();
        drop(watcher);
        std::thread::sleep(Duration::from_millis(10));
    }
}
