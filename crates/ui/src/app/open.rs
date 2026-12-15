//! Opening entries: classification dispatch, launch watching, hover previews.

use std::path::PathBuf;
use std::time::Instant;

use aperture_core::entry::FileKind;
use eframe::egui::Rect;

use crate::worker::{self};

use super::ApertureApp;

impl ApertureApp {
    // -- opening ---------------------------------------------------------

    pub fn open_row(&mut self, vi: usize) {
        let Some(path) = self.path_at_visible(vi) else {
            return;
        };
        self.open_classified(path, self.kind_at_visible(vi).unwrap_or(FileKind::Other));
    }

    /// Mark `path` as opening: busy cursor until its window appears
    /// (worker watcher) or a timeout clears it. Re-activating the
    /// same path while opening is ignored, so a double-click during
    /// a slow launch (Chromium PDF hand-off) can't double-launch.
    pub fn begin_opening(&mut self, path: PathBuf) {
        if self
            .opening
            .as_ref()
            .is_some_and(|opening| opening.path == path)
        {
            return;
        }
        self.opening = Some(crate::state::OpeningState {
            path: path.clone(),
            started: Instant::now(),
        });
        worker::spawn_open_watcher(self.task_tx.clone(), path);
    }

    pub fn open_classified(&mut self, path: PathBuf, kind: FileKind) {
        match kind {
            FileKind::Folder => self.navigate(path),
            FileKind::Image => self.open_image_tab(path),
            FileKind::Archive => self.open_archive_tab(path),
            FileKind::Desktop | FileKind::Executable => {
                if self
                    .opening
                    .as_ref()
                    .is_some_and(|opening| opening.path == path)
                {
                    return;
                }
                self.spawn_launch(path.clone(), kind);
            }
            _ => {
                if self
                    .opening
                    .as_ref()
                    .is_some_and(|opening| opening.path == path)
                {
                    return;
                }
                self.spawn_external(path);
            }
        }
    }

    fn spawn_launch(&mut self, path: PathBuf, kind: FileKind) {
        self.begin_opening(path.clone());
        let tx = self.task_tx.clone();
        self.op_pending = Some("Opening…".into());
        worker::spawn_op(tx, "", false, move || {
            let result = if kind == FileKind::Desktop {
                aperture_core::ops::open_external(&path)
            } else {
                aperture_core::ops::launch_executable(&path)
            };
            result.map(|_| String::new()).map_err(|e| e.to_string())
        });
    }

    fn spawn_external(&mut self, path: PathBuf) {
        self.begin_opening(path.clone());
        let tx = self.task_tx.clone();
        worker::spawn_op(tx, "", false, move || {
            aperture_core::ops::open_external(&path)
                .map(|_| String::new())
                .map_err(|e| e.to_string())
        });
    }

    pub(super) fn close_preview(&mut self) {
        if let Some(preview) = &self.preview
            && let Some(cancel) = &preview.cancel
        {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.preview = None;
    }

    /// Hover-preview lifecycle, driven from the list/grid paint
    /// loops with the currently hovered entry: after a 2 s dwell on
    /// an image/video, show the preview beside its cell (Qt's
    /// placement: beside the cell when there is room, above/below
    /// otherwise, never over the cursor at rest).
    pub fn update_hover_preview(
        &mut self,
        window: Rect,
        hovered: Option<(PathBuf, Rect, FileKind)>,
    ) {
        let Some((path, cell, kind)) = hovered else {
            self.hover_entry = None;
            self.close_preview();
            return;
        };
        let same = self
            .hover_entry
            .as_ref()
            .is_some_and(|(hovered_path, _, _)| *hovered_path == path);
        if same {
            if let Some((_, _, rect)) = &mut self.hover_entry {
                *rect = cell;
            }
        } else {
            self.hover_entry = Some((path.clone(), Instant::now(), cell));
            if self
                .preview
                .as_ref()
                .is_some_and(|preview| preview.path != path)
            {
                self.close_preview();
            }
        }
        if !matches!(kind, FileKind::Image | FileKind::Video) {
            self.close_preview();
            return;
        }
        let ready = self
            .hover_entry
            .as_ref()
            .is_some_and(|(_, since, _)| since.elapsed() >= std::time::Duration::from_secs(2));
        let current = self
            .preview
            .as_ref()
            .is_some_and(|preview| preview.path == path);
        if ready && !current {
            self.start_preview(path, kind, window, cell);
        } else if current && let Some(preview) = &mut self.preview {
            preview.rect = preview_placement(window, cell);
        }
    }

    fn start_preview(&mut self, path: PathBuf, kind: FileKind, window: Rect, cell: Rect) {
        self.close_preview();
        let rect = preview_placement(window, cell);
        match kind {
            FileKind::Image => {
                self.preview = Some(crate::state::HoverPreview {
                    path: path.clone(),
                    rect,
                    texture: None,
                    size: (0, 0),
                    loading: true,
                    cancel: None,
                });
                worker::spawn_preview_image(self.task_tx.clone(), path);
            }
            FileKind::Video => {
                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                self.preview = Some(crate::state::HoverPreview {
                    path: path.clone(),
                    rect,
                    texture: None,
                    size: (0, 0),
                    loading: true,
                    cancel: Some(cancel.clone()),
                });
                worker::spawn_preview_video(self.task_tx.clone(), path, cancel);
            }
            _ => {}
        }
    }
}

/// Hover-preview placement (Qt's `showHoverPreview`): beside the
/// cell when there is room (tall box), above/below otherwise,
/// clamped inside the window.
fn preview_placement(window: Rect, cell: Rect) -> Rect {
    let side_left = cell.center().x > window.center().x;
    let avail_w = if side_left {
        cell.min.x - window.min.x - 12.0
    } else {
        window.max.x - cell.max.x - 12.0
    };
    let beside = avail_w >= 200.0;
    let w = if beside {
        520.0f32.min(avail_w)
    } else {
        480.0f32.min(window.width() - 16.0)
    };
    let h = if beside {
        620.0f32.min(window.height() - 16.0)
    } else {
        360.0f32.min(window.height() - 16.0)
    };
    let (x, y) = if beside {
        (
            if side_left {
                cell.min.x - w - 8.0
            } else {
                cell.max.x + 8.0
            },
            cell.center().y - h / 2.0,
        )
    } else {
        (
            cell.min.x,
            if cell.min.y >= window.min.y + h + 12.0 {
                cell.min.y - h - 4.0
            } else {
                cell.max.y + 4.0
            },
        )
    };
    let x = x.clamp(
        window.min.x + 4.0,
        (window.max.x - w - 4.0).max(window.min.x + 4.0),
    );
    let y = y.clamp(
        window.min.y + 4.0,
        (window.max.y - h - 4.0).max(window.min.y + 4.0),
    );
    Rect::from_min_size(
        eframe::egui::pos2(x, y),
        eframe::egui::vec2(w.max(0.0), h.max(0.0)),
    )
}
