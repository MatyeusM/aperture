use crate::app::ApertureApp;
use crate::worker;
use aperture_core::listing::DirectoryListing;
use std::collections::HashSet;
use std::path::PathBuf;

impl ApertureApp {
    pub(super) fn finish_listing(&mut self, mut listing: DirectoryListing, errors: usize) {
        let cursor = self.cursor_paths();
        if self.listing.streaming
            && self.reveal.is_none()
            && self.settings.last_path.as_ref() != Some(&listing.path)
        {
            self.settings.last_path = Some(listing.path.clone());
            self.persist_settings();
        }
        let (old, names) = if self.listing.loaded
            && self.listing.path == listing.path
            && self.listing.counts_include_hidden == self.settings.show_hidden
        {
            (
                self.listing.entries.as_slice(),
                self.listing.names.as_slice(),
            )
        } else {
            (&[][..], &[][..])
        };
        let recount = aperture_core::listing::retain_counts(old, names, &mut listing);
        self.listing.counts_include_hidden = self.settings.show_hidden;
        self.listing.skipped = errors;
        self.listing.path = listing.path;
        self.listing.entries = listing.entries;
        self.listing.names = listing.names;
        self.listing.hidden_count = listing.hidden_count;
        self.listing.total_size = listing.total_size;
        self.listing.loading = false;
        self.listing.streaming = false;
        self.listing.loaded = true;
        self.listing.error = None;
        self.listing.load_started = None;
        self.rebuild_visible(cursor);
        self.prune_selection();
        self.apply_reveal();
        if let Some(crate::state::InlineEdit {
            kind: crate::state::EditKind::Rename(path),
            ..
        }) = &self.edit
            && !self
                .visible
                .iter()
                .any(|&i| self.listing.path_at(i) == *path)
        {
            self.edit = None;
            self.toast = Some(crate::state::Toast::show(
                "Rename cancelled because the item is no longer visible",
                true,
            ));
        }
        self.counts = worker::watch_counts(
            self.task_tx.clone(),
            self.generation,
            &self.listing,
            recount,
            self.settings.show_hidden,
            self.scan_cancel.clone(),
        );
        self.probe_places();
    }

    pub(super) fn poll_visible_counts(&mut self) {
        if !self.is_browser_active() || !self.counts.due() {
            return;
        }
        let Some(params) = self.view_params else {
            return;
        };
        let first = self.first_visible_index();
        let cols = match self.settings.view_mode {
            aperture_core::settings::ViewMode::List => 1,
            aperture_core::settings::ViewMode::Icons => params.grid_cols.max(1),
        };
        let rows = (params.rect.height() / params.row_h_for(self.settings.view_mode).max(1.0))
            .ceil() as usize
            + 1;
        let visible = self.visible.iter().skip(first).take(rows * cols).copied();
        self.counts.poll(&self.listing, visible);
    }

    fn prune_selection(&mut self) {
        if self.selection.paths.is_empty() {
            return;
        }
        let existing: HashSet<PathBuf> = (0..self.listing.entries.len())
            .map(|i| self.listing.path_at(i))
            .collect();
        self.selection.paths.retain(|p| existing.contains(p));
    }
}
