//! File operations invoked by the browser toolbar and context menus.

use core::pin::Pin;
use std::path::PathBuf;
use std::sync::Arc;

use aperture_core::error::FsError;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};

use crate::app::qobject::AppController;
use crate::app_props::properties_text;
use crate::shared::{copy_uri_list, set_clipboard_bytes, to_paths};

/// Serializes mutating file operations so rapid successive actions
/// (rename-then-trash, paste-then-paste) execute in issue order instead
/// of racing on independent threads. Completions are additionally
/// sequenced by `op_generation`; this lock orders the work itself.
static FILE_OP_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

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
        std::thread::spawn(move || {
            let _guard = FILE_OP_LOCK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                aperture_core::ops::transfer_with(&sources, &destination, cut, &job)
            }))
            .unwrap_or_else(|_| Err(FsError::message("The operation failed unexpectedly")));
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
        self.spawn_op(
            move || aperture_core::ops::create_folder(&parent, &name).map(|_| ()),
            Some("Folder created"),
            true,
        );
    }

    pub fn rename_path(self: Pin<&mut Self>, path: QString, new_name: QString) {
        let path = PathBuf::from(path.to_string());
        let new_name = new_name.to_string();
        self.spawn_op(
            move || aperture_core::ops::rename(&path, &new_name).map(|_| ()),
            Some("Renamed"),
            true,
        );
    }

    pub fn trash_paths(self: Pin<&mut Self>, paths: &QStringList) {
        let paths = to_paths(paths);
        if paths.is_empty() {
            return;
        }
        self.spawn_trash_op(
            move || aperture_core::ops::trash(&paths),
            Some("Moved to trash"),
        );
    }

    pub fn delete_paths(self: Pin<&mut Self>, paths: &QStringList) {
        let paths = to_paths(paths);
        if paths.is_empty() {
            return;
        }
        self.spawn_trash_op(
            move || aperture_core::ops::delete_permanent(&paths),
            Some("Deleted"),
        );
    }

    pub fn empty_trash(self: Pin<&mut Self>) {
        self.spawn_trash_op(aperture_core::ops::empty_trash, Some("Trash emptied"));
    }

    pub fn restore_trash_paths(self: Pin<&mut Self>, paths: &QStringList) {
        let paths = to_paths(paths);
        if paths.is_empty() {
            return;
        }
        self.spawn_trash_op(
            move || aperture_core::ops::restore_from_trash(&paths),
            Some("Restored"),
        );
    }

    pub fn restore_all_trash(self: Pin<&mut Self>) {
        self.spawn_trash_op(
            aperture_core::ops::restore_all_trashed,
            Some("Trash restored"),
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
        self.spawn_op(move || aperture_core::ops::open_terminal(&dir), None, false);
    }

    pub fn open_external(self: Pin<&mut Self>, path: QString) {
        let path = PathBuf::from(path.to_string());
        self.spawn_op(
            move || aperture_core::ops::open_external(&path),
            None,
            false,
        );
    }

    pub fn open_in_new_instance(self: Pin<&mut Self>, path: QString) {
        let path = PathBuf::from(path.to_string());
        self.spawn_op(
            move || aperture_core::ops::open_in_new_instance(&path),
            None,
            false,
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
    ) where
        F: FnOnce() -> Result<(), FsError> + Send + 'static,
    {
        self.spawn_op_with(op, success, reload, false);
    }

    /// An operation that also changes what the Trash place should show.
    pub(crate) fn spawn_trash_op<F>(self: Pin<&mut Self>, op: F, success: Option<&'static str>)
    where
        F: FnOnce() -> Result<(), FsError> + Send + 'static,
    {
        self.spawn_op_with(op, success, true, true);
    }

    fn spawn_op_with<F>(
        mut self: Pin<&mut Self>,
        op: F,
        success: Option<&'static str>,
        reload: bool,
        trash: bool,
    ) where
        F: FnOnce() -> Result<(), FsError> + Send + 'static,
    {
        let thread = self.as_ref().qt_thread();
        let op_generation = self.as_mut().rust_mut().op_generation.clone();
        let seq = op_generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        std::thread::spawn(move || {
            let _guard = FILE_OP_LOCK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(op))
                .unwrap_or_else(|_| Err(FsError::message("The operation failed unexpectedly")));
            let _ = thread.queue(move |mut object| {
                if op_generation.load(std::sync::atomic::Ordering::SeqCst) != seq {
                    return; // a newer operation owns feedback/reload now
                }
                match result {
                    Ok(()) => {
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
