//! Viewer-tab opening, activation, closing, and cycling.

use std::path::PathBuf;

use eframe::egui::Vec2;

use crate::state::{Tab, TabKind};
use crate::worker::{self};

use super::ApertureApp;

impl ApertureApp {
    pub fn open_image_tab(&mut self, path: PathBuf) {
        // Direct opens (browser, archive double-click) reset any
        // archive-stepping context; on_archive_opened re-installs
        // it afterwards when the image came from an archive.
        self.viewer_archive = None;
        self.archive_step_pending = false;
        if let Some(pos) = self
            .tabs
            .iter()
            .position(|tab| matches!(&tab.kind, TabKind::Image(p) if p == &path))
        {
            self.activate_tab(pos);
            return;
        }
        self.tabs.push(Tab {
            kind: TabKind::Image(path),
        });
        self.activate_tab(self.tabs.len() - 1);
    }

    pub fn open_archive_tab(&mut self, path: PathBuf) {
        if let Some(pos) = self
            .tabs
            .iter()
            .position(|tab| matches!(&tab.kind, TabKind::Archive(p) if p == &path))
        {
            self.active_tab = pos;
            return;
        }
        self.tabs.push(Tab {
            kind: TabKind::Archive(path.clone()),
        });
        self.active_tab = self.tabs.len() - 1;
        self.archive_dir = String::new();
        self.archive_caret = None;
        self.archive_loading = true;
        self.archive_error = None;
        self.archive_info = None;
        worker::spawn_archive_load(self.task_tx.clone(), path);
    }

    pub fn load_viewer_image(&mut self, path: PathBuf) {
        self.viewer_path = Some(path.clone());
        self.viewer_tex = None;
        self.viewer_size = (0, 0);
        self.viewer_zoom = None;
        self.viewer_pan = Vec2::ZERO;
        self.viewer_loading = true;
        worker::spawn_image_load(self.task_tx.clone(), path);
    }

    pub fn activate_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.active_tab = index;
            match &self.tabs[index].kind {
                TabKind::Image(path) => {
                    if self.viewer_path.as_deref() != Some(path.as_path()) {
                        self.load_viewer_image(path.clone());
                    }
                }
                TabKind::Archive(path) => {
                    if self.archive_loaded_path.as_deref() != Some(path.as_path())
                        && !self.archive_loading
                    {
                        self.archive_loading = true;
                        worker::spawn_archive_load(self.task_tx.clone(), path.clone());
                    }
                }
                TabKind::Browser => {}
            }
        }
    }

    pub fn close_tab(&mut self, index: usize) {
        if index == 0 || index >= self.tabs.len() {
            return; // the browser tab is not closable
        }
        let closed = self.tabs.remove(index);
        if let TabKind::Image(path) = closed.kind
            && self.viewer_path.as_ref() == Some(&path)
            // Stepping through images can leave two tabs on the same file.
            && !self.tabs.iter().any(|tab| matches!(&tab.kind, TabKind::Image(p) if p == &path))
        {
            // Release the closed image and reject any late decoder result.
            self.viewer_path = None;
            self.viewer_tex = None;
            self.viewer_size = (0, 0);
            self.viewer_loading = false;
            self.viewer_archive = None;
            self.archive_step_pending = false;
        }
        if self.active_tab == index {
            // The next tab may have inherited the same numeric index.
            self.activate_tab(index.min(self.tabs.len() - 1));
        } else if self.active_tab > index {
            self.active_tab -= 1;
        }
    }

    pub fn cycle_tab(&mut self, forward: bool) {
        if self.tabs.len() < 2 {
            return;
        }
        let next = if forward {
            (self.active_tab + 1) % self.tabs.len()
        } else if self.active_tab == 0 {
            self.tabs.len() - 1
        } else {
            self.active_tab - 1
        };
        self.activate_tab(next);
    }
}
