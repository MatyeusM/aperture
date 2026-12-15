//! Browser page: toolbar, loading rule, sidebar + content (list or
//! icons), status bar. Content views are windowed: only rows/cells
//! intersecting the viewport at the animated scroll offset are ever
//! painted, and wheel input accumulates into whole-row snap targets
//! — the QML views' behaviour without delegate objects.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{
    Align2, Color32, Event, Frame, Id, Key, MouseWheelUnit, PointerButton, Rect, Sense, TextEdit,
    pos2, vec2,
};

use aperture_core::entry::FileKind;
use aperture_core::settings::ViewMode;

use crate::app::{ApertureApp, Marquee, ViewParams};
use crate::shapes;
use crate::state::EditKind;
use crate::theme::{F_MEDIUM, F_SEMIBOLD, FONT_BASE, FONT_XL, font};
use crate::views::statusbar::STATUS_H;
use crate::views::toolbar::TOOLBAR_H;
use crate::views::{child, paint_text};

/// Width reserved for the scrollbar when content overflows: the
/// drawable area shrinks by this much so the scrollbar never
/// paints over selection markers at the right edge.
const SCROLLBAR_W: f32 = 4.0;

impl ApertureApp {
    pub fn paint_browser(&mut self, ui: &mut eframe::egui::Ui, rect: Rect, dt: Duration) -> bool {
        let p = self.tokens.palette;
        {
            let painter = ui.painter();
            shapes::fill_rect(painter, rect, p.background);
        }

        let mut unsettled = false;
        // Toolbar.
        let toolbar_rect = Rect::from_min_size(rect.min, vec2(rect.width(), TOOLBAR_H));
        unsettled |= self.paint_toolbar(ui, toolbar_rect, dt);

        // Loading rule under the toolbar (grey track always; accent
        // sweep only while loading, after the 150 ms quiet window).
        let painter = ui.painter();
        let rule = Rect::from_min_size(
            pos2(rect.min.x, rect.min.y + TOOLBAR_H),
            vec2(rect.width(), 2.0),
        );
        shapes::fill_rect(painter, rule, p.border);
        if self.listing.show_loading_bar() {
            let t = ui.ctx().input(|i| i.time) as f32;
            let sw = rule.width() / 3.0;
            let phase = (t / 0.9).fract();
            let sx = rule.min.x - sw + phase * (rule.width() + sw);
            let visible = Rect::from_min_max(
                pos2(sx.max(rule.min.x), rule.min.y),
                pos2((sx + sw).min(rule.max.x), rule.max.y),
            );
            if visible.width() > 0.0 {
                shapes::fill_rect(painter, visible, p.accent);
            }
            if self.tokens.animations {
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
            unsettled = true;
        }

        // Middle: sidebar + content.
        let middle_top = rect.min.y + TOOLBAR_H + 2.0;
        let status_rect = Rect::from_min_size(
            pos2(rect.min.x, rect.max.y - STATUS_H),
            vec2(rect.width(), STATUS_H),
        );
        let middle = Rect::from_min_max(
            pos2(rect.min.x, middle_top),
            pos2(rect.max.x, status_rect.min.y),
        );
        if !self.tokens.animations {
            self.sidebar_px.snap(if self.settings.sidebar_visible {
                self.tokens.sidebar_width
            } else {
                0.0
            });
        }
        let sidebar_w = self.sidebar_px.value().clamp(0.0, middle.width());
        if sidebar_w > 0.5 {
            let sidebar_rect = Rect::from_min_size(middle.min, vec2(sidebar_w, middle.height()));
            unsettled |= self.paint_sidebar(ui, sidebar_rect, dt);
            if !self.sidebar_px.settled() {
                unsettled = true;
            }
        }
        let content = Rect::from_min_max(pos2(middle.min.x + sidebar_w, middle.min.y), middle.max);

        // Click-away closes the path editor (content presses only;
        // toolbar/sidebar presses keep their own meaning).
        if self.path_editing
            && ui.ctx().input(|i| {
                i.pointer.primary_pressed()
                    && i.pointer
                        .latest_pos()
                        .is_some_and(|pos| content.contains(pos))
            })
        {
            self.cancel_path_edit();
        }

        unsettled |= self.paint_content(ui, content, dt);
        // OS drag hovering over the window: accent frame + label
        // (Qt's dropHighlight), above the content.
        if self.drop_hover {
            let painter = ui.painter();
            let frame_rect = content.shrink(4.0);
            shapes::stroke_chamfer(painter, frame_rect, shapes::Cuts::NONE, 2.0, p.accent);
            paint_text(
                painter,
                pos2(content.center().x, content.max.y - 24.0),
                Align2::CENTER_CENTER,
                "Release to copy",
                &font(FONT_BASE, crate::theme::F_SEMIBOLD),
                p.accent,
            );
        }
        unsettled |= self.paint_statusbar(ui, status_rect, dt);
        // Hover preview above everything in the browser page:
        // accent frame, image/video fitted inside, click-through.
        if let Some(preview) = &self.preview {
            let painter = ui.painter();
            shapes::chamfer(
                painter,
                preview.rect,
                shapes::Cuts::NONE,
                p.surface_raised,
                2.0,
                p.accent,
            );
            match &preview.texture {
                Some(texture) if preview.size.0 > 0 && preview.size.1 > 0 => {
                    let inner = preview.rect.shrink(6.0);
                    let aspect = preview.size.0 as f32 / preview.size.1 as f32;
                    let (w, h) = if inner.width() / inner.height() > aspect {
                        (inner.height() * aspect, inner.height())
                    } else {
                        (inner.width(), inner.width() / aspect)
                    };
                    let fit = Rect::from_center_size(inner.center(), vec2(w, h));
                    painter.image(
                        texture.id(),
                        fit,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                _ => {
                    paint_text(
                        painter,
                        preview.rect.center(),
                        Align2::CENTER_CENTER,
                        "Loading preview…",
                        &font(FONT_BASE, F_MEDIUM),
                        p.text_muted,
                    );
                }
            }
        }
        unsettled
    }

    fn paint_content(&mut self, ui: &mut eframe::egui::Ui, rect: Rect, dt: Duration) -> bool {
        // Error state replaces the content.
        if self.listing.loaded
            && !self.listing.loading
            && let Some(error) = self.listing.error.clone()
        {
            self.paint_error(ui, rect, &error);
            return false;
        }

        let mut unsettled = match self.settings.view_mode {
            ViewMode::List => self.paint_list(ui, rect, dt),
            ViewMode::Icons => self.paint_grid(ui, rect, dt),
        };

        if self.listing.loaded && !self.listing.loading && self.visible_count() == 0 {
            unsettled |= self.paint_empty(ui, rect, dt);
        }
        if self.listing.waiting_for_drive() {
            unsettled |= self.paint_waiting(ui, rect, dt);
        }
        unsettled
    }

    fn paint_error(&mut self, ui: &mut eframe::egui::Ui, rect: Rect, error: &str) {
        let p = self.tokens.palette;
        let painter = ui.painter();
        shapes::fill_rect(painter, rect, p.background);
        let center = rect.center();
        self.icons.paint(
            painter,
            ui.ctx(),
            "alert-circle-outline",
            pos2(center.x, center.y - 60.0),
            44.0,
            p.danger,
        );
        let max_w = (rect.width() - 64.0).min(480.0);
        let lines = shapes::wrap_two_lines(painter, error, &font(FONT_BASE, F_MEDIUM), max_w);
        for (i, line) in lines.iter().enumerate() {
            paint_text(
                painter,
                pos2(center.x, center.y - 16.0 + i as f32 * 22.0),
                Align2::CENTER_CENTER,
                line,
                &font(FONT_BASE, F_MEDIUM),
                p.text,
            );
        }
        let btn = Rect::from_center_size(pos2(center.x, center.y + 52.0), vec2(110.0, 36.0));
        if self
            .text_button(ui, btn, "Retry", true, false, true)
            .clicked()
        {
            self.reload_quiet();
        }
    }

    fn paint_empty(&mut self, ui: &mut eframe::egui::Ui, rect: Rect, _dt: Duration) -> bool {
        let p = self.tokens.palette;
        let painter = ui.painter();
        let center = rect.center();
        self.icons.paint(
            painter,
            ui.ctx(),
            "folder-open-outline",
            pos2(center.x, center.y - 54.0),
            48.0,
            p.text_muted,
        );
        paint_text(
            painter,
            pos2(center.x, center.y - 6.0),
            Align2::CENTER_CENTER,
            "This folder is empty",
            &font(FONT_XL, crate::theme::F_SEMIBOLD),
            p.text,
        );
        let has_hidden = self.listing.hidden_count > 0;
        let total_w = 150.0 + if has_hidden { 12.0 + 170.0 } else { 0.0 };
        let y = center.y + 34.0;
        let new_btn = Rect::from_min_size(pos2(center.x - total_w / 2.0, y), vec2(150.0, 36.0));
        if self
            .text_button(ui, new_btn, "New folder", true, false, true)
            .clicked()
        {
            self.edit = Some(crate::state::InlineEdit {
                kind: EditKind::NewFolder,
                text: String::new(),
                focus_requested: true,
            });
        }
        if has_hidden {
            let b = Rect::from_min_size(
                pos2(center.x - total_w / 2.0 + 150.0 + 12.0, y),
                vec2(170.0, 36.0),
            );
            if self
                .text_button(ui, b, "Show hidden files", false, false, true)
                .clicked()
            {
                self.toggle_hidden();
            }
        }
        false
    }

    fn paint_waiting(&mut self, ui: &mut eframe::egui::Ui, rect: Rect, _dt: Duration) -> bool {
        let p = self.tokens.palette;
        let painter = ui.painter();
        let font_id = font(FONT_BASE, F_MEDIUM);
        let label = "Waiting for drive…";
        let text_w = shapes::text_width(painter, label, &font_id);
        let w = text_w + 16.0 * 2.0 + 60.0;
        let chip = Rect::from_min_size(
            pos2(rect.max.x - 12.0 - w, rect.min.y + 12.0),
            vec2(w, 40.0),
        );
        shapes::chamfer(
            painter,
            chip,
            shapes::Cuts::toast(12.0),
            p.surface_raised,
            1.0,
            p.border,
        );
        paint_text(
            painter,
            pos2(chip.min.x + 16.0, chip.center().y),
            Align2::LEFT_CENTER,
            label,
            &font_id,
            p.text,
        );
        let cancel = Rect::from_min_size(
            pos2(chip.max.x - 16.0 - 56.0, chip.center().y - 14.0),
            vec2(56.0, 28.0),
        );
        let resp =
            self.flat_text_button(ui, cancel, "Cancel", p.accent, &font(FONT_BASE, F_SEMIBOLD));
        if resp.clicked() {
            self.generation += 1; // discard the in-flight scan
            self.listing.loading = false;
            self.listing.streaming = false;
            self.listing.load_started = None;
        }
        false
    }

    /// Wheel → whole-row snap steps (shared by list and grid).
    /// Returns true while the snap animation is unsettled.
    pub fn handle_wheel(
        &mut self,
        ui: &eframe::egui::Ui,
        rect: Rect,
        row_h: f32,
        content_h: f32,
    ) -> bool {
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

    fn paint_scrollbar(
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

    fn paint_list(&mut self, ui: &mut eframe::egui::Ui, mut rect: Rect, dt: Duration) -> bool {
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

        self.update_hover_preview(ui.max_rect(), hovered_entry);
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

    fn paint_grid(&mut self, ui: &mut eframe::egui::Ui, mut rect: Rect, dt: Duration) -> bool {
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

        let caret = self.selection.caret;
        let mut start_external = false;
        let window_rect = ui.max_rect();
        let mut hovered_entry: Option<(PathBuf, Rect, FileKind)> = None;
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
                let lines = shapes::wrap_two_lines(painter, &name, &name_font, name_w);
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
                    if lines.len() >= 2 && shapes::text_width(painter, &name, &name_font) > name_w {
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

        self.update_hover_preview(ui.max_rect(), hovered_entry);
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

    fn paint_inline_edit(&mut self, ui: &mut eframe::egui::Ui, rect: Rect) {
        let p = self.tokens.palette;
        let Some(edit) = &mut self.edit else {
            return;
        };
        let text_id = Id::unique("inline-edit");
        if edit.focus_requested {
            ui.ctx().memory_mut(|m| m.request_focus(text_id));
            edit.focus_requested = false;
        }
        let mut child_ui = child(ui, rect);
        let painter = ui.painter();
        let is_new = matches!(edit.kind, EditKind::NewFolder | EditKind::NewFile);
        if is_new {
            shapes::fill_rect(painter, rect, p.surface);
            shapes::stroke_chamfer(painter, rect, shapes::Cuts::NONE, 1.0, p.border);
        }
        let text_edit = TextEdit::singleline(&mut edit.text)
            .id(text_id)
            .desired_width(rect.width())
            .font(font(FONT_BASE, F_MEDIUM))
            .text_color(p.text)
            .frame(Frame::NONE);
        let resp = child_ui.add(text_edit);
        if resp.gained_focus() {
            // Rename selects the stem; new-file/folder start empty.
            let range = match &edit.kind {
                EditKind::Rename(_) => {
                    let stem_len = edit
                        .text
                        .rsplit_once('.')
                        .map_or(edit.text.chars().count(), |(stem, _)| stem.chars().count());
                    eframe::egui::text_selection::CCursorRange::two(
                        eframe::egui::text::CCursor::new(0),
                        eframe::egui::text::CCursor::new(stem_len),
                    )
                }
                _ => eframe::egui::text_selection::CCursorRange::select_all_str(&edit.text.clone()),
            };
            crate::views::select_text_range(ui.ctx(), text_id, range);
        }
        if !is_new {
            // Accent underline (QML rename field).
            shapes::fill_rect(
                painter,
                Rect::from_min_max(
                    pos2(rect.min.x, rect.max.y - 5.0),
                    pos2(rect.max.x, rect.max.y - 3.0),
                ),
                p.focus,
            );
        } else {
            let border = if resp.has_focus() { p.focus } else { p.border };
            shapes::stroke_chamfer(painter, rect, shapes::Cuts::NONE, 1.0, border);
        }
        let enter = ui.ctx().input(|i| i.key_pressed(Key::Enter));
        let escape = ui.ctx().input(|i| i.key_pressed(Key::Escape));
        // As in the path editor: Enter surrenders focus first.
        let was_focused = resp.has_focus() || resp.lost_focus();
        if escape && was_focused {
            self.edit = None;
            ui.ctx().memory_mut(|m| m.surrender_focus(text_id));
        } else if enter && was_focused {
            self.commit_edit();
        } else if resp.lost_focus() && self.edit.is_some() {
            // Clicking away cancels (QML behaviour for editors).
            self.edit = None;
        }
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

    fn cell_at(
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

    fn apply_marquee(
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

    fn begin_drag(&mut self, vi: usize, pos: eframe::egui::Pos2, ctrl: bool) {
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
    fn folder_at(&self, pos: eframe::egui::Pos2) -> Option<PathBuf> {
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

    fn finish_drag(&mut self, ctx: &eframe::egui::Context) {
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
    fn start_external_drag(&mut self) {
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

    fn paint_drag_ghost(&mut self, ui: &eframe::egui::Ui, painter: &eframe::egui::Painter) {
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

fn truncated_name(
    painter: &eframe::egui::Painter,
    name: &str,
    font_id: &eframe::egui::FontId,
    row: Rect,
    name_x: f32,
) -> bool {
    shapes::text_width(painter, name, font_id) > (row.max.x - 8.0 - name_x)
}

fn intersect(a: Rect, b: Rect) -> Rect {
    Rect::from_min_max(
        pos2(a.min.x.max(b.min.x), a.min.y.max(b.min.y)),
        pos2(a.max.x.min(b.max.x), a.max.y.min(b.max.y)),
    )
}
