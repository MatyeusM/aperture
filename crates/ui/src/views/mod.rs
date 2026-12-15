//! Painting. Views are inherent methods on `ApertureApp` split
//! across modules by surface: title bar/tabs, toolbar, sidebar,
//! browser (list + grid), status bar, viewer tabs, dialogs/popups,
//! and keyboard routing.

pub mod browser;
pub mod dialogs;
pub mod keyboard;
pub mod sidebar;
pub mod statusbar;
pub mod titlebar;
pub mod toolbar;
pub mod viewer;

use std::time::Duration;

use eframe::egui::{
    Align2, Color32, FontId, Id, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, UiBuilder, pos2,
    vec2,
};

use crate::app::ApertureApp;
use crate::color;
use crate::shapes;
use crate::state::TabKind;
use crate::theme::{F_MEDIUM, FONT_BASE, font};

/// A child `Ui` clipped to `rect` (absolute screen coordinates).
pub fn child(ui: &mut Ui, rect: Rect) -> Ui {
    ui.new_child(UiBuilder::new().max_rect(rect))
}

/// Select all text in the TextEdit state for `id` (the QML editors
/// select-all / stem on open so typing replaces).
pub fn select_text_range(
    ctx: &eframe::egui::Context,
    id: Id,
    range: eframe::egui::text_selection::CCursorRange,
) {
    let mut state = eframe::egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(range));
    state.store(ctx, id);
}

/// Width of tracked text: sum of glyph widths plus `tracking`
/// between characters (QML `letterSpacing`).
pub fn tracked_width(painter: &Painter, text: &str, font_id: &FontId, tracking: f32) -> f32 {
    let mut width = 0.0;
    for (i, ch) in text.chars().enumerate() {
        if i > 0 {
            width += tracking;
        }
        width += painter
            .layout_no_wrap(ch.to_string(), font_id.clone(), Color32::WHITE)
            .size()
            .x;
    }
    width
}

/// Paint text with per-character tracking (`letterSpacing` in QML).
/// Used for the APERTURE wordmark and sidebar section labels, where
/// the extra air is most of the typographic identity.
pub fn paint_tracked_text(
    painter: &Painter,
    pos: Pos2,
    anchor: Align2,
    text: &str,
    font_id: &FontId,
    color: Color32,
    tracking: f32,
) -> Rect {
    let total = tracked_width(painter, text, font_id, tracking);
    let mut x = match anchor {
        Align2::LEFT_CENTER | Align2::LEFT_TOP | Align2::LEFT_BOTTOM => pos.x,
        Align2::CENTER_CENTER | Align2::CENTER_TOP | Align2::CENTER_BOTTOM => pos.x - total / 2.0,
        Align2::RIGHT_CENTER | Align2::RIGHT_TOP | Align2::RIGHT_BOTTOM => pos.x - total,
    };
    let y = pos.y;
    for (i, ch) in text.chars().enumerate() {
        if i > 0 {
            x += tracking;
        }
        let galley = painter.layout_no_wrap(ch.to_string(), font_id.clone(), color);
        let w = galley.size().x;
        painter.galley(pos2(x, y - galley.size().y / 2.0), galley, color);
        x += w;
    }
    Rect::from_min_size(pos2(x - total, y - 10.0), vec2(total, 20.0))
}

pub fn paint_text(
    painter: &Painter,
    pos: Pos2,
    anchor: Align2,
    text: &str,
    font_id: &FontId,
    color: Color32,
) -> Rect {
    painter.text(pos, anchor, text, font_id.clone(), color)
}

impl ApertureApp {
    /// Root layout: title bar, then the active tab's page fills the
    /// rest. Returns whether anything is still animating (the caller
    /// decides repaint scheduling).
    pub fn paint(&mut self, ui: &mut Ui) -> bool {
        // Busy cursor while a launched program's window is pending
        // (set before widgets paint so hover cursors can override).
        if self.opening.is_some() {
            ui.ctx().set_cursor_icon(eframe::egui::CursorIcon::Progress);
        }
        let desired_title = match &self.active_tab().kind {
            TabKind::Browser => format!(
                "Aperture — {}",
                crate::app::display_path(&self.listing.path, &self.system.home_dir)
            ),
            _ => format!("Aperture — {}", self.active_tab().title()),
        };
        if desired_title != self.window_title {
            self.window_title = desired_title;
            ui.ctx()
                .send_viewport_cmd(eframe::egui::ViewportCommand::Title(
                    self.window_title.clone(),
                ));
        }
        let rect = ui.max_rect();
        // Frame-rate independent dt for hover fades.
        let dt = ui.ctx().input(|i| i.predicted_dt);
        let dt = if dt == 0.0 {
            Duration::from_millis(16)
        } else {
            Duration::from_secs_f32(dt.clamp(0.001, 0.1))
        };

        let mut title_rect = rect;
        title_rect.max.y = rect.min.y + 38.0;
        let mut unsettled = self.paint_titlebar(ui, title_rect, dt);

        let mut rest = rect;
        rest.min.y += 38.0;
        match &self.active_tab().kind {
            TabKind::Browser => {
                unsettled |= self.paint_browser(ui, rest, dt);
            }
            TabKind::Image(path) => {
                let path = path.clone();
                unsettled |= self.paint_image_viewer(ui, rest, &path, dt);
            }
            TabKind::Archive(path) => {
                let path = path.clone();
                unsettled |= self.paint_archive(ui, rest, &path, dt);
            }
        }

        unsettled |= self.paint_popup(ui, rect);
        unsettled |= self.paint_dialog(ui, rect);
        self.paint_toast(ui, rect);

        if unsettled || self.listing.loading {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        } else {
            // Slow poll so worker/watcher events land even though
            // egui only wakes on input. A production build would
            // wake winit from the worker threads instead.
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        unsettled
    }

    /// Chamfered square icon button (the QML `IconButton`): 32 px by
    /// default, bottom-right cut 8, hover/active fills mixed in
    /// Oklch, no focus ring (decisions/0001). Returns the response.
    #[allow(clippy::too_many_arguments)]
    pub fn icon_button(
        &mut self,
        ui: &Ui,
        rect: Rect,
        icon: &str,
        label: &str,
        icon_px: f32,
        tint: Color32,
        active: bool,
        enabled: bool,
    ) -> Response {
        let painter = ui.painter();
        let (hover_f, unsettled) = self.hovers.step(
            &format!("icon-btn:{label}"),
            enabled
                && ui
                    .ctx()
                    .input(|i| i.pointer.latest_pos().is_some_and(|p| rect.contains(p))),
            ui.ctx()
                .input(|i| Duration::from_secs_f32(i.predicted_dt.clamp(0.001, 0.1))),
            self.tokens.fast_ms,
        );
        if unsettled {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        let p = &self.tokens.palette;
        let fill = if !enabled {
            Color32::TRANSPARENT
        } else if active {
            color::mix(p.selection, p.surface_raised, hover_f * 0.4)
        } else {
            p.hover_fill(hover_f)
        };
        shapes::chamfer(
            painter,
            rect,
            shapes::Cuts::BR8,
            fill,
            0.0,
            Color32::TRANSPARENT,
        );
        let icon_tint = if !enabled {
            color::with_alpha(color::mix(tint, p.text_muted, 0.45), 0.6)
        } else if active || hover_f > 0.05 {
            color::mix(tint, p.accent, if active { 1.0 } else { hover_f })
        } else {
            tint
        };
        self.icons
            .paint(painter, ui.ctx(), icon, rect.center(), icon_px, icon_tint);
        let response = ui.interact(rect, Id::unique(("icon-btn", label)), Sense::CLICK);
        if enabled && !label.is_empty() {
            response.clone().on_hover_text(label.to_owned());
        }
        response
    }

    /// Small text button with the `DialogButton` chamfer.
    pub fn text_button(
        &mut self,
        ui: &Ui,
        rect: Rect,
        label: &str,
        primary: bool,
        danger: bool,
        enabled: bool,
    ) -> Response {
        let painter = ui.painter();
        let p = &self.tokens.palette;
        let brand = if primary && danger {
            p.danger
        } else {
            p.accent
        };
        let hovered = enabled
            && ui
                .ctx()
                .input(|i| i.pointer.latest_pos().is_some_and(|pos| rect.contains(pos)));
        let (f, _) = self.hovers.step(
            &format!("text-btn:{label}"),
            hovered,
            ui.ctx()
                .input(|i| Duration::from_secs_f32(i.predicted_dt.clamp(0.001, 0.1))),
            self.tokens.fast_ms,
        );
        let fill = if primary {
            color::mix(p.surface, brand, f)
        } else {
            color::mix(p.surface, p.selection, f * 0.6)
        };
        let edge = if primary {
            brand
        } else {
            color::mix(p.border, p.accent, f)
        };
        let edge_width = if primary { 2.0 } else { 1.0 };
        shapes::chamfer(
            painter,
            rect,
            shapes::Cuts::BR12,
            if enabled { fill } else { Color32::TRANSPARENT },
            edge_width,
            if enabled { edge } else { p.border },
        );
        let text_color = if !enabled {
            p.text_muted
        } else if primary {
            color::mix(brand, p.accent_text, f)
        } else {
            color::mix(p.text, p.accent, f)
        };
        paint_text(
            painter,
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            &font(FONT_BASE, crate::theme::F_SEMIBOLD),
            text_color,
        );
        ui.interact(rect, Id::unique(("text-btn", label)), Sense::CLICK)
    }

    /// Flat accent text button (breadcrumbs, chip actions).
    pub fn flat_text_button(
        &mut self,
        ui: &Ui,
        rect: Rect,
        label: &str,
        color: Color32,
        font_id: &FontId,
    ) -> Response {
        let painter = ui.painter();
        let hovered = ui
            .ctx()
            .input(|i| i.pointer.latest_pos().is_some_and(|pos| rect.contains(pos)));
        let (f, _) = self.hovers.step(
            &format!("flat-btn:{label}"),
            hovered,
            ui.ctx()
                .input(|i| Duration::from_secs_f32(i.predicted_dt.clamp(0.001, 0.1))),
            self.tokens.fast_ms,
        );
        if hovered {
            shapes::chamfer(
                painter,
                rect,
                shapes::Cuts::BR8,
                self.tokens.palette.hover_fill(f),
                0.0,
                Color32::TRANSPARENT,
            );
        }
        paint_text(
            painter,
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            font_id,
            color,
        );
        ui.interact(
            rect,
            Id::unique(("flat-btn", label, rect.min.x as i32, rect.min.y as i32)),
            Sense::CLICK,
        )
    }

    pub fn medium_font(&self, size: f32) -> FontId {
        font(size, F_MEDIUM)
    }

    /// Horizontal rule segment at `y` across `rect`.
    pub fn hline(&self, painter: &Painter, rect: Rect, y: f32, color: Color32) {
        painter.line_segment(
            [
                eframe::egui::pos2(rect.min.x, y),
                eframe::egui::pos2(rect.max.x, y),
            ],
            Stroke::new(1.0, color),
        );
    }

    pub fn vline(&self, painter: &Painter, rect: Rect, x: f32, color: Color32) {
        painter.line_segment(
            [
                eframe::egui::pos2(x, rect.min.y),
                eframe::egui::pos2(x, rect.max.y),
            ],
            Stroke::new(1.0, color),
        );
    }

    /// Centre point helper for icon placement.
    pub fn center_of(rect: Rect) -> Pos2 {
        rect.center()
    }

    pub fn inset_rect(rect: Rect, margin: f32) -> Rect {
        rect.shrink(margin)
    }

    pub fn right_part(rect: Rect, width: f32) -> Rect {
        Rect::from_min_max(eframe::egui::pos2(rect.max.x - width, rect.min.y), rect.max)
    }

    pub fn vec2(x: f32, y: f32) -> eframe::egui::Vec2 {
        vec2(x, y)
    }
}
