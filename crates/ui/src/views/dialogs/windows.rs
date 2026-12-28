//! Modal dialog painting: confirm, text input, properties,
//! shortcuts.

use eframe::egui::{Align2, Color32, Frame, Id, Key, Rect, Sense, pos2, vec2};

use crate::app::ApertureApp;
use crate::color;
use crate::shapes;
use crate::state::Dialog;
use crate::theme::{F_MEDIUM, F_SEMIBOLD, FONT_BASE, FONT_LG, FONT_SM, font};
use crate::views::{child, paint_text};

use super::{SHORTCUTS, measure_wrap, paint_wrap};

impl ApertureApp {
    pub fn paint_dialog(&mut self, ui: &mut eframe::egui::Ui, window: Rect) -> bool {
        let Some(dialog) = self.dialog.clone() else {
            return false;
        };
        let ctx = ui.ctx().clone();
        let p = self.tokens.palette;
        let painter = ui.painter();

        // Dim + block the page beneath.
        shapes::fill_rect(painter, window, color::with_alpha(Color32::BLACK, 0.55));
        let _block = ui.interact(window, Id::unique("dialog-block"), Sense::click_and_drag());

        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));

        let width = (window.width() - 32.0).clamp(280.0, 460.0);
        let (title, panel_h) = match &dialog {
            Dialog::Confirm { title, message, .. } => {
                let mh = measure_wrap(painter, message, &font(FONT_BASE, F_MEDIUM), width - 32.0);
                (title.clone(), 16.0 + 28.0 + mh + 20.0 + 40.0 + 16.0)
            }
            Dialog::TextInput { title, .. } => {
                (title.clone(), 16.0 + 28.0 + 22.0 + 12.0 + 40.0 + 16.0)
            }
            Dialog::Properties { .. } => (
                "Properties".to_owned(),
                16.0 + 28.0 + 5.0 * 26.0 + 20.0 + 40.0 + 16.0,
            ),
            Dialog::Shortcuts => (
                "Keyboard shortcuts".to_owned(),
                (16.0 + 28.0 + SHORTCUTS.len() as f32 * 24.0 + 20.0 + 40.0 + 16.0)
                    .min(window.height() - 16.0),
            ),
        };
        let panel = Rect::from_center_size(window.center(), vec2(width, panel_h));
        shapes::chamfer(
            painter,
            panel,
            shapes::Cuts::NONE,
            p.surface_raised,
            1.0,
            p.border,
        );

        let mut y = panel.min.y + 16.0;
        paint_text(
            painter,
            pos2(panel.min.x + 16.0, y + 10.0),
            Align2::LEFT_CENTER,
            &title,
            &font(FONT_LG, F_SEMIBOLD),
            p.text,
        );
        y += 28.0;

        let mut close = escape;
        match &dialog {
            Dialog::Confirm {
                message,
                confirm_label,
                danger,
                action,
                ..
            } => {
                paint_wrap(
                    painter,
                    pos2(panel.min.x + 16.0, y),
                    message,
                    &font(FONT_BASE, F_MEDIUM),
                    p.text,
                    width - 32.0,
                );
                let _ = measure_wrap(painter, message, &font(FONT_BASE, F_MEDIUM), width - 32.0);
                let buttons_y = panel.max.y - 16.0 - 40.0;
                let cancel_rect = Rect::from_min_size(
                    pos2(panel.max.x - 16.0 - 120.0 - 12.0 - 130.0, buttons_y),
                    vec2(130.0, 40.0),
                );
                let confirm_rect = Rect::from_min_size(
                    pos2(panel.max.x - 16.0 - 120.0, buttons_y),
                    vec2(120.0, 40.0),
                );
                // Safe default: danger confirms default to Cancel.
                if enter && !danger {
                    self.confirm_dialog_action(action.clone());
                    self.dialog = None;
                    return false;
                }
                if self
                    .text_button(ui, cancel_rect, "Cancel", false, false, true)
                    .clicked()
                {
                    close = true;
                }
                if self
                    .text_button(ui, confirm_rect, confirm_label, true, *danger, true)
                    .clicked()
                {
                    self.confirm_dialog_action(action.clone());
                    self.dialog = None;
                    return false;
                }
            }
            Dialog::TextInput { label, kind, .. } => {
                paint_text(
                    painter,
                    pos2(panel.min.x + 16.0, y + 8.0),
                    Align2::LEFT_CENTER,
                    label,
                    &font(FONT_SM, F_MEDIUM),
                    p.text_muted,
                );
                y += 22.0;
                let field_rect =
                    Rect::from_min_size(pos2(panel.min.x + 16.0, y), vec2(width - 32.0, 34.0));
                shapes::fill_rect(painter, field_rect, p.surface);
                shapes::stroke_chamfer(painter, field_rect, shapes::Cuts::NONE, 1.0, p.border);
                let text_id = Id::unique("dialog-text");
                ctx.memory_mut(|m| m.request_focus(text_id));
                let edit_font = font(FONT_BASE, F_MEDIUM);
                // Same 4 px border inset as the location editor.
                let mut edit_rect = crate::views::centered_line_rect(&ctx, &edit_font, field_rect);
                edit_rect.min.x += 4.0;
                edit_rect.max.x -= 4.0;
                let mut child_ui = child(ui, edit_rect);
                let resp = child_ui.add(
                    eframe::egui::TextEdit::singleline(&mut self.dialog_text)
                        .id(text_id)
                        .desired_width(field_rect.width() - 8.0)
                        .font(edit_font)
                        .text_color(p.text)
                        .frame(Frame::NONE),
                );
                if resp.gained_focus() {
                    let text = self.dialog_text.clone();
                    crate::views::select_text_range(
                        ui.ctx(),
                        text_id,
                        eframe::egui::text_selection::CCursorRange::select_all_str(&text),
                    );
                }
                let border = if resp.has_focus() { p.focus } else { p.border };
                let painter = ui.painter();
                shapes::stroke_chamfer(painter, field_rect, shapes::Cuts::NONE, 1.0, border);
                let buttons_y = panel.max.y - 16.0 - 40.0;
                let cancel_rect = Rect::from_min_size(
                    pos2(panel.max.x - 16.0 - 100.0 - 12.0 - 110.0, buttons_y),
                    vec2(110.0, 40.0),
                );
                let ok_rect = Rect::from_min_size(
                    pos2(panel.max.x - 16.0 - 100.0, buttons_y),
                    vec2(100.0, 40.0),
                );
                if enter {
                    self.accept_text_dialog(kind.clone());
                    self.dialog = None;
                    return false;
                }
                if self
                    .text_button(ui, cancel_rect, "Cancel", false, false, true)
                    .clicked()
                {
                    close = true;
                }
                if self
                    .text_button(ui, ok_rect, "OK", true, false, true)
                    .clicked()
                {
                    self.accept_text_dialog(kind.clone());
                    self.dialog = None;
                    return false;
                }
            }
            Dialog::Properties { path } => {
                let rows = self.properties_rows(path);
                for (label, value) in &rows {
                    paint_text(
                        painter,
                        pos2(panel.min.x + 16.0, y + 10.0),
                        Align2::LEFT_CENTER,
                        label,
                        &font(FONT_BASE, F_MEDIUM),
                        p.text_muted,
                    );
                    let shown = shapes::elide_right(
                        painter,
                        value,
                        &font(FONT_BASE, F_MEDIUM),
                        width - 32.0 - 90.0,
                    );
                    paint_text(
                        painter,
                        pos2(panel.min.x + 16.0 + 90.0, y + 10.0),
                        Align2::LEFT_CENTER,
                        &shown,
                        &font(FONT_BASE, F_MEDIUM),
                        p.text,
                    );
                    y += 26.0;
                }
                let ok_rect = Rect::from_min_size(
                    pos2(panel.max.x - 16.0 - 110.0, panel.max.y - 16.0 - 40.0),
                    vec2(110.0, 40.0),
                );
                if enter
                    || self
                        .text_button(ui, ok_rect, "OK", true, false, true)
                        .clicked()
                {
                    close = true;
                }
            }
            Dialog::Shortcuts => {
                let spacing = ((panel.max.y - 68.0 - y) / SHORTCUTS.len() as f32).min(24.0);
                for (keys, what) in SHORTCUTS {
                    paint_text(
                        painter,
                        pos2(panel.min.x + 16.0, y + 10.0),
                        Align2::LEFT_CENTER,
                        keys,
                        &font(FONT_BASE, F_SEMIBOLD),
                        p.accent,
                    );
                    paint_text(
                        painter,
                        pos2(panel.min.x + 16.0 + 150.0, y + 10.0),
                        Align2::LEFT_CENTER,
                        what,
                        &font(FONT_BASE, F_MEDIUM),
                        p.text,
                    );
                    y += spacing;
                }
                let ok_rect = Rect::from_min_size(
                    pos2(panel.max.x - 16.0 - 110.0, panel.max.y - 16.0 - 40.0),
                    vec2(110.0, 40.0),
                );
                if enter
                    || self
                        .text_button(ui, ok_rect, "OK", true, false, true)
                        .clicked()
                {
                    close = true;
                }
            }
        }
        if close {
            self.dialog = None;
        }
        false
    }
}
