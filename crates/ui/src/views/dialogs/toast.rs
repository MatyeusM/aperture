//! Toast notification painting.

use std::time::{Duration, Instant};

use eframe::egui::{Id, Rect, Sense, pos2, vec2};

use crate::app::ApertureApp;
use crate::shapes;
use crate::theme::{F_MEDIUM, FONT_BASE, font};

use super::{measure_wrap, paint_wrap};

impl ApertureApp {
    pub fn paint_toast(&mut self, ui: &mut eframe::egui::Ui, window: Rect) {
        let Some(toast) = self.toast.clone() else {
            return;
        };
        if Instant::now() >= toast.expires {
            self.toast = None;
            return;
        }
        let p = self.tokens.palette;
        let painter = ui.painter();
        let font_id = font(FONT_BASE, F_MEDIUM);
        let max_text_w = (window.width() - 64.0).min(520.0 - 64.0);
        let text_h = measure_wrap(painter, &toast.message, &font_id, max_text_w.max(40.0));
        let text_w =
            shapes::text_width(painter, &toast.message, &font_id).min(max_text_w.max(40.0));
        let w = (text_w + 64.0).min(window.width() - 32.0);
        let h = text_h.max(20.0) + 32.0;
        let toast_rect = Rect::from_min_size(
            pos2(window.center().x - w / 2.0, window.max.y - 16.0 - 30.0 - h),
            vec2(w, h),
        );
        shapes::chamfer(
            painter,
            toast_rect,
            shapes::Cuts::toast(12.0),
            p.surface_raised,
            1.0,
            if toast.error { p.danger } else { p.accent },
        );
        self.icons.paint(
            painter,
            ui.ctx(),
            if toast.error {
                "alert-circle-outline"
            } else {
                "information-outline"
            },
            pos2(toast_rect.min.x + 24.0, toast_rect.center().y),
            18.0,
            if toast.error { p.danger } else { p.accent },
        );
        paint_wrap(
            painter,
            pos2(toast_rect.min.x + 40.0, toast_rect.min.y + 16.0),
            &toast.message,
            &font_id,
            p.text,
            max_text_w.max(40.0),
        );
        let resp = ui.interact(toast_rect, Id::unique("toast"), Sense::CLICK);
        if resp.clicked() {
            self.toast = None;
        }
        if resp.hovered() {
            // Errors stay until read; hovering pauses expiry.
            if self
                .toast
                .as_mut()
                .is_some_and(|t| Instant::now() < t.expires)
            {
                let ttl = if toast.error { 10_000 } else { 3_400 };
                if let Some(t) = &mut self.toast {
                    t.expires = Instant::now() + Duration::from_millis(ttl);
                }
            }
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
    }
}
