//! Wheel handling, the scrollbar, grid geometry, and caret
//! visibility paging shared by the list/grid views.

use eframe::egui::{Event, Id, MouseWheelUnit, Rect, Sense, pos2, vec2};

use aperture_core::settings::ViewMode;

use crate::app::ApertureApp;
use crate::shapes;

use super::SCROLLBAR_W;

impl ApertureApp {
    /// Wheel → whole-row snap steps (shared by list and grid).
    /// Returns true while the snap animation is unsettled.
    pub fn handle_wheel(
        &mut self,
        ui: &eframe::egui::Ui,
        rect: Rect,
        row_h: f32,
        content_h: f32,
    ) -> bool {
        if std::mem::take(&mut self.scroll_to_reveal) {
            self.ensure_caret_visible();
        }
        let events = ui.ctx().input(|i| {
            i.events
                .iter()
                .filter_map(|event| match event {
                    Event::MouseWheel { delta, unit, .. } => Some((*delta, *unit)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        let pointer_in = ui
            .ctx()
            .input(|i| i.pointer.latest_pos().is_some_and(|pos| rect.contains(pos)));
        if pointer_in {
            for (delta, unit) in events {
                let rows = match unit {
                    MouseWheelUnit::Line => delta.y,
                    MouseWheelUnit::Point => delta.y / row_h.max(1.0),
                    MouseWheelUnit::Page => delta.y * (rect.height() / row_h.max(1.0)),
                };
                // Wheel up (positive delta) scrolls up.
                self.scroll.wheel_accum -= rows;
                let steps = self.scroll.wheel_accum.trunc() as i32;
                if steps != 0 {
                    self.scroll.wheel_accum -= steps as f32;
                    let max_px = (content_h - rect.height()).max(0.0);
                    self.scroll
                        .scroll_rows(steps, row_h, max_px, self.tokens.duration(110));
                }
            }
        }
        !self.scroll.px.settled()
    }

    pub(super) fn paint_scrollbar(
        &mut self,
        ui: &eframe::egui::Ui,
        rect: Rect,
        content_h: f32,
        row_h: f32,
    ) -> bool {
        if content_h <= rect.height() + 0.5 {
            return false;
        }
        let p = self.tokens.palette;
        let painter = ui.painter();
        let track = Rect::from_min_size(
            pos2(rect.max.x - SCROLLBAR_W, rect.min.y),
            vec2(SCROLLBAR_W, rect.height()),
        );
        let thumb_h = (rect.height() * rect.height() / content_h).clamp(24.0, rect.height());
        let max_px = content_h - rect.height();
        let frac = if max_px > 0.0 {
            self.scroll.px.value() / max_px
        } else {
            0.0
        };
        let thumb_y = rect.min.y + frac * (rect.height() - thumb_h);
        shapes::fill_rect(
            painter,
            Rect::from_min_size(pos2(track.min.x, thumb_y), vec2(SCROLLBAR_W, thumb_h)),
            p.border,
        );
        let resp = ui.interact(track, Id::unique("scrollbar"), Sense::click_and_drag());
        if (resp.clicked() || resp.dragged())
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let new_frac = ((pos.y - rect.min.y) / rect.height().max(1.0)).clamp(0.0, 1.0);
            let row = (new_frac * max_px / row_h.max(1.0)).round() as usize;
            self.scroll.snap_to_row(row, row_h, max_px);
        }
        false
    }

    pub fn grid_cols(&self, width: f32) -> usize {
        let min_cell = self.settings.icon_size as f32 + 72.0;
        ((width / min_cell.max(1.0)).floor() as usize).max(1)
    }

    /// Uniform grid row height: two-line name box (the QML rows grow
    /// to the tallest wrapped name; the windowed spike caps names at
    /// two lines so row maths stays O(1) per row).
    pub fn grid_row_h(&self) -> f32 {
        let visual = (self.settings.icon_size as f32 * 0.72).round();
        4.0 + visual + 12.0 + 44.0 + 4.0 + 20.0 + 4.0
    }

    pub(super) fn cell_at(
        &self,
        pos: eframe::egui::Pos2,
        rect: Rect,
        offset: f32,
        cols: usize,
        cell_w: f32,
        row_h: f32,
    ) -> Option<usize> {
        if !rect.contains(pos) {
            return None;
        }
        let col = ((pos.x - rect.min.x) / cell_w.max(1.0)) as usize;
        let row = ((pos.y - rect.min.y + offset) / row_h.max(1.0)) as usize;
        if col >= cols {
            return None;
        }
        let vi = row * cols + col;
        (vi < self.visible_count()).then_some(vi)
    }

    /// Reuse the browser hit test when the popup's outside widget owns the click.
    pub(crate) fn folder_menu_at(
        &self,
        pos: eframe::egui::Pos2,
    ) -> Option<(usize, eframe::egui::Pos2)> {
        let params = self.view_params?;
        let rect = params.rect;
        let mode = self.settings.view_mode;
        let cols = match mode {
            ViewMode::List => 1,
            ViewMode::Icons => params.grid_cols.max(1),
        };
        let row_h = params.row_h_for(mode);
        let cell_w = rect.width() / cols as f32;
        let content_h = self.visible_count().div_ceil(cols) as f32 * row_h;
        let offset = self
            .scroll
            .px
            .value()
            .clamp(0.0, (content_h - rect.height()).max(0.0));
        let vi = self.cell_at(pos, rect, offset, cols, cell_w, row_h)?;
        let anchor = pos2(
            rect.min.x + (vi % cols) as f32 * cell_w + 12.0,
            rect.min.y + (vi / cols + 1) as f32 * row_h - offset,
        );
        Some((vi, anchor))
    }

    /// Keep the caret row inside the viewport (keyboard moves).
    pub fn ensure_caret_visible(&mut self) {
        let Some(params) = self.view_params else {
            return;
        };
        let Some(caret) = self.selection.caret else {
            return;
        };
        let (row, row_h, content_rows) = match self.settings.view_mode {
            ViewMode::List => (caret, params.list_row_h, self.visible_count()),
            ViewMode::Icons => (
                caret / params.grid_cols.max(1),
                params.grid_row_h,
                self.visible_count().div_ceil(params.grid_cols.max(1)),
            ),
        };
        let content_h = content_rows as f32 * row_h;
        let max_px = (content_h - params.rect.height()).max(0.0);
        self.scroll
            .ensure_visible(row, row_h, params.rect.height(), max_px);
    }

    pub fn page_delta(&self, direction: i32) -> i32 {
        let Some(params) = self.view_params else {
            return direction;
        };
        let row_h = params.row_h_for(self.settings.view_mode);
        let rows_visible = ((params.rect.height() / row_h.max(1.0)) as i32 - 1).max(1);
        match self.settings.view_mode {
            ViewMode::List => direction * rows_visible,
            ViewMode::Icons => direction * rows_visible * params.grid_cols.max(1) as i32,
        }
    }
}
