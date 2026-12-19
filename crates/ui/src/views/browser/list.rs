//! Windowed list view painting and its pointer interactions.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{Align2, Color32, Id, PointerButton, Rect, Sense, pos2, vec2};

use aperture_core::entry::FileKind;

use crate::app::{ApertureApp, ViewParams};
use crate::shapes;
use crate::state::EditKind;
use crate::theme::{F_MEDIUM, FONT_BASE, font};
use crate::views::{child, paint_text};

use super::{SCROLLBAR_W, truncated_name};

impl ApertureApp {
    pub(super) fn paint_list(
        &mut self,
        ui: &mut eframe::egui::Ui,
        mut rect: Rect,
        dt: Duration,
    ) -> bool {
        let row_h = self.tokens.row_height;
        let count = self.visible_count();
        let content_h = count as f32 * row_h;
        let full_rect = rect;
        if content_h > rect.height() + 0.5 {
            rect = Rect::from_min_max(rect.min, pos2(rect.max.x - SCROLLBAR_W, rect.max.y));
        }
        self.view_params = Some(ViewParams {
            rect,
            list_row_h: row_h,
            grid_row_h: self.grid_row_h(),
            grid_cols: self.grid_cols(rect.width()),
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
        let first = (offset / row_h).floor() as usize;
        let visible_rows = (rect.height() / row_h).ceil() as usize + 2;
        let compact = rect.width() < 900.0;
        let show_kind = rect.width() >= 1000.0;
        let name_font = font(FONT_BASE, F_MEDIUM);
        let meta_font = font(FONT_BASE, F_MEDIUM);

        // Empty-area right-click menu (registered first; rows win on
        // their own rects).
        let empty_resp = child_ui.interact(rect, Id::unique("list-empty"), Sense::CLICK);
        if empty_resp.secondary_clicked()
            && !matches!(&self.edit, Some(edit) if matches!(edit.kind, EditKind::NewFolder | EditKind::NewFile))
        {
            self.popup = Some(self.empty_menu(pos2(rect.min.x + 12.0, rect.min.y + 12.0)));
            // Anchor at the pointer when available.
            if let Some(pos) = ui.ctx().input(|i| i.pointer.latest_pos())
                && let Some(popup) = &mut self.popup
            {
                popup.pos = pos;
            }
        }

        let caret = self.selection.caret;
        let mut start_external = false;
        let window_rect = ui.max_rect();
        let mut hovered_entry: Option<(PathBuf, Rect, FileKind)> = None;
        let mut caret_entry: Option<(PathBuf, Rect, FileKind)> = None;
        for vi in first..(first + visible_rows).min(count) {
            let Some(ei) = self.entry_at_visible(vi) else {
                break;
            };
            let y = rect.min.y + vi as f32 * row_h - offset;
            let row = Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), row_h));
            let clipped = row.intersect(rect);
            let entry = self.listing.entries[ei];
            let name = self.listing.name_at(ei);
            let selected = self.selection.paths.contains(&self.listing.path_at(ei));
            let is_caret = caret == Some(vi);
            if is_caret {
                self.caret_rect = Some(clipped);
            }
            let pointer = ui.ctx().input(|i| i.pointer.latest_pos());
            let hovered = pointer.is_some_and(|pos| clipped.contains(pos));
            let editing_this = matches!(&self.edit, Some(edit) if matches!(&edit.kind, EditKind::Rename(p) if p == &self.listing.path_at(ei)));
            if hovered && !editing_this {
                hovered_entry = Some((self.listing.path_at(ei), row, entry.kind));
            }
            if is_caret && !editing_this {
                caret_entry = Some((self.listing.path_at(ei), row, entry.kind));
            }
            let (f, u) = self.hovers.step(
                &format!("row:{}", self.listing.path_at(ei).display()),
                hovered && !selected && !editing_this,
                dt,
                self.tokens.fast_ms,
            );
            unsettled |= u;

            let bg = if selected {
                p.selection
            } else if f > 0.01 {
                p.hover_fill(f)
            } else {
                Color32::TRANSPARENT
            };
            shapes::fill_rect(painter, row, bg);
            if is_caret {
                shapes::fill_rect(
                    painter,
                    Rect::from_min_size(row.min, vec2(3.0, row_h)),
                    p.accent,
                );
            }

            let icon_rect_cx = row.min.x + 8.0 + 10.0;
            self.icons.paint(
                painter,
                ui.ctx(),
                crate::icons::outline(entry.icon()),
                pos2(icon_rect_cx, row.center().y),
                20.0,
                p.text,
            );
            let name_x = row.min.x + 8.0 + 20.0 + 8.0;
            if editing_this {
                self.paint_inline_edit(
                    ui,
                    Rect::from_min_size(
                        pos2(name_x, row.center().y - 11.0),
                        vec2((row.width() - (name_x - row.min.x) - 8.0).max(40.0), 22.0),
                    ),
                );
            } else {
                // Columns (right-aligned size/count, modified, kind).
                let mut name_max = row.max.x - 8.0 - name_x;
                let mut right_x = row.max.x - 8.0;
                if show_kind {
                    right_x -= 110.0 + 8.0;
                    name_max -= 110.0 + 8.0;
                }
                if !compact {
                    right_x -= 140.0 + 8.0;
                    name_max -= 140.0 + 8.0;
                    right_x -= 80.0 + 8.0;
                    name_max -= 80.0 + 8.0;
                }
                let name_max = name_max.max(0.0);
                let truncated = shapes::text_width(painter, &name, &name_font) > name_max;
                let shown = shapes::elide_right(painter, &name, &name_font, name_max);
                paint_text(
                    painter,
                    pos2(name_x, row.center().y),
                    Align2::LEFT_CENTER,
                    &shown,
                    &name_font,
                    p.text,
                );
                if !compact {
                    let size_text = if entry.is_dir() {
                        match entry.item_count() {
                            Some(n) => format!("{n} items"),
                            None => String::new(),
                        }
                    } else {
                        crate::state::format_size(entry.size)
                    };
                    let size_rect =
                        Rect::from_min_size(pos2(right_x + 8.0, row.min.y), vec2(80.0, row_h));
                    paint_text(
                        painter,
                        pos2(size_rect.max.x, row.center().y),
                        Align2::RIGHT_CENTER,
                        &size_text,
                        &meta_font,
                        p.text_muted,
                    );
                    let mod_rect_x = right_x + 8.0 + 80.0 + 8.0;
                    let modified = aperture_core::entry::format_modified(entry.modified());
                    let mod_shown = shapes::elide_right(painter, &modified, &meta_font, 140.0);
                    paint_text(
                        painter,
                        pos2(mod_rect_x, row.center().y),
                        Align2::LEFT_CENTER,
                        &mod_shown,
                        &meta_font,
                        p.text_muted,
                    );
                    if show_kind {
                        let kind_x = mod_rect_x + 140.0 + 8.0;
                        let kind_shown =
                            shapes::elide_right(painter, entry.description(), &meta_font, 110.0);
                        paint_text(
                            painter,
                            pos2(kind_x, row.center().y),
                            Align2::LEFT_CENTER,
                            &kind_shown,
                            &meta_font,
                            p.text_muted,
                        );
                    }
                    let _ = truncated;
                }
            }

            if editing_this {
                continue;
            }
            let resp = child_ui.interact(clipped, Id::unique(("row", vi)), Sense::click_and_drag());
            resp.clone()
                .on_hover_cursor(eframe::egui::CursorIcon::PointingHand);
            if truncated_name(painter, &name, &name_font, row, name_x) {
                resp.clone().on_hover_text(name.clone());
            }
            let modifiers = ui.ctx().input(|i| i.modifiers);
            if resp.drag_started_by(PointerButton::Primary) {
                let pos = pointer.unwrap_or(row.center());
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
                shapes::stroke_chamfer(painter, row, shapes::Cuts::NONE, 2.0, p.accent);
            }
            if resp.double_clicked() {
                self.selection.caret = Some(vi);
                self.open_row(vi);
            } else if resp.clicked() {
                self.click_select(vi, modifiers.ctrl, modifiers.shift);
                self.scroll.target_row = (self.scroll.px.value() / row_h).round() as i32;
            }
            if resp.secondary_clicked() {
                if !self.is_selected_visible(vi) {
                    self.select_single(vi);
                }
                if let Some(popup) = self.file_menu(vi, pos2(row.min.x + 12.0, row.max.y)) {
                    self.popup = Some(popup);
                }
            }
        }

        self.update_hover_preview(ui.max_rect(), hovered_entry, caret_entry);
        if start_external {
            self.start_external_drag();
        }
        self.paint_drag_ghost(ui, painter);

        // Phantom row for new folder/file.
        if matches!(&self.edit, Some(edit) if matches!(edit.kind, EditKind::NewFolder | EditKind::NewFile))
        {
            let phantom = Rect::from_min_size(rect.min, vec2(rect.width(), row_h));
            shapes::fill_rect(painter, phantom, p.selection);
            let icon = match &self.edit.as_ref().map(|e| &e.kind) {
                Some(EditKind::NewFolder) => "folder-outline",
                _ => "file-outline",
            };
            self.icons.paint(
                painter,
                ui.ctx(),
                icon,
                pos2(phantom.min.x + 18.0, phantom.center().y),
                20.0,
                p.text,
            );
            self.paint_inline_edit(
                ui,
                Rect::from_min_size(
                    pos2(phantom.min.x + 36.0, phantom.center().y - 11.0),
                    vec2((phantom.width() - 44.0).max(40.0), 22.0),
                ),
            );
        }

        unsettled |= self.paint_scrollbar(ui, full_rect, content_h, row_h);
        unsettled
    }
}
