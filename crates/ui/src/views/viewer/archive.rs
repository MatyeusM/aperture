//! Archive tab state operations: listing lookup and entry opening.

use std::path::PathBuf;

use aperture_core::archive::ArchiveEntry;

use crate::app::ApertureApp;

impl ApertureApp {
    // -- archive tab -----------------------------------------------------

    pub fn archive_listing(&self) -> Option<aperture_core::archive::ArchiveListing> {
        self.archive_info
            .as_ref()
            .map(|info| info.browse(&self.archive_dir))
    }

    pub(super) fn open_archive_entry(&mut self, entry: &ArchiveEntry) {
        let Some(info) = &self.archive_info else {
            return;
        };
        let archive_path = info.path.clone();
        if entry.is_dir {
            self.archive_dir = entry.path.trim_end_matches('/').to_owned();
            self.archive_caret = None;
            self.scroll.reset();
            return;
        }
        let entry_path = entry.path.clone();
        self.begin_opening(archive_path.clone());
        let id = self.register_op("Opening…", None, false, None);
        crate::worker::spawn_archive_open(self.task_tx.clone(), id, archive_path, entry_path);
    }

    /// Ctrl+C on the caret entry: extract it on a worker and put
    /// the staged copy on the clipboard (see `spawn_archive_copy`),
    /// so Ctrl+V in any browser folder pastes it like a normal
    /// copied file. Guarded by the in-flight copy chip so rapid
    /// repeats cannot race the shared staging directory.
    pub fn copy_archive_caret(&mut self) {
        let Some(listing) = self.archive_listing() else {
            return;
        };
        let Some(info) = &self.archive_info else {
            return;
        };
        if self
            .ops
            .iter()
            .any(|op| op.label == "Copying from archive…")
        {
            return;
        }
        let caret = self.archive_caret.unwrap_or(0);
        let Some(entry) = listing.entries.get(caret) else {
            return;
        };
        let archive_path = info.path.clone();
        let entry_path = entry.path.clone();
        let id = self.register_op("Copying from archive…", None, false, None);
        crate::worker::spawn_archive_copy(self.task_tx.clone(), id, archive_path, entry_path);
    }

    pub fn archive_open_caret(&mut self) {
        let Some(listing) = self.archive_listing() else {
            return;
        };
        if let Some(caret) = self.archive_caret
            && let Some(entry) = listing.entries.get(caret)
        {
            let entry = entry.clone();
            self.open_archive_entry(&entry);
        }
    }
    /// An archive entry finished extracting for opening: images
    /// go to the internal viewer (remembering the archive folder's
    /// image list so Left/Right step through it), everything else
    /// externally. A stepped-to image replaces the current viewer
    /// tab instead of opening another one.
    pub(crate) fn on_archive_opened(
        &mut self,
        id: u64,
        archive: PathBuf,
        entry_path: String,
        path: PathBuf,
        is_image: bool,
    ) {
        self.remove_op(id);
        if self.opening.as_ref().is_some_and(|o| o.path == archive) {
            self.opening = None;
        }
        if !is_image {
            self.spawn_external(path);
            return;
        }
        let mut images: Vec<String> =
            self.archive_listing()
                .map(|listing| {
                    listing
                        .entries
                        .iter()
                        .filter(|entry| {
                            !entry.is_dir
                                && entry.path.rsplit('.').next().is_some_and(|ext| {
                                    aperture_core::entry::is_image_extension(ext)
                                })
                        })
                        .map(|entry| entry.path.clone())
                        .collect()
                })
                .unwrap_or_default();
        let index = match images.iter().position(|p| *p == entry_path) {
            Some(pos) => pos,
            None => {
                images.insert(0, entry_path);
                0
            }
        };
        let ctx = crate::state::ViewerArchive {
            archive: archive.clone(),
            images,
            index,
        };
        let stepped = self.archive_step_pending
            && matches!(self.active_tab().kind, crate::state::TabKind::Image(_));
        self.archive_step_pending = false;
        if stepped {
            let path = path.clone();
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                tab.kind = crate::state::TabKind::Image(path.clone());
            }
            self.load_viewer_image(path);
        } else {
            self.open_image_tab(path);
        }
        self.viewer_archive = Some(ctx);
    }

    pub(crate) fn on_archive_open_failed(&mut self, id: u64, error: String) {
        self.remove_op(id);
        self.opening = None;
        self.toast = Some(crate::state::Toast::show(error, true));
    }
}
