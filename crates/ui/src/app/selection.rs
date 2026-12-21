//! Selection/caret model operations and clipboard copy/paste.

use std::path::PathBuf;

use eframe::egui::Context;

use crate::worker::{self};

use super::ApertureApp;

impl ApertureApp {
    // -- selection ----------------------------------------------------

    /// Click selection. `ctrl` toggles, `shift` extends from the
    /// anchor (QML defers the ctrl-toggle to release so ctrl-drag
    /// still drags; drag-out is a known spike gap, so we toggle on
    /// press).
    pub fn click_select(&mut self, vi: usize, ctrl: bool, shift: bool) {
        let Some(path) = self.path_at_visible(vi) else {
            return;
        };
        self.selection.caret = Some(vi);
        if shift {
            let anchor = self.selection.anchor.unwrap_or(vi);
            self.selection.paths.clear();
            let (lo, hi) = (anchor.min(vi), anchor.max(vi));
            for i in lo..=hi {
                if let Some(p) = self.path_at_visible(i) {
                    self.selection.paths.insert(p);
                }
            }
        } else if ctrl {
            if !self.selection.paths.remove(&path) {
                self.selection.paths.insert(path);
            }
            self.selection.anchor = Some(vi);
        } else {
            self.selection.paths.clear();
            self.selection.paths.insert(path);
            self.selection.anchor = Some(vi);
        }
    }

    pub fn select_single(&mut self, vi: usize) {
        self.selection.caret = Some(vi);
        self.selection.anchor = Some(vi);
        self.selection.paths.clear();
        if let Some(path) = self.path_at_visible(vi) {
            self.selection.paths.insert(path);
        }
    }

    pub fn select_all(&mut self) {
        self.selection.paths.clear();
        for vi in 0..self.visible.len() {
            if let Some(p) = self.path_at_visible(vi) {
                self.selection.paths.insert(p);
            }
        }
        if self.visible.is_empty() {
            self.selection.caret = None;
        } else {
            self.selection.caret = Some(0);
        }
    }

    pub fn clear_selection(&mut self) {
        self.selection.paths.clear();
        self.selection.caret = None;
    }

    /// Selected paths that are still visible in this listing
    /// (mirrors QML's `visiblePaths()` guard).
    pub fn visible_selected_paths(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for vi in 0..self.visible.len() {
            if let Some(path) = self.path_at_visible(vi)
                && self.selection.paths.contains(&path)
            {
                out.push(path);
            }
        }
        out
    }

    pub fn caret_or_first(&self) -> Option<usize> {
        if self.visible.is_empty() {
            return None;
        }
        match self.selection.caret {
            Some(caret) if caret < self.visible.len() => Some(caret),
            _ => Some(0),
        }
    }

    pub fn move_caret(&mut self, delta: i32, extend: bool) {
        let Some(mut caret) = self.caret_or_first() else {
            return;
        };
        let count = self.visible.len() as i32;
        caret = (caret as i32 + delta).clamp(0, count - 1) as usize;
        if extend {
            let anchor = self.selection.anchor.unwrap_or(caret);
            self.selection.caret = Some(caret);
            self.selection.paths.clear();
            let (lo, hi) = (anchor.min(caret), anchor.max(caret));
            for i in lo..=hi {
                if let Some(p) = self.path_at_visible(i) {
                    self.selection.paths.insert(p);
                }
            }
        } else {
            self.select_single(caret);
        }
    }

    // -- clipboard & operations ----------------------------------------

    /// Put `paths` on both clipboards: the OS text clipboard
    /// (newline-joined, so other apps see the paths) and the
    /// internal one `paste` consumes.
    pub fn set_clipboard(&mut self, paths: Vec<PathBuf>, cut: bool, ctx: &Context) {
        ctx.copy_text(
            paths
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join("\n"),
        );
        self.clipboard = paths;
        self.clipboard_cut = cut;
    }

    pub fn copy_selection(&mut self, cut: bool, ctx: &Context) {
        let paths = self.visible_selected_paths();
        if paths.is_empty() {
            return;
        }
        let count = paths.len();
        self.set_clipboard(paths, cut, ctx);
        self.toast = Some(crate::state::Toast::show(
            if cut {
                format!("{count} item(s) cut — paste to move")
            } else {
                format!("{count} item(s) copied")
            },
            false,
        ));
    }

    pub fn paste(&mut self) {
        if self.clipboard.is_empty() || self.listing.path.as_os_str().is_empty() {
            return;
        }
        let sources = self.clipboard.clone();
        let dest = self.listing.path.clone();
        let cut = self.clipboard_cut;
        // Copies are cancellable (mid-file too, via the Job);
        // moves are not — cancelling a move could strand a
        // half-deleted source tree.
        let job = std::sync::Arc::new(aperture_core::ops::Job::default());
        let id = self.register_op(
            if cut { "Moving…" } else { "Copying…" },
            Some(dest.clone()),
            !cut,
            Some(job.clone()),
        );
        worker::spawn_transfer(
            self.task_tx.clone(),
            id,
            if cut { "Moved" } else { "Copied" },
            sources,
            dest,
            cut,
            job,
        );
        if cut {
            self.clipboard.clear();
            self.selection.paths.clear();
        }
    }

    /// Archive-copy completion: staged paths go on both
    /// clipboards and the op chip retires.
    pub(crate) fn on_archive_copied(&mut self, id: u64, paths: Vec<PathBuf>, ctx: &Context) {
        self.remove_op(id);
        let count = paths.len();
        self.set_clipboard(paths, false, ctx);
        self.toast = Some(crate::state::Toast::show(
            format!("{count} item(s) copied — paste to place a copy"),
            false,
        ));
    }

    pub(crate) fn on_archive_copy_failed(&mut self, id: u64, error: String) {
        self.remove_op(id);
        self.toast = Some(crate::state::Toast::show(error, true));
    }
}
