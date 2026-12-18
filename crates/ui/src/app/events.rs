//! Worker-event draining: scan batches, task results, opening watch.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use aperture_core::entry::FileKind;
use eframe::egui::{self, Context};

use crate::state::{TabKind, Toast};
use crate::worker::{self, ScanEvent, TaskEvent};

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
                } => {
                    if generation == self.generation {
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
                        self.rebuild_visible();
                        self.prune_selection();
                        // Bounded folder-count pass + device refresh
                        // on workers (never the UI thread).
                        let folders: Vec<(usize, PathBuf)> = self
                            .listing
                            .entries
                            .iter()
                            .enumerate()
                            .filter(|(_, entry)| entry.is_dir())
                            .map(|(index, _)| (index, self.listing.path_at(index)))
                            .collect();
                        if !folders.is_empty() {
                            worker::spawn_recount(
                                self.task_tx.clone(),
                                generation,
                                folders,
                                self.settings.show_hidden,
                            );
                        }
                        worker::spawn_devices(self.task_tx.clone());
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
                ScanEvent::File { generation, path } => {
                    if generation == self.generation {
                        self.listing.loading = false;
                        self.listing.load_started = None;
                        worker::spawn_classify(self.task_tx.clone(), path);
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
                                entry.set_item_count(Some(count));
                            }
                        }
                    }
                }
                TaskEvent::Devices(devices) => self.devices = devices,
                TaskEvent::TrashEmpty(empty) => self.trash_empty = empty,
                TaskEvent::WatchChanged => {
                    if self.is_browser_active() && !self.listing.loading {
                        self.reload_quiet();
                    }
                }
                TaskEvent::Classified {
                    path,
                    is_dir,
                    is_image,
                    is_archive,
                    is_executable,
                    is_desktop,
                } => {
                    let kind = if is_dir {
                        FileKind::Folder
                    } else if is_image {
                        FileKind::Image
                    } else if is_archive {
                        FileKind::Archive
                    } else if is_desktop {
                        FileKind::Desktop
                    } else if is_executable {
                        FileKind::Executable
                    } else {
                        FileKind::Other
                    };
                    self.open_classified(path, kind);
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
                TaskEvent::ArchiveCopied { paths } => {
                    self.op_pending = None;
                    let count = paths.len();
                    self.set_clipboard(paths, false, ctx);
                    self.toast = Some(Toast::show(
                        format!("{count} item(s) copied — paste to place a copy"),
                        false,
                    ));
                }
                TaskEvent::ArchiveCopyFailed { error } => {
                    self.op_pending = None;
                    self.toast = Some(Toast::show(error, true));
                }
                TaskEvent::OpDone {
                    label,
                    result,
                    refresh,
                } => {
                    self.op_pending = None;
                    match result {
                        Ok(msg) => {
                            if !msg.is_empty() {
                                self.toast = Some(Toast::show(msg, false));
                            }
                            if refresh {
                                self.reload_quiet();
                            }
                            if label == "Moving to trash…" || label == "Restoring…" {
                                worker::spawn_trash_empty(self.task_tx.clone());
                            }
                        }
                        Err(msg) => {
                            self.toast = Some(Toast::show(msg, true));
                            if refresh {
                                self.reload_quiet();
                            }
                        }
                    }
                }
            }
        }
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

    fn prune_selection(&mut self) {
        if self.selection.paths.is_empty() {
            return;
        }
        let existing: HashSet<PathBuf> = (0..self.listing.entries.len())
            .map(|i| self.listing.path_at(i))
            .collect();
        self.selection.paths.retain(|p| existing.contains(p));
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
}
