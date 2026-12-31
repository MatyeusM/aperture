//! Navigation, scanning lifecycle, filtering, and the watcher.

use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::Ordering};
use std::time::Instant;

use crate::state::{Listing, Selection};
use crate::worker;

use super::{ApertureApp, normalized};

impl ApertureApp {
    // -- navigation -----------------------------------------------------

    pub fn navigate(&mut self, path: PathBuf) {
        let path = normalized(path);
        if !self.listing.path.as_os_str().is_empty() && path != self.listing.path {
            self.back_stack.push(self.listing.path.clone());
            self.forward_stack.clear();
        }

        self.start_scan(path, true);
    }

    pub fn go_back(&mut self) {
        if let Some(path) = self.back_stack.pop() {
            if !self.listing.path.as_os_str().is_empty() {
                self.forward_stack.push(self.listing.path.clone());
            }
            self.scan(path, true, false);
        }
    }

    pub fn go_forward(&mut self) {
        if let Some(path) = self.forward_stack.pop() {
            if !self.listing.path.as_os_str().is_empty() {
                self.back_stack.push(self.listing.path.clone());
            }
            self.scan(path, true, false);
        }
    }

    pub fn go_up(&mut self) {
        if let Some(parent) = self.listing.path.parent() {
            self.navigate(parent.to_path_buf());
        }
    }

    /// Start a scan for `path`. `fresh` clears the listing at once
    /// (navigation); quiet reloads keep showing the old listing until
    /// the sorted final arrives.
    pub(super) fn start_scan(&mut self, path: PathBuf, fresh: bool) {
        self.scan(path, fresh, fresh);
    }

    pub(super) fn scan(&mut self, path: PathBuf, fresh: bool, allow_file: bool) {
        if !fresh && self.watcher.lock().is_ok_and(|slot| slot.is_none()) {
            self.restart_watcher(&path);
        }
        self.scan_cancel.store(true, Ordering::Relaxed);
        self.counts = Default::default();
        self.scan_cancel = Default::default();
        self.generation += 1;
        let generation = self.generation;
        if fresh {
            self.reveal = None;
            self.scroll_to_reveal = false;
            self.refresh_pending = false;
            self.last_click = None;
            self.marquee = None;
            self.drag = None;
            self.filter.clear();
            self.path_editing = false;
            self.edit = None;
            self.menus.close();
            self.hover_entry = None;
            self.close_preview();
            self.restart_watcher(&path);
            self.listing = Listing {
                path: path.clone(),
                loading: true,
                streaming: true,
                load_started: Some(Instant::now()),
                ..Listing::default()
            };
            self.visible.clear();
            self.selection = Selection::default();
            self.scroll.reset();
        } else {
            self.listing.loading = true;
            self.listing.streaming = false;
            self.listing.load_started = Some(Instant::now());
            self.listing.error = None;
        }
        worker::spawn_scan(
            self.scan_tx_keep.clone(),
            generation,
            path,
            self.listing_options(),
            self.scan_cancel.clone(),
            allow_file,
            fresh,
        );
    }

    pub fn reload_quiet(&mut self) {
        if self.listing.path.as_os_str().is_empty() {
            return;
        }
        let path = self.listing.path.clone();
        self.start_scan(path, false);
    }

    fn restart_watcher(&mut self, path: &Path) {
        // Drop the old watcher (non-blocking: dropping only sets
        // its stop flag) and create the new one on a worker.
        // Registering an inotify watch resolves the path in the
        // kernel and can block for seconds on a sleeping drive;
        // running it here froze navigation mid-flight and, at
        // startup, delayed the first paint (and the window)
        // until the restored path's drive answered. The loading
        // state must paint immediately instead.
        let generation = self.watcher_generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut slot) = self.watcher.lock() {
            *slot = None;
        }
        worker::spawn_folder_watcher(
            self.task_tx.clone(),
            Arc::clone(&self.watcher),
            Arc::clone(&self.watcher_generation),
            generation,
            path.to_path_buf(),
        );
    }

    pub fn set_filter(&mut self, filter: &str) {
        if self.filter == filter {
            return;
        }
        let cursor = self.cursor_paths();
        self.filter = filter.to_owned();
        self.rebuild_visible(cursor);
    }

    pub(super) fn cursor_paths(&self) -> [Option<PathBuf>; 2] {
        [self.selection.caret, self.selection.anchor]
            .map(|i| i.and_then(|i| self.path_at_visible(i)))
    }

    pub(super) fn rebuild_visible(&mut self, cursor: [Option<PathBuf>; 2]) {
        self.visible = compute_visible(&self.listing, &self.filter);
        [self.selection.caret, self.selection.anchor] = cursor.map(|path| {
            path.and_then(|p| {
                self.visible
                    .iter()
                    .position(|&i| self.listing.path_at(i) == p)
            })
        });
        self.last_click = None;
    }

    pub(super) fn append_visible_from(&mut self, start: usize) {
        if self.filter.is_empty() {
            self.visible.extend(start..self.listing.entries.len());
        } else {
            let needle = self.filter.to_lowercase();
            for index in start..self.listing.entries.len() {
                if self.listing.name_at(index).to_lowercase().contains(&needle) {
                    self.visible.push(index);
                }
            }
        }
    }
}

fn compute_visible(listing: &Listing, filter: &str) -> Vec<usize> {
    if filter.is_empty() {
        return (0..listing.entries.len()).collect();
    }
    let needle = filter.to_lowercase();
    listing
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.name(&listing.names).to_lowercase().contains(&needle))
        .map(|(index, _)| index)
        .collect()
}

impl ApertureApp {
    pub(super) fn apply_file_writes(&mut self, files: Vec<aperture_core::FileEntry>) {
        use aperture_core::listing::{FileUpdate, update_file};
        if self.refresh_pending
            || !self.is_browser_active()
            || self.listing.loading
            || !self.listing.loaded
            || self.listing.error.is_some()
        {
            self.refresh_pending = true;
            return;
        }
        let cursor = self.cursor_paths();
        let mut reordered = false;
        for file in files {
            if file.hidden && !self.settings.show_hidden {
                continue;
            }
            let listing = &mut self.listing;
            match update_file(
                &mut listing.entries,
                &mut listing.names,
                &mut listing.total_size,
                &file,
                self.settings.sort_key,
                self.settings.sort_ascending,
            ) {
                FileUpdate::InPlace => {}
                FileUpdate::Reordered => reordered = true,
                FileUpdate::Rescan => {
                    self.refresh_pending = true;
                    break;
                }
            }
        }
        if reordered {
            self.rebuild_visible(cursor);
        }
    }
}
