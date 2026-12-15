//! Browser page chrome: toolbar row, loading rule, sidebar +
//! content layout, empty/error/waiting states, OS-drop highlight,
//! and the hover-preview overlay.

use std::time::Duration;

use eframe::egui::{Align2, Color32, Rect, pos2, vec2};

use aperture_core::settings::ViewMode;

use crate::app::ApertureApp;
use crate::shapes;
use crate::state::EditKind;
use crate::theme::{F_MEDIUM, F_SEMIBOLD, FONT_BASE, FONT_XL, font};
use crate::views::paint_text;
use crate::views::statusbar::STATUS_H;
use crate::views::toolbar::TOOLBAR_H;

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
}
