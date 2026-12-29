//! Worker-event draining: scan batches, task results, opening watch.

mod listing;
use std::time::Instant;

use eframe::egui::{self, Context};

use crate::state::TabKind;
use crate::worker::{ScanEvent, TaskEvent};

use super::ApertureApp;

impl ApertureApp {
    // -- worker event draining -------------------------------------------

    pub fn drain_events(&mut self, ctx: &Context) {
        while let Ok(event) = self.scan_rx.try_recv() {
            match event {
                ScanEvent::Batch {
                    generation,
                    entries,
                    names,
                    hidden_count,
                    total_size,
                    done: _,
                } => {
                    if generation == self.generation && self.listing.streaming {
                        let start = self.listing.entries.len();
                        let base = self.listing.names.len() as u32;
                        for mut entry in entries {
                            entry.name_start += base;
                            self.listing.entries.push(entry);
                        }
                        self.listing.names.extend(names);
                        self.listing.hidden_count = hidden_count;
                        self.listing.total_size = total_size;
                        self.append_visible_from(start);
                    }
                }
                ScanEvent::Final {
                    generation,
                    listing,
                    errors,
                } => {
                    if generation == self.generation {
                        self.finish_listing(listing, errors);
                    }
                }
                ScanEvent::Error {
                    generation,
                    message,
                } => {
                    if generation == self.generation {
                        self.listing.loading = false;
                        self.listing.streaming = false;
                        self.listing.loaded = true;
                        self.listing.load_started = None;
                        self.listing.error = Some(message);
                    }
                }
                ScanEvent::File {
                    generation,
                    path,
                    kind,
                } => {
                    if generation == self.generation {
                        let parent = path
                            .parent()
                            .filter(|p| !p.as_os_str().is_empty())
                            .unwrap_or(std::path::Path::new("."))
                            .to_owned();
                        if self.back_stack.last() == Some(&parent) {
                            self.back_stack.pop();
                        }
                        self.scan(parent, true, false);
                        self.open_classified(path, kind);
                    }
                }
            }
        }
        while let Ok(event) = self.task_rx.try_recv() {
            match event {
                TaskEvent::ItemCounts { generation, counts } => {
                    if generation == self.generation {
                        for (index, count) in counts {
                            if let Some(entry) = self.listing.entries.get_mut(index) {
                                entry.set_item_count((count >= 0).then_some(count));
                            }
                        }
                    }
                }
                TaskEvent::PlaceVisibility(id, visible) => {
                    if visible {
                        self.visible_places.insert(id);
                    } else {
                        self.visible_places.remove(&id);
                    }
                    self.refresh_places();
                }
                TaskEvent::Devices(devices) => self.devices = devices,
                TaskEvent::TrashEmpty(empty) => self.trash_empty = empty,
                TaskEvent::SettingsError(message) => {
                    self.toast = Some(crate::state::Toast::show(message, true))
                }
                TaskEvent::FileWrites(generation, files) => {
                    if generation
                        == self
                            .watcher_generation
                            .load(std::sync::atomic::Ordering::SeqCst)
                    {
                        self.apply_file_writes(files);
                    }
                }
                TaskEvent::WatchChanged(generation) => {
                    if generation
                        == self
                            .watcher_generation
                            .load(std::sync::atomic::Ordering::SeqCst)
                    {
                        self.refresh_pending = true;
                    }
                }
                TaskEvent::ImageLoaded {
                    path,
                    width,
                    height,
                    rgba,
                } => {
                    if self.viewer_path.as_deref() == Some(path.as_path()) {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [width as usize, height as usize],
                            &rgba,
                        );
                        self.viewer_tex =
                            Some(ctx.load_texture("viewer", image, egui::TextureOptions::LINEAR));
                        self.viewer_size = (width, height);
                        self.viewer_loading = false;
                    }
                }
                TaskEvent::WindowOpened { path } => {
                    if self
                        .opening
                        .as_ref()
                        .is_some_and(|opening| opening.path == path)
                    {
                        self.opening = None;
                    }
                }
                TaskEvent::PreviewLoaded {
                    path,
                    width,
                    height,
                    rgba,
                } => {
                    if self.preview.as_ref().is_some_and(|p| p.path == path) {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [width as usize, height as usize],
                            &rgba,
                        );
                        let texture =
                            ctx.load_texture("hover-preview", image, egui::TextureOptions::LINEAR);
                        if let Some(preview) = &mut self.preview {
                            preview.texture = Some(texture);
                            preview.size = (width, height);
                            preview.loading = false;
                        }
                    }
                }
                TaskEvent::PreviewFrame {
                    path,
                    width,
                    height,
                    rgba,
                } => {
                    if self.preview.as_ref().is_some_and(|p| p.path == path) {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [width as usize, height as usize],
                            &rgba,
                        );
                        let existing = self.preview.as_ref().and_then(|preview| {
                            (preview.size == (width, height))
                                .then(|| preview.texture.clone())
                                .flatten()
                        });
                        match existing {
                            Some(mut texture) => texture.set(image, egui::TextureOptions::LINEAR),
                            None => {
                                let texture = ctx.load_texture(
                                    "hover-preview",
                                    image,
                                    egui::TextureOptions::LINEAR,
                                );
                                if let Some(preview) = &mut self.preview {
                                    preview.texture = Some(texture);
                                }
                            }
                        }
                        if let Some(preview) = &mut self.preview {
                            preview.size = (width, height);
                            preview.loading = false;
                        }
                    }
                }
                TaskEvent::ImageInfo { .. } => {}
                TaskEvent::ArchiveLoaded { path, info, error } => {
                    if matches!(&self.active_tab().kind, TabKind::Archive(p) if p == &path) {
                        self.archive_loading = false;
                        self.archive_loaded_path = Some(path);
                        self.archive_info = info;
                        self.archive_error = error;
                    }
                }
                TaskEvent::ArchiveCopied { id, paths } => self.on_archive_copied(id, paths, ctx),
                TaskEvent::ArchiveCopyFailed { id, error } => {
                    self.on_archive_copy_failed(id, error)
                }
                TaskEvent::ArchiveOpened {
                    id,
                    archive,
                    entry_path,
                    path,
                    is_image,
                } => self.on_archive_opened(id, archive, entry_path, path, is_image),
                TaskEvent::ArchiveOpenFailed { id, error } => {
                    self.on_archive_open_failed(id, error)
                }
                TaskEvent::OpDone {
                    id,
                    outcome,
                    refresh,
                    moved,
                } => self.on_op_done(id, outcome, refresh, moved),
            }
        }
        if self.refresh_pending && self.is_browser_active() && !self.listing.loading {
            self.refresh_pending = false;
            self.reload_quiet();
        }
        self.poll_visible_counts();
        if let Some(toast) = &self.toast
            && Instant::now() >= toast.expires
        {
            self.toast = None;
        }
        // Safety timeout: the watcher also reports after ~4 s, but
        // never leave the busy cursor stuck.
        if self
            .opening
            .as_ref()
            .is_some_and(|opening| opening.started.elapsed() > std::time::Duration::from_secs(5))
        {
            self.opening = None;
        }
    }
}
