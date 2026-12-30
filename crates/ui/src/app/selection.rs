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

    pub(super) fn apply_reveal(&mut self) {
        let Some((items, properties)) = self.reveal.take() else {
            return;
        };
        let wanted: std::collections::HashSet<_> = items.into_iter().collect();
        self.clear_selection();
        for vi in 0..self.visible.len() {
            if let Some(path) = self.path_at_visible(vi)
                && wanted.contains(&path)
            {
                if self.selection.caret.is_none() {
                    self.selection.caret = Some(vi);
                    self.selection.anchor = Some(vi);
                    self.scroll_to_reveal = true;
                    if properties {
                        self.dialog = Some(crate::state::Dialog::Properties { path: path.clone() });
                    }
                }
                self.selection.paths.insert(path);
            }
        }
        if self.selection.paths.len() != wanted.len() {
            self.toast = Some(crate::state::Toast::show(
                "Some requested items are hidden or no longer here",
                true,
            ));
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
        self.selection.anchor = (!self.visible.is_empty()).then_some(0);
        if self.visible.is_empty() {
            self.selection.caret = None;
        } else {
            self.selection.caret = Some(0);
        }
    }

    /// Pick a surviving path before a watcher or the trash worker refreshes
    /// the listing. Keep focus separate from selection so a repeated Delete
    /// cannot remove the neighbour.
    pub(super) fn focus_after_trash(&mut self) {
        let next = self.selection.caret.and_then(|caret| {
            (caret..self.visible.len())
                .chain((0..caret).rev())
                .find(|&vi| {
                    self.path_at_visible(vi)
                        .is_some_and(|path| !self.selection.paths.contains(&path))
                })
        });
        self.selection.paths.clear();
        self.selection.caret = next;
        self.selection.anchor = next;
    }

    pub fn clear_selection(&mut self) {
        self.selection.paths.clear();
        self.selection.caret = None;
        self.selection.anchor = None;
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
        self.clipboard_version += 1;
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
        let version = self.clipboard_cut.then_some(self.clipboard_version);
        if version.is_some() && self.ops.iter().any(|op| op.cut_version == version) {
            return;
        }
        self.start_transfer(
            self.clipboard.clone(),
            self.listing.path.clone(),
            self.clipboard_cut,
            version,
        );
    }

    pub(crate) fn start_transfer(
        &mut self,
        sources: Vec<PathBuf>,
        dest: PathBuf,
        cut: bool,
        version: Option<u64>,
    ) {
        if cut
            && sources
                .iter()
                .all(|path| path.parent() == Some(dest.as_path()))
        {
            return;
        }
        let job = std::sync::Arc::new(aperture_core::ops::Job::default());
        let id = self.register_op(
            if cut { "Moving…" } else { "Copying…" },
            Some(dest.clone()),
            true,
            Some(job.clone()),
        );
        if let Some(op) = self.ops.last_mut() {
            op.cut_version = version;
            if cut && let Some(parent) = sources.first().and_then(|path| path.parent()) {
                op.origin = parent.to_owned();
            }
        }
        worker::spawn_transfer(self.task_tx.clone(), id, sources, dest, cut, job);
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
