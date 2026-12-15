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
