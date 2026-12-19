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
        self.settings.last_path = Some(path.clone());
        self.persist_settings();
        self.start_scan(path, true);
    }

    pub fn go_back(&mut self) {
        if let Some(path) = self.back_stack.pop() {
            if !self.listing.path.as_os_str().is_empty() {
                self.forward_stack.push(self.listing.path.clone());
            }
            self.start_scan(path, true);
        }
    }

    pub fn go_forward(&mut self) {
        if let Some(path) = self.forward_stack.pop() {
            if !self.listing.path.as_os_str().is_empty() {
                self.back_stack.push(self.listing.path.clone());
            }
            self.start_scan(path, true);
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
        self.generation += 1;
        let generation = self.generation;
        self.filter.clear();
        self.path_editing = false;
        self.edit = None;
        self.popup = None;
        self.hover_entry = None;
        self.close_preview();
        if fresh {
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
        self.restart_watcher(&path);
        worker::spawn_scan(
            self.scan_tx_keep.clone(),
            generation,
            path,
            self.listing_options(),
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
        if let Ok(mut slot) = self.watcher.lock() {
            *slot = None;
        }
        let generation = self.watcher_generation.fetch_add(1, Ordering::SeqCst) + 1;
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
        self.filter = filter.to_owned();
        self.rebuild_visible();
        if let Some(caret) = self.selection.caret
            && caret >= self.visible.len()
        {
            self.selection.caret = if self.visible.is_empty() {
                None
            } else {
                Some(self.visible.len() - 1)
            };
        }
    }

    pub fn rebuild_visible(&mut self) {
        self.visible = compute_visible(&self.listing, &self.filter);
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
