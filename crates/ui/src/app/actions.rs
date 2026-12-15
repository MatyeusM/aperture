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
        self.op_pending = Some(label.to_owned());
        worker::spawn_op(self.task_tx.clone(), label, refresh, work);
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
                worker::spawn_op(tx, "", false, move || {
                    aperture_core::ops::open_terminal(&path)
                        .map(|_| String::new())
                        .map_err(|e| e.to_string())
                });
            }
            MenuAction::OpenNewWindow(path) => {
                self.begin_opening(path.clone());
                let tx = self.task_tx.clone();
                worker::spawn_op(tx, "", false, move || {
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
            MenuAction::OpenRow(vi) => self.open_row(vi),
            MenuAction::ExtractHere(path) => {
                let tx = self.task_tx.clone();
                self.op_pending = Some("Extracting…".into());
                worker::spawn_op(tx, "Extracted", true, move || {
                    let dest = aperture_core::archive::default_extract_dir(&path);
                    aperture_core::archive::extract(&path, &dest, None)
                        .map(|report| report.summary())
                        .map_err(|e| e.to_string())
                });
                let _ = tx;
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
            MenuAction::RenameRow(vi) => {
                if let Some(path) = self.path_at_visible(vi) {
                    self.edit = Some(InlineEdit {
                        kind: EditKind::Rename(path.clone()),
                        text: path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        focus_requested: true,
                    });
                }
            }
            MenuAction::CreateArchiveRow(vi) => {
                if let Some(path) = self.path_at_visible(vi) {
                    self.create_archive(vec![path]);
                }
            }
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

    pub fn refresh_places(&mut self) {
        self.places =
            aperture_core::places::places_for_usage(&self.system, &self.settings.place_usage);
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
}
