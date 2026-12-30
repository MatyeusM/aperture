//! Windowed icon-grid painting and its pointer interactions.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{Align2, Color32, Id, PointerButton, Rect, Sense, pos2, vec2};

use aperture_core::entry::FileKind;

use crate::app::{ApertureApp, ViewParams};
use crate::shapes;
use crate::state::EditKind;
use crate::theme::{F_MEDIUM, FONT_BASE, font};
use crate::views::{child, paint_text};

use super::{SCROLLBAR_W, intersect};

impl ApertureApp {
    pub(super) fn paint_grid(
        &mut self,
        ui: &mut eframe::egui::Ui,
        mut rect: Rect,
        dt: Duration,
    ) -> bool {
        let row_h = self.grid_row_h();
        let count = self.visible_count();
        let mut cols = self.grid_cols(rect.width());
        let mut rows = count.div_ceil(cols.max(1));
        let mut content_h = rows as f32 * row_h;
        let full_rect = rect;
        if content_h > rect.height() + 0.5 {
            // Reserve the scrollbar strip: columns recompute against
            // the reduced width so cells never slide under it.
            rect = Rect::from_min_max(rect.min, pos2(rect.max.x - SCROLLBAR_W, rect.max.y));
            cols = self.grid_cols(rect.width());
            rows = count.div_ceil(cols.max(1));
            content_h = rows as f32 * row_h;
        }
        let cell_w = if cols > 0 {
            rect.width() / cols as f32
        } else {
            rect.width()
        };
        self.view_params = Some(ViewParams {
            rect,
            list_row_h: self.tokens.row_height,
            grid_row_h: row_h,
            grid_cols: cols,
        });
        let mut unsettled = self.handle_wheel(ui, full_rect, row_h, content_h);
        let child_ui = child(ui, rect);
        // Clip to the content rect: partially-scrolled rows at the
        // edges must not paint over the toolbar/status bar.
        let clipped_painter = child_ui.painter().with_clip_rect(rect);
        let painter = &clipped_painter;
        let p = self.tokens.palette;

        let offset = self
            .scroll
            .px
            .value()
            .clamp(0.0, (content_h - rect.height()).max(0.0));
        let first_row = (offset / row_h).floor() as usize;
        let visible_rows = (rect.height() / row_h).ceil() as usize + 2;
        let visual = (self.settings.icon_size as f32 * 0.72).round();
        let name_font = font(FONT_BASE, F_MEDIUM);
        let size_font = font(FONT_BASE, F_MEDIUM);

        // Rubber-band: registered first so cells (later) win on
        // their own rects; empty-area drags start a marquee.
        let editing_new = matches!(&self.edit, Some(edit) if matches!(edit.kind, EditKind::NewFolder | EditKind::NewFile));
        if !editing_new {
            self.grid_marquee_start(ui, &child_ui, rect, offset, cols, cell_w, row_h);
        }

        let caret = self.selection.caret;
        let mut start_external = false;
        let window_rect = ui.max_rect();
        let mut hovered_entry: Option<(PathBuf, Rect, FileKind)> = None;
        let mut caret_entry: Option<(PathBuf, Rect, FileKind)> = None;
        for row_i in first_row..(first_row + visible_rows).min(rows) {
            for col in 0..cols {
                let vi = row_i * cols + col;
                if vi >= count {
                    break;
                }
                let Some(ei) = self.entry_at_visible(vi) else {
                    continue;
                };
                let entry = self.listing.entries[ei];
                let name = self.listing.name_at(ei);
                let cell = Rect::from_min_size(
                    pos2(
                        rect.min.x + col as f32 * cell_w,
                        rect.min.y + row_i as f32 * row_h - offset,
                    ),
                    vec2(cell_w, row_h),
                );
                let clipped = cell.intersect(rect);
                let selected = self.selection.paths.contains(&self.listing.path_at(ei));
                let is_caret = caret == Some(vi);
                if is_caret {
                    self.caret_rect = Some(clipped);
                }
                let pointer = ui.ctx().input(|i| i.pointer.latest_pos());
                let hovered = pointer.is_some_and(|pos| clipped.contains(pos));
                let editing_this = matches!(&self.edit, Some(edit) if matches!(&edit.kind, EditKind::Rename(p) if p == &self.listing.path_at(ei)));
                if hovered && !editing_this {
                    hovered_entry = Some((self.listing.path_at(ei), cell, entry.kind));
                }
                if is_caret && !editing_this {
                    caret_entry = Some((self.listing.path_at(ei), cell, entry.kind));
                }
                let (f, u) = self.hovers.step(
                    &format!("cell:{}", self.listing.path_at(ei).display()),
                    hovered && !selected && !is_caret && !editing_this,
                    dt,
                    self.tokens.fast_ms,
                );
                unsettled |= u;
                if f > 0.01 {
                    shapes::fill_rect(painter, cell, p.hover_fill(f));
                }
                if selected || is_caret {
                    shapes::chamfer(
                        painter,
                        cell,
                        shapes::Cuts::cell(16.0),
                        if selected {
                            p.selection
                        } else {
                            Color32::TRANSPARENT
                        },
                        if is_caret { 2.0 } else { 1.0 },
                        p.accent,
                    );
                }

                let icon_cx = cell.center().x;
                let thumb_top = cell.min.y + 4.0;
                // Glyph bottoms align on a common baseline 2 units
                // (of the 24-unit viewBox) above the thumb-box
                // bottom — Qt's IconMetrics alignment, measured
                // per glyph from its raster alpha in icons.rs.
                self.icons.paint_baseline(
                    painter,
                    ui.ctx(),
                    crate::icons::outline(entry.icon()),
                    icon_cx,
                    thumb_top + visual - 2.0 * visual / 24.0,
                    visual,
                    p.text,
                );
                let name_top = thumb_top + visual + 12.0;
                let name_w = (cell.width() - 16.0).max(0.0);
                let lines = super::filename::lines(&name, name_w, !entry.is_dir(), |s| {
                    shapes::text_width(painter, s, &name_font)
                });
                if editing_this {
                    self.paint_inline_edit(
                        ui,
                        Rect::from_min_size(pos2(cell.min.x + 8.0, name_top), vec2(name_w, 22.0)),
                    );
                } else {
                    for (i, line) in lines.iter().enumerate() {
                        paint_text(
                            painter,
                            pos2(icon_cx, name_top + 11.0 + i as f32 * 22.0),
                            Align2::CENTER_CENTER,
                            line,
                            &name_font,
                            p.text,
                        );
                    }
                    if lines.len() >= 2 {
                        // Full name via tooltip (QML uses a hover bubble).
                        let resp_probe = child_ui.interact(
                            Rect::from_min_size(
                                pos2(cell.min.x, name_top),
                                vec2(cell.width(), 44.0),
                            ),
                            Id::unique(("cell-name", vi)),
                            Sense::hover(),
                        );
                        resp_probe.on_hover_text(name.clone());
                    }
                }
                let size_text = if entry.is_dir() {
                    match entry.item_count() {
                        Some(n) => format!("{n} items"),
                        None => String::new(),
                    }
                } else {
                    crate::state::format_size(entry.size)
                };
                // Size/count sits on the first free line after the
                // actual name (Qt anchors it to nameText.bottom),
                // not after the reserved two-line box.
                paint_text(
                    painter,
                    pos2(icon_cx, name_top + lines.len() as f32 * 22.0 + 4.0 + 10.0),
                    Align2::CENTER_CENTER,
                    &size_text,
                    &size_font,
                    p.text_muted,
                );

                if editing_this {
                    continue;
                }
                let resp =
                    child_ui.interact(clipped, Id::unique(("cell", vi)), Sense::click_and_drag());
                resp.clone()
                    .on_hover_cursor(eframe::egui::CursorIcon::PointingHand);
                let modifiers = ui.ctx().input(|i| i.modifiers);
                if resp.drag_started_by(PointerButton::Primary) {
                    let pos = pointer.unwrap_or(cell.center());
                    self.begin_drag(vi, pos, modifiers.ctrl);
                }
                if let Some(drag) = &mut self.drag
                    && let Some(pos) = pointer
                {
                    drag.current = pos;
                }
                if self.drag.is_some()
                    && ui.ctx().input(|i| {
                        i.pointer
                            .hover_pos()
                            .is_none_or(|pos| !window_rect.contains(pos))
                    })
                {
                    start_external = true;
                }
                if resp.drag_stopped_by(PointerButton::Primary) {
                    self.finish_drag(ui.ctx());
                }
                if self.drag.is_some() && hovered && entry.is_dir() {
                    shapes::stroke_chamfer(painter, cell, shapes::Cuts::cell(16.0), 2.0, p.accent);
                }
                if resp.double_clicked() {
                    self.selection.caret = Some(vi);
                    self.open_row(vi);
                } else if resp.clicked() {
                    self.click_select(vi, modifiers.ctrl, modifiers.shift);
                }
                if resp.secondary_clicked() {
                    if !self.is_selected_visible(vi) {
                        self.select_single(vi);
                    }
                    if let Some(popup) = self.file_menu(vi, pos2(cell.min.x + 12.0, cell.max.y)) {
                        self.popup = Some(popup);
                    }
                }
            }
        }

        // Marquee overlay paints last, above the cells (Qt z-order):
        // translucent accent fill + border over icons and text.
        if let Some(marquee) = self.marquee.clone() {
            let sel_rect = Rect::from_two_pos(marquee.start, marquee.current);
            let draw = Rect::from_min_max(
                pos2(
                    rect.min.x + sel_rect.min.x,
                    rect.min.y + sel_rect.min.y - offset,
                ),
                pos2(
                    rect.min.x + sel_rect.max.x,
                    rect.min.y + sel_rect.max.y - offset,
                ),
            );
            let clipped = intersect(draw, rect);
            if clipped.width() > 0.0 && clipped.height() > 0.0 {
                let fill = crate::color::with_alpha(p.accent, 0.15);
                shapes::fill_rect(painter, clipped, fill);
                shapes::stroke_chamfer(painter, clipped, shapes::Cuts::NONE, 1.0, p.accent);
            }
        }

        self.update_hover_preview(ui.max_rect(), hovered_entry, caret_entry);
        if start_external {
            self.start_external_drag();
        }
        self.paint_drag_ghost(ui, painter);

        // Phantom cell for new folder/file.
        if editing_new {
            let phantom = Rect::from_min_size(rect.min, vec2(cell_w, row_h));
            shapes::fill_rect(painter, phantom, p.selection);
            let icon = match &self.edit.as_ref().map(|e| &e.kind) {
                Some(EditKind::NewFolder) => "folder-outline",
                _ => "file-outline",
            };
            self.icons.paint_baseline(
                painter,
                ui.ctx(),
                icon,
                phantom.center().x,
                phantom.min.y + 4.0 + visual - 2.0 * visual / 24.0,
                visual,
                p.text,
            );
            self.paint_inline_edit(
                ui,
                Rect::from_min_size(
                    pos2(phantom.min.x + 8.0, phantom.min.y + 4.0 + visual + 12.0),
                    vec2((cell_w - 16.0).max(40.0), 22.0),
                ),
            );
        }

        unsettled |= self.paint_scrollbar(ui, full_rect, content_h, row_h);
        unsettled
    }
}
