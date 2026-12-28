//! Mutating operations, menu-action execution, and inline-edit commit.

use std::path::PathBuf;

use eframe::egui::Context;

use crate::state::{ConfirmAction, Dialog, EditKind, InlineEdit, MenuAction, Toast};
use crate::worker::{self};

use super::ApertureApp;

impl ApertureApp {
    pub fn spawn_op<F>(&mut self, label: &str, refresh: bool, work: F)
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        let id = self.register_op(label, None, false, None);
        worker::spawn_op(self.task_tx.clone(), id, refresh, work);
    }

    /// Register a running operation chip; returns its id, carried
    /// by the completion event that retires it.
    pub(crate) fn register_op(
        &mut self,
        label: &str,
        dest: Option<PathBuf>,
        cancellable: bool,
        job: Option<std::sync::Arc<aperture_core::ops::Job>>,
    ) -> u64 {
        self.next_op_id += 1;
        let id = self.next_op_id;
        self.ops.push(crate::state::ActiveOp {
            id,
            label: label.to_owned(),
            dest,
            job,
            cancellable,
            origin: self.listing.path.clone(),
            cut_version: None,
        });
        id
    }

    pub(crate) fn remove_op(&mut self, id: u64) {
        self.ops.retain(|op| op.id != id);
    }

    pub fn trash_selection(&mut self) {
        let paths = self.visible_selected_paths();
        if paths.is_empty() {
            return;
        }
        self.selection.paths.clear();
        self.spawn_op("Moving to trash…", true, move || {
            aperture_core::ops::trash(&paths)
                .map(|_| "Moved to trash".to_string())
                .map_err(|e| e.to_string())
        });
    }

    pub fn restore_selection(&mut self) {
        let paths = self.visible_selected_paths();
        if paths.is_empty() {
            return;
        }
        self.selection.paths.clear();
        self.spawn_op("Restoring…", true, move || {
            aperture_core::ops::restore_from_trash(&paths)
                .map(|_| "Restored".to_string())
                .map_err(|e| e.to_string())
        });
    }

    pub fn execute_menu_action(&mut self, action: MenuAction, ctx: &Context) {
        match action {
            MenuAction::None => {}
            MenuAction::Navigate(path) => {
                if let Some(place_id) = self
                    .places
                    .iter()
                    .find(|p| p.path == path)
                    .map(|p| p.id.clone())
                {
                    self.settings.record_place_use(&place_id);
                    self.persist_settings();
                    self.refresh_places();
                }
                self.navigate(path);
            }
            MenuAction::CopyPath(path) => {
                ctx.copy_text(path.display().to_string());
                self.toast = Some(Toast::show("Path copied", false));
            }
            MenuAction::OpenTerminal(path) => {
                self.begin_opening(path.clone());
                let tx = self.task_tx.clone();
                let id = self.register_op("Opening…", None, false, None);
                worker::spawn_op(tx, id, false, move || {
                    aperture_core::ops::open_terminal(&path)
                        .map(|_| String::new())
                        .map_err(|e| e.to_string())
                });
            }
            MenuAction::OpenNewWindow(path) => {
                self.begin_opening(path.clone());
                let tx = self.task_tx.clone();
                let id = self.register_op("Opening…", None, false, None);
                worker::spawn_op(tx, id, false, move || {
                    aperture_core::ops::open_in_new_instance(&path)
                        .map(|_| String::new())
                        .map_err(|e| e.to_string())
                });
            }
            MenuAction::SortBy(key) => {
                let asc = self.settings.sort_ascending;
                self.set_sort(key, asc);
            }
            MenuAction::ToggleSortOrder => {
                let key = self.settings.sort_key;
                let asc = !self.settings.sort_ascending;
                self.set_sort(key, asc);
            }
            MenuAction::SetTheme(mode) => self.set_theme_mode(mode),
            MenuAction::SetIconSize(size) => {
                self.settings.icon_size = size;
                self.persist_settings();
            }
            MenuAction::ToggleHidden => self.toggle_hidden(),
            MenuAction::ToggleSidebar => {
                self.settings.sidebar_visible = !self.settings.sidebar_visible;
                self.persist_settings();
                let target = if self.settings.sidebar_visible {
                    self.tokens.sidebar_width
                } else {
                    0.0
                };
                self.sidebar_px
                    .set_target(target, self.tokens.duration(self.tokens.slow_ms));
            }
            MenuAction::OpenRow(path) => {
                if let Some(vi) = self
                    .visible
                    .iter()
                    .position(|&i| self.listing.path_at(i) == path)
                {
                    self.open_row(vi);
                }
            }
            MenuAction::ExtractHere(path) => {
                self.spawn_op("Extracting…", true, move || {
                    let dest = aperture_core::archive::default_extract_dir(&path);
                    aperture_core::archive::extract(&path, &dest, None)
                        .map(|report| report.summary())
                        .map_err(|e| e.to_string())
                });
            }
            MenuAction::CopySelection(cut) => self.copy_selection(cut, ctx),
            MenuAction::TrashSelection => self.trash_selection(),
            MenuAction::RestoreSelection => self.restore_selection(),
            MenuAction::DeletePermanentSelection => {
                let paths = self.visible_selected_paths();
                if !paths.is_empty() {
                    self.dialog = Some(Dialog::Confirm {
                        title: "Delete permanently".into(),
                        message: format!(
                            "Delete {} item(s) permanently? This cannot be undone.",
                            paths.len()
                        ),
                        confirm_label: "Delete permanently".into(),
                        danger: true,
                        action: ConfirmAction::DeletePermanent(paths),
                    });
                }
            }
            MenuAction::RenameRow(path) => {
                self.edit = Some(InlineEdit {
                    kind: EditKind::Rename(path.clone()),
                    text: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    focus_requested: true,
                });
            }
            MenuAction::CreateArchiveRow(path) => self.create_archive(vec![path]),
            MenuAction::CreateArchiveSelection => {
                let paths = self.visible_selected_paths();
                if !paths.is_empty() {
                    self.create_archive(paths);
                }
            }
            MenuAction::NewFolder => {
                self.edit = Some(InlineEdit {
                    kind: EditKind::NewFolder,
                    text: String::new(),
                    focus_requested: true,
                });
            }
            MenuAction::NewFile => {
                self.edit = Some(InlineEdit {
                    kind: EditKind::NewFile,
                    text: String::new(),
                    focus_requested: true,
                });
            }
            MenuAction::ShowProperties(path) => {
                self.dialog = Some(Dialog::Properties { path });
            }
            MenuAction::ShowShortcuts => {
                self.dialog = Some(Dialog::Shortcuts);
            }
            MenuAction::RestoreAllTrash => {
                self.spawn_op("Restoring…", true, move || {
                    aperture_core::ops::restore_all_trashed()
                        .map(|_| "Trash restored".to_string())
                        .map_err(|e| e.to_string())
                });
            }
            MenuAction::EmptyTrash => {
                self.dialog = Some(Dialog::Confirm {
                    title: "Empty trash".into(),
                    message: "Empty the trash permanently? This cannot be undone.".into(),
                    confirm_label: "Empty trash".into(),
                    danger: true,
                    action: ConfirmAction::EmptyTrash,
                });
            }
            MenuAction::Paste => self.paste(),
            MenuAction::SelectAll => self.select_all(),
            MenuAction::ClearSelection => self.clear_selection(),
        }
    }

    fn create_archive(&mut self, sources: Vec<PathBuf>) {
        self.spawn_op("Creating archive…", true, move || {
            aperture_core::ops::create_archive(&sources)
                .map(|path| format!("Created {}", path.display()))
                .map_err(|e| e.to_string())
        });
    }

    pub fn commit_edit(&mut self) {
        let Some(edit) = self.edit.take() else {
            return;
        };
        let name = edit.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        match edit.kind {
            EditKind::Rename(path) => {
                self.spawn_op("Renaming…", true, move || {
                    aperture_core::ops::rename(&path, &name)
                        .map(|p| format!("Renamed to {}", p.display()))
                        .map_err(|e| e.to_string())
                });
            }
            EditKind::NewFolder => {
                let parent = self.listing.path.clone();
                self.spawn_op("Creating folder…", true, move || {
                    aperture_core::ops::create_folder(&parent, &name)
                        .map(|p| format!("Created {}", p.display()))
                        .map_err(|e| e.to_string())
                });
            }
            EditKind::NewFile => {
                let parent = self.listing.path.clone();
                self.spawn_op("Creating file…", true, move || {
                    aperture_core::ops::create_file_named(&parent, &name)
                        .map(|p| format!("Created {}", p.display()))
                        .map_err(|e| e.to_string())
                });
            }
        }
    }

    pub(crate) fn on_op_done(
        &mut self,
        id: u64,
        outcome: worker::Outcome,
        refresh: bool,
        moved: Vec<PathBuf>,
    ) {
        let Some(index) = self.ops.iter().position(|op| op.id == id) else {
            return;
        };
        let op = self.ops.remove(index);
        if op.cut_version == Some(self.clipboard_version) {
            let moved: std::collections::HashSet<_> = moved.into_iter().collect();
            self.clipboard.retain(|p| !moved.contains(p));
            self.clipboard_cut = !self.clipboard.is_empty();
        }
        if refresh {
            self.probe_places();
            for probe in &self.sidebar_probes {
                let _ = probe.try_send(());
            }
            if op.origin == self.listing.path || op.dest.as_ref() == Some(&self.listing.path) {
                self.refresh_pending = true;
            }
        }
        match outcome {
            worker::Outcome::Done(msg) if !msg.is_empty() => {
                self.toast = Some(Toast::show(msg, false))
            }
            worker::Outcome::Done(_) => {}
            worker::Outcome::Cancelled(message) => self.toast = Some(Toast::show(message, false)),
            worker::Outcome::Failed(msg) => self.toast = Some(Toast::show(msg, true)),
        }
    }
}
