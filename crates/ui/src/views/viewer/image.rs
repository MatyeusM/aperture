//! Image viewer tab: fit/zoom/pan canvas and prev/next stepping.

use std::path::Path;
use std::time::Duration;

use eframe::egui::{
    Align2, Color32, Event, PointerButton, Pos2, Rect, Sense, TextureId, pos2, vec2,
};

use crate::app::ApertureApp;
use crate::shapes;
use crate::theme::{F_MEDIUM, F_SEMIBOLD, FONT_BASE, FONT_SM, font};
use crate::views::paint_text;

use super::VIEWER_BAR_H;

mod step;
mod zoom;

use zoom::viewer_zoom_clamp;

impl ApertureApp {
    // -- image viewer --------------------------------------------------

    fn viewer_fit_scale(&self, canvas: Rect) -> f32 {
        let (w, h) = self.viewer_size;
        if w == 0 || h == 0 {
            return 1.0;
        }
        (canvas.width() / w as f32).min(canvas.height() / h as f32)
    }

    pub fn viewer_zoom_current(&self, canvas: Rect) -> f32 {
        let fit = self.viewer_fit_scale(canvas);
        // Clamp the stored zoom for display too: a window resize
        // can grow the fit scale past a previously stored zoom.
        match self.viewer_zoom {
            None => fit,
            Some(z) => viewer_zoom_clamp(fit, z, z),
        }
    }

    /// Apply a zoom change from `prev` to `next`. Reaching the fit
    /// scale (when fit is the minimum, i.e. fit <= 100%) returns to
    /// fit mode: no stored zoom and a centred image. `anchor` keeps
    /// the pointed-at image point stationary (wheel zoom).
    fn apply_viewer_zoom(&mut self, canvas: Rect, prev: f32, next: f32, anchor: Option<Pos2>) {
        let fit = self.viewer_fit_scale(canvas);
        let s = viewer_zoom_clamp(fit, prev, next);
        if fit <= 1.0 && s <= fit {
            self.viewer_zoom = None;
            self.viewer_pan = eframe::egui::Vec2::ZERO;
            return;
        }
        self.viewer_zoom = Some(s);
        if let Some(pos) = anchor {
            let center = canvas.center() + self.viewer_pan;
            let before = (pos - center) / prev;
            self.viewer_pan = pos - before * s - canvas.center();
        }
    }

    pub fn paint_image_viewer(
        &mut self,
        ui: &mut eframe::egui::Ui,
        rect: Rect,
        path: &Path,
        dt: Duration,
    ) -> bool {
        let _ = dt;
        let p = self.tokens.palette;
        let painter = ui.painter();
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), VIEWER_BAR_H));
        shapes::fill_rect(painter, bar, p.surface);
        let cy = bar.center().y;
        let btn = 32.0;
        let mut x = bar.min.x + 12.0;
        let images = self.viewer_images();
        let nav_enabled = images.len() > 1
            || self
                .viewer_archive
                .as_ref()
                .is_some_and(|ctx| ctx.images.len() > 1);
        for (icon, label, dir) in [
            ("chevron-left", "Previous image", -1),
            ("chevron-right", "Next image", 1),
        ] {
            let r = Rect::from_min_size(pos2(x, cy - btn / 2.0), vec2(btn, btn));
            if self
                .icon_button(ui, r, icon, label, 18.0, p.text, false, nav_enabled)
                .clicked()
            {
                self.viewer_step(dir);
            }
            x += btn + 8.0;
        }
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dims = if self.viewer_size.0 > 0 {
            format!("{} × {}", self.viewer_size.0, self.viewer_size.1)
        } else {
            String::new()
        };
        let right_w = 340.0;
        let title_shown = shapes::elide_right(
            painter,
            &title,
            &font(FONT_BASE, F_SEMIBOLD),
            (bar.max.x - right_w - x - 12.0).max(0.0),
        );
        paint_text(
            painter,
            pos2(x, cy),
            Align2::LEFT_CENTER,
            &title_shown,
            &font(FONT_BASE, F_SEMIBOLD),
            p.text,
        );
        x += shapes::text_width(painter, &title_shown, &font(FONT_BASE, F_SEMIBOLD)) + 12.0;
        if !dims.is_empty() {
            paint_text(
                painter,
                pos2(x, cy),
                Align2::LEFT_CENTER,
                &dims,
                &font(FONT_SM, F_MEDIUM),
                p.text_muted,
            );
        }
        // Right cluster: zoom %, fit, copy, close.
        let zoom_label = if self.viewer_size.0 > 0 {
            let canvas = Rect::from_min_max(pos2(rect.min.x, rect.min.y + VIEWER_BAR_H), rect.max);
            let scale = self.viewer_zoom_current(canvas);
            format!("{}%", (scale * 100.0).round() as i32)
        } else {
            String::new()
        };
        let mut rx = bar.max.x - 12.0 - btn;
        let close_resp = self.icon_button(
            ui,
            Rect::from_min_size(pos2(rx, cy - btn / 2.0), vec2(btn, btn)),
            "close",
            "Close",
            18.0,
            p.text,
            false,
            true,
        );
        if close_resp.clicked() {
            self.close_tab(self.active_tab);
        }
        rx -= btn + 8.0;
        let copy_resp = self.icon_button(
            ui,
            Rect::from_min_size(pos2(rx, cy - btn / 2.0), vec2(btn, btn)),
            "content-copy",
            "Copy path",
            18.0,
            p.text,
            false,
            true,
        );
        if copy_resp.clicked() {
            ui.ctx().copy_text(path.display().to_string());
            self.toast = Some(crate::state::Toast::show("Path copied", false));
        }
        rx -= btn + 8.0;
        let fit_resp = self.icon_button(
            ui,
            Rect::from_min_size(pos2(rx, cy - btn / 2.0), vec2(btn, btn)),
            "fit-to-page",
            "Fit to window",
            18.0,
            p.text,
            self.viewer_zoom.is_none(),
            self.viewer_tex.is_some(),
        );
        if fit_resp.clicked() {
            self.viewer_zoom = None;
            self.viewer_pan = eframe::egui::Vec2::ZERO;
        }
        rx -= 8.0;
        paint_text(
            painter,
            pos2(rx, cy),
            Align2::RIGHT_CENTER,
            &zoom_label,
            &font(FONT_BASE, F_MEDIUM),
            p.text_muted,
        );

        // Canvas.
        let canvas = Rect::from_min_max(pos2(rect.min.x, rect.min.y + VIEWER_BAR_H), rect.max);
        shapes::fill_rect(painter, canvas, p.background);
        if self.viewer_loading || self.viewer_tex.is_none() {
            paint_text(
                painter,
                canvas.center(),
                Align2::CENTER_CENTER,
                "Loading image…",
                &font(FONT_BASE, F_MEDIUM),
                p.text_muted,
            );
            return false;
        }
        let Some(tex) = &self.viewer_tex else {
            return false;
        };
        let tex_id: TextureId = tex.id();
        let (iw, ih) = self.viewer_size;
        // A resize may have grown the fit scale past the stored
        // zoom: normalise back to (centred) fit mode.
        let fit = self.viewer_fit_scale(canvas);
        if fit <= 1.0 && self.viewer_zoom.is_some_and(|z| z <= fit) {
            self.viewer_zoom = None;
            self.viewer_pan = eframe::egui::Vec2::ZERO;
        }
        let scale = self.viewer_zoom_current(canvas);
        let disp = vec2(iw as f32 * scale, ih as f32 * scale);
        let center = canvas.center() + self.viewer_pan;
        let img_rect = Rect::from_center_size(center, disp);
        // Clip to the canvas: at zoom > fit the image is larger than
        // the pane and must not paint over the title bar, sidebar,
        // or status bar around it.
        painter.with_clip_rect(canvas).image(
            tex_id,
            img_rect,
            Rect::from_min_max(eframe::egui::Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );

        let resp = ui.interact(
            canvas,
            eframe::egui::Id::unique("viewer-canvas"),
            Sense::click_and_drag(),
        );
        if resp.dragged_by(PointerButton::Primary) {
            self.viewer_pan += resp.drag_delta();
        }
        if resp.double_clicked() {
            if self.viewer_zoom.is_none() {
                self.viewer_zoom = Some(1.0);
            } else {
                self.viewer_zoom = None;
                self.viewer_pan = eframe::egui::Vec2::ZERO;
            }
        }
        // Wheel zoom around the pointer.
        let wheel = ui.ctx().input(|i| {
            i.events
                .iter()
                .filter_map(|event| match event {
                    Event::MouseWheel { delta, unit, .. } => Some((*delta, *unit)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        let pointer = ui.ctx().input(|i| i.pointer.latest_pos());
        let mut cur_scale = scale;
        for (delta, unit) in wheel {
            if !pointer.is_some_and(|pos| canvas.contains(pos)) {
                continue;
            }
            let factor = match unit {
                eframe::egui::MouseWheelUnit::Line => (1.12f32).powf(delta.y),
                eframe::egui::MouseWheelUnit::Point => (delta.y / 300.0).exp(),
                eframe::egui::MouseWheelUnit::Page => (1.5f32).powf(delta.y),
            };
            let prev = cur_scale;
            self.apply_viewer_zoom(canvas, prev, prev * factor, pointer);
            cur_scale = self.viewer_zoom_current(canvas);
        }
        false
    }

    pub fn viewer_zoom_step(&mut self, canvas_hint: Rect, factor: f32) {
        let scale = self.viewer_zoom_current(canvas_hint);
        self.apply_viewer_zoom(canvas_hint, scale, scale * factor, None);
    }
}
