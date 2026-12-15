//! Pointer drags in the list/grid: marquee selection, internal
//! move/copy drags, and the native external drag hand-off.

use std::path::PathBuf;

use eframe::egui::{Align2, Id, Rect, Sense, pos2, vec2};

use aperture_core::settings::ViewMode;

use crate::app::{ApertureApp, Marquee};
use crate::shapes;
use crate::theme::{F_MEDIUM, FONT_BASE, font};
use crate::views::paint_text;

impl ApertureApp {
    pub(super) fn apply_marquee(
        &mut self,
        marquee: &Marquee,
        rect: Rect,
        offset: f32,
        cols: usize,
        cell_w: f32,
        row_h: f32,
    ) {
        let sel = Rect::from_two_pos(marquee.start, marquee.current);
        let mut paths = marquee.base.clone();
        let row0 = (sel.min.y / row_h.max(1.0)).floor() as i64;
        let row1 = (sel.max.y / row_h.max(1.0)).floor() as i64;
        let col0 = (sel.min.x / cell_w.max(1.0)).floor() as i64;
        let col1 = (sel.max.x / cell_w.max(1.0)).floor() as i64;
        let rows = self.visible_count().div_ceil(cols.max(1)) as i64;
        for row in row0.max(0)..=row1.min(rows - 1) {
            for col in col0.max(0)..=col1.min(cols as i64 - 1) {
                let vi = (row as usize) * cols + col as usize;
                if let Some(path) = self.path_at_visible(vi) {
                    paths.insert(path);
                }
            }
        }
        self.selection.paths = paths;
        let _ = (rect, offset);
    }

    pub(super) fn begin_drag(&mut self, vi: usize, pos: eframe::egui::Pos2, ctrl: bool) {
        if !self.is_selected_visible(vi) {
            self.select_single(vi);
        }
        let paths = self.visible_selected_paths();
        if paths.is_empty() {
            return;
        }
        let (label, icon) = self.entry_at_visible(vi).map_or_else(
            || (String::new(), "file-outline".to_string()),
            |ei| {
                (
                    self.listing.name_at(ei),
                    crate::icons::outline(self.listing.entries[ei].icon()).to_string(),
                )
            },
        );
        self.drag = Some(crate::state::DragState {
            paths,
            current: pos,
            copy: ctrl,
            label,
            icon,
        });
    }

    /// Folder entry under `pos` (drop target), if any.
    pub(super) fn folder_at(&self, pos: eframe::egui::Pos2) -> Option<PathBuf> {
        let params = self.view_params?;
        let rect = params.rect;
        if !rect.contains(pos) {
            return None;
        }
        let offset = self.scroll.px.value();
        let vi = match self.settings.view_mode {
            ViewMode::List => ((pos.y - rect.min.y + offset) / params.list_row_h.max(1.0)) as usize,
            ViewMode::Icons => {
                let cols = params.grid_cols.max(1);
                self.cell_at(
                    pos,
                    rect,
                    offset,
                    cols,
                    rect.width() / cols as f32,
                    params.grid_row_h,
                )?
            }
        };
        let ei = self.entry_at_visible(vi)?;
        self.listing.entries[ei]
            .is_dir()
            .then(|| self.listing.path_at(ei))
    }

    pub(super) fn finish_drag(&mut self, ctx: &eframe::egui::Context) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        let copy = ctx.input(|i| i.modifiers.ctrl);
        let target = self.folder_at(drag.current).or_else(|| {
            self.view_params
                .filter(|params| params.rect.contains(drag.current))
                .map(|_| self.listing.path.clone())
        });
        match target {
            Some(dir) => {
                let paths = drag.paths.clone();
                self.spawn_op(
                    if copy { "Copying…" } else { "Moving…" },
                    true,
                    move || {
                        aperture_core::ops::transfer(&paths, &dir, !copy)
                            .map(|created| format!("{} item(s) ready", created.len()))
                            .map_err(|e| e.to_string())
                    },
                );
            }
            None => {
                // Released outside the window. winit/eframe expose no
                // Wayland data-drag (no seat serial is reachable), so
                // fall back to the clipboard: paste works everywhere.
                let uris = drag
                    .paths
                    .iter()
                    .map(|p| format!("file://{}", p.display()))
                    .collect::<Vec<_>>()
                    .join("\n");
                ctx.copy_text(uris);
                self.clipboard = drag.paths.clone();
                self.clipboard_cut = false;
                self.toast = Some(crate::state::Toast::show(
                    "Paths copied — paste in the other app (native drag-out is not available yet)",
                    false,
                ));
            }
        }
    }

    /// Hand the drag to the compositor as a native Wayland data drag
    /// (patched winit's `start_drag_files`, see workspace
    /// `[patch.crates-io]`): the internal drag state ends here and
    /// the compositor owns the pointer until drop/cancel.
    pub(super) fn start_external_drag(&mut self) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        let paths: Vec<String> = drag
            .paths
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        winit::start_drag_files(paths, None);
    }

    pub(super) fn paint_drag_ghost(
        &mut self,
        ui: &eframe::egui::Ui,
        painter: &eframe::egui::Painter,
    ) {
        let Some(drag) = &self.drag else {
            return;
        };
        let label = if drag.paths.len() > 1 {
            format!("{} items", drag.paths.len())
        } else {
            drag.label.clone()
        };
        let icon = drag.icon.clone();
        let current = drag.current;
        let p = self.tokens.palette;
        let ghost =
            Rect::from_min_size(pos2(current.x + 12.0, current.y + 12.0), vec2(190.0, 34.0));
        shapes::chamfer(
            painter,
            ghost,
            shapes::Cuts::BR8,
            p.surface_raised,
            1.0,
            p.accent,
        );
        self.icons.paint(
            painter,
            ui.ctx(),
            &icon,
            pos2(ghost.min.x + 18.0, ghost.center().y),
            16.0,
            p.text,
        );
        let shown = shapes::elide_right(
            painter,
            &label,
            &font(FONT_BASE, F_MEDIUM),
            ghost.width() - 44.0,
        );
        paint_text(
            painter,
            pos2(ghost.min.x + 30.0, ghost.center().y),
            Align2::LEFT_CENTER,
            &shown,
            &font(FONT_BASE, F_MEDIUM),
            p.text,
        );
    }

    /// Rubber-band registration for the grid: started on empty area
    /// so cells (registered later) win on their own rects.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn grid_marquee_start(
        &mut self,
        ui: &mut eframe::egui::Ui,
        child_ui: &eframe::egui::Ui,
        rect: Rect,
        offset: f32,
        cols: usize,
        cell_w: f32,
        row_h: f32,
    ) {
        let marquee_resp =
            child_ui.interact(rect, Id::unique("grid-marquee"), Sense::click_and_drag());
        let pointer = ui.ctx().input(|i| i.pointer.latest_pos());
        if marquee_resp.drag_started_by(eframe::egui::PointerButton::Primary)
            && let Some(pos) = pointer
            && rect.contains(pos)
            && self
                .cell_at(pos, rect, offset, cols, cell_w, row_h)
                .is_none()
        {
            let ctrl = ui.ctx().input(|i| i.modifiers.ctrl);
            let base = if ctrl {
                self.selection.paths.clone()
            } else {
                std::collections::HashSet::new()
            };
            self.marquee = Some(Marquee {
                start: pos2(pos.x - rect.min.x, pos.y - rect.min.y + offset),
                current: pos2(pos.x - rect.min.x, pos.y - rect.min.y + offset),
                ctrl,
                base,
            });
        }
        if let Some(marquee) = &mut self.marquee {
            if let Some(pos) = pointer {
                marquee.current = pos2(pos.x - rect.min.x, pos.y - rect.min.y + offset);
            }
            if marquee_resp.drag_stopped() {
                let moved = (marquee.current - marquee.start).length() > 4.0;
                let ctrl = marquee.ctrl;
                if !moved && !ctrl {
                    self.selection.paths.clear();
                    self.selection.caret = None;
                }
                self.marquee = None;
            }
        }
        if let Some(marquee) = self.marquee.clone() {
            self.apply_marquee(&marquee, rect, offset, cols, cell_w, row_h);
        }
    }
}
