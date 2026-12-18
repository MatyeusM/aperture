//! Archive tab state operations: listing lookup and entry opening.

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
        self.spawn_op("Opening…", false, move || {
            let extracted =
                aperture_core::archive::extract_temporary(&archive_path, &entry_path, None)
                    .map_err(|e| e.to_string())?;
            aperture_core::ops::open_external(&extracted)
                .map(|_| String::new())
                .map_err(|e| e.to_string())
        });
    }

    /// Ctrl+C on the caret entry: extract it on a worker and put
    /// the staged copy on the clipboard (see `spawn_archive_copy`),
    /// so Ctrl+V in any browser folder pastes it like a normal
    /// copied file. Guarded by `op_pending` so rapid repeats
    /// cannot race the shared staging directory.
    pub fn copy_archive_caret(&mut self) {
        let Some(listing) = self.archive_listing() else {
            return;
        };
        let Some(info) = &self.archive_info else {
            return;
        };
        if self.op_pending.is_some() {
            return;
        }
        let caret = self.archive_caret.unwrap_or(0);
        let Some(entry) = listing.entries.get(caret) else {
            return;
        };
        let archive_path = info.path.clone();
        let entry_path = entry.path.clone();
        self.op_pending = Some("Copying from archive…".into());
        crate::worker::spawn_archive_copy(self.task_tx.clone(), archive_path, entry_path);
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
}
