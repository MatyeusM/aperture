//! Inline rename/new-item text editing in the list/grid.

use eframe::egui::{Frame, Id, Key, Margin, Rect, TextEdit, pos2};

use crate::app::ApertureApp;
use crate::shapes;
use crate::state::EditKind;
use crate::theme::{F_MEDIUM, FONT_BASE, font};
use crate::views::child;

impl ApertureApp {
    pub(super) fn paint_inline_edit(&mut self, ui: &mut eframe::egui::Ui, rect: Rect) {
        let p = self.tokens.palette;
        let Some(edit) = &mut self.edit else {
            return;
        };
        let text_id = Id::unique("inline-edit");
        if edit.focus_requested {
            ui.ctx().memory_mut(|m| m.request_focus(text_id));
            edit.focus_requested = false;
        }
        let edit_font = font(FONT_BASE, F_MEDIUM);
        let mut child_ui = child(
            ui,
            crate::views::centered_line_rect(ui.ctx(), &edit_font, rect),
        );
        let painter = ui.painter();
        let is_new = matches!(edit.kind, EditKind::NewFolder | EditKind::NewFile);
        if is_new {
            shapes::fill_rect(painter, rect, p.surface);
            shapes::stroke_chamfer(painter, rect, shapes::Cuts::NONE, 1.0, p.border);
        }
        let padding = if is_new { 6 } else { 0 };
        let text_edit = TextEdit::singleline(&mut edit.text)
            .id(text_id)
            .desired_width(rect.width())
            .font(edit_font)
            .text_color(p.text)
            .frame(Frame::NONE.inner_margin(Margin::symmetric(padding, 0)));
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
}
