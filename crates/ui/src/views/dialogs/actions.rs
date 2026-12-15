//! Dialog outcomes: confirm actions, text-dialog acceptance, and
//! properties rows.

use crate::app::ApertureApp;
use crate::state::{ConfirmAction, TextDialogKind};

impl ApertureApp {
    pub(super) fn confirm_dialog_action(&mut self, action: ConfirmAction) {
        match action {
            ConfirmAction::DeletePermanent(paths) => {
                self.selection.paths.clear();
                self.spawn_op("Deleting…", true, move || {
                    aperture_core::ops::delete_permanent(&paths)
                        .map(|_| "Deleted".to_string())
                        .map_err(|e| e.to_string())
                });
            }
            ConfirmAction::EmptyTrash => {
                self.spawn_op("Emptying trash…", true, move || {
                    aperture_core::ops::empty_trash()
                        .map(|_| "Trash emptied".to_string())
                        .map_err(|e| e.to_string())
                });
            }
        }
    }

    pub(super) fn accept_text_dialog(&mut self, kind: TextDialogKind) {
        let name = self.dialog_text.trim().to_owned();
        self.dialog_text.clear();
        if name.is_empty() {
            return;
        }
        match kind {
            TextDialogKind::Rename(path) => {
                self.spawn_op("Renaming…", true, move || {
                    aperture_core::ops::rename(&path, &name)
                        .map(|p| format!("Renamed to {}", p.display()))
                        .map_err(|e| e.to_string())
                });
            }
            TextDialogKind::NewFolder => {
                let parent = self.listing.path.clone();
                self.spawn_op("Creating folder…", true, move || {
                    aperture_core::ops::create_folder(&parent, &name)
                        .map(|p| format!("Created {}", p.display()))
                        .map_err(|e| e.to_string())
                });
            }
            TextDialogKind::NewFile => {
                let parent = self.listing.path.clone();
                self.spawn_op("Creating file…", true, move || {
                    aperture_core::ops::create_file_named(&parent, &name)
                        .map(|p| format!("Created {}", p.display()))
                        .map_err(|e| e.to_string())
                });
            }
            TextDialogKind::ArchivePassword(path) => {
                self.archive_loading = true;
                self.archive_error = None;
                crate::worker::spawn_archive_load_pw(self.task_tx.clone(), path, Some(name));
            }
        }
    }

    pub(super) fn properties_rows(&self, path: &std::path::Path) -> Vec<(String, String)> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let mut kind = "Folder".to_string();
        let mut size = "—".to_string();
        let mut modified = "—".to_string();
        let mut location = path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        if location.is_empty() {
            location = "/".into();
        }
        let found = (0..self.listing.entries.len()).find(|&i| self.listing.path_at(i) == path);
        if let Some(ei) = found {
            let entry = self.listing.entries[ei];
            kind = entry.description().to_owned();
            size = if entry.is_dir() {
                match entry.item_count() {
                    Some(n) => format!("{n} items"),
                    None => "—".into(),
                }
            } else {
                crate::state::format_size(entry.size)
            };
            modified = aperture_core::entry::format_modified(entry.modified());
        } else if path == self.listing.path {
            kind = "Folder".into();
            size = self.listing.summary();
        }
        vec![
            ("Name".into(), name),
            ("Location".into(), location),
            ("Kind".into(), kind),
            ("Size".into(), size),
            ("Modified".into(), modified),
        ]
    }
}
