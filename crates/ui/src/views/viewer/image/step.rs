//! Previous/next image stepping for the viewer: browser-folder
//! images step through the listing; archive images step through
//! the archive folder's entries (extracted on the worker).

use std::path::PathBuf;

use aperture_core::entry::FileKind;

use crate::app::ApertureApp;

impl ApertureApp {
    pub(super) fn viewer_images(&self) -> Vec<PathBuf> {
        let Some(path) = &self.viewer_path else {
            return Vec::new();
        };
        let Some(parent) = path.parent() else {
            return Vec::new();
        };
        if self.listing.path != parent {
            return Vec::new();
        }
        (0..self.visible_count())
            .filter_map(|vi| {
                (self.kind_at_visible(vi) == Some(FileKind::Image))
                    .then(|| self.path_at_visible(vi))
                    .flatten()
            })
            .collect()
    }

    pub fn viewer_step(&mut self, direction: i32) {
        // Images opened from an archive step through the archive
        // folder's entries (extracted on the worker), not the
        // browser listing next to the cache files.
        if let Some(ctx) = &self.viewer_archive {
            let count = ctx.images.len() as i32;
            if count <= 1 {
                return;
            }
            let next = (ctx.index as i32 + direction).rem_euclid(count) as usize;
            let archive = ctx.archive.clone();
            let entry_path = ctx.images[next].clone();
            self.archive_step_pending = true;
            self.begin_opening(archive.clone());
            let id = self.register_op("Opening…", None, false, None);
            crate::worker::spawn_archive_open(self.task_tx.clone(), id, archive, entry_path);
            return;
        }
        let images = self.viewer_images();
        if images.is_empty() {
            return;
        }
        let current = self
            .viewer_path
            .as_ref()
            .and_then(|path| images.iter().position(|p| p == path))
            .unwrap_or(0);
        let next = (current as i32 + direction).rem_euclid(images.len() as i32) as usize;
        let path = images[next].clone();
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.kind = crate::state::TabKind::Image(path.clone());
        }
        self.load_viewer_image(path);
    }
}
