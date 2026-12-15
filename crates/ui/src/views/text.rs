//! Shared painting primitives: clipped child UIs, tracked text,
//! and plain text. Re-exported from `views` so existing
//! `crate::views::…` paths keep working.

use eframe::egui::{
    Align2, Color32, Context, FontId, Id, Painter, Pos2, Rect, Ui, UiBuilder, pos2, vec2,
};

/// A child `Ui` clipped to `rect` (absolute screen coordinates).
pub fn child(ui: &mut Ui, rect: Rect) -> Ui {
    ui.new_child(UiBuilder::new().max_rect(rect))
}

/// `rect` shrunk vertically to one text line, centred. A
/// singleline `TextEdit` is allocated at its natural height from
/// the top of whatever rect it is given (egui centres the text
/// inside the widget, not the widget inside our box), so hosting
/// it in a taller box leaves the text sitting high. Hosting it in
/// this line-height rect centred in the box centres the text.
pub fn centered_line_rect(ctx: &Context, font_id: &FontId, rect: Rect) -> Rect {
    let text_h = ctx.fonts_mut(|f| f.row_height(font_id))
        + ctx.global_style().spacing.extra_text_line_spacing;
    Rect::from_center_size(rect.center(), vec2(rect.width(), text_h.min(rect.height())))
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
