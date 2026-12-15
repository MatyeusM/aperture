//! Painting primitives mirroring the QML components: `ChamferRect`
//! polygons, hairline rules, and text measuring/elision helpers.
//! Everything is drawn with the immediate painter; no retained shapes.

use eframe::egui::{Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, pos2};
use eframe::epaint::PathStroke;

/// Per-corner chamfer cuts (top-left, top-right, bottom-right,
/// bottom-left), mirroring `ChamferRect`'s properties.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cuts {
    pub tl: f32,
    pub tr: f32,
    pub br: f32,
    pub bl: f32,
}

impl Cuts {
    pub const NONE: Self = Self {
        tl: 0.0,
        tr: 0.0,
        br: 0.0,
        bl: 0.0,
    };
    pub const BR8: Self = Self {
        tl: 0.0,
        tr: 0.0,
        br: 8.0,
        bl: 0.0,
    };
    pub const BR12: Self = Self {
        tl: 0.0,
        tr: 0.0,
        br: 12.0,
        bl: 0.0,
    };
    pub const TR8: Self = Self {
        tl: 0.0,
        tr: 8.0,
        br: 0.0,
        bl: 0.0,
    };
    /// Sidebar rows / buttons: one cut, bottom-right.
    pub const fn one_br(cut: f32) -> Self {
        Self {
            tl: 0.0,
            tr: 0.0,
            br: cut,
            bl: 0.0,
        }
    }
    /// Toasts / waiting chip: top-right + bottom-left.
    pub const fn toast(cut: f32) -> Self {
        Self {
            tl: 0.0,
            tr: cut,
            br: 0.0,
            bl: cut,
        }
    }
    /// Grid selection: top-right + bottom-left, larger.
    pub const fn cell(cut: f32) -> Self {
        Self::toast(cut)
    }
}

/// Polygon points for a chamfered rect, inset by half the stroke width
/// so a centred stroke stays inside `rect` (the `ChamferRect` trick).
pub fn chamfer_points(rect: Rect, cuts: Cuts, stroke_width: f32) -> Vec<Pos2> {
    let inset = if stroke_width > 0.0 {
        stroke_width / 2.0
    } else {
        0.0
    };
    let w = (rect.width() - stroke_width).max(0.0);
    let h = (rect.height() - stroke_width).max(0.0);
    let clamp = |cut: f32| cut.clamp(0.0, (w / 2.0).min(h / 2.0));
    let (tl, tr, br, bl) = (
        clamp(cuts.tl),
        clamp(cuts.tr),
        clamp(cuts.br),
        clamp(cuts.bl),
    );
    let (x0, y0) = (rect.min.x + inset, rect.min.y + inset);
    let (x1, y1) = (x0 + w, y0 + h);
    vec![
        pos2(x0 + tl, y0),
        pos2(x1 - tr, y0),
        pos2(x1, y0 + tr),
        pos2(x1, y1 - br),
        pos2(x1 - br, y1),
        pos2(x0 + bl, y1),
        pos2(x0, y1 - bl),
        pos2(x0, y0 + tl),
    ]
}

/// Fill a chamfered rect (convex polygon → triangle fan).
pub fn fill_chamfer(painter: &Painter, rect: Rect, cuts: Cuts, fill: Color32) {
    if fill.a() == 0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let points = chamfer_points(rect, cuts, 0.0);
    painter.add(Shape::convex_polygon(points, fill, Stroke::NONE));
}

/// Stroke a chamfered rect's outline.
pub fn stroke_chamfer(painter: &Painter, rect: Rect, cuts: Cuts, width: f32, color: Color32) {
    if width <= 0.0 || color.a() == 0 {
        return;
    }
    let mut points = chamfer_points(rect, cuts, width);
    if let Some(first) = points.first().copied() {
        points.push(first);
    }
    painter.line(points, PathStroke::new(width, color));
}

/// Fill + optional stroke in one call (the common case).
pub fn chamfer(
    painter: &Painter,
    rect: Rect,
    cuts: Cuts,
    fill: Color32,
    edge_width: f32,
    edge: Color32,
) {
    fill_chamfer(painter, rect, cuts, fill);
    stroke_chamfer(painter, rect, cuts, edge_width, edge);
}

/// Plain square fill.
pub fn fill_rect(painter: &Painter, rect: Rect, color: Color32) {
    if color.a() > 0 && rect.width() > 0.0 && rect.height() > 0.0 {
        painter.rect_filled(rect, eframe::egui::CornerRadius::ZERO, color);
    }
}

pub fn hline(painter: &Painter, y: f32, x_range: std::ops::RangeInclusive<f32>, color: Color32) {
    painter.line_segment(
        [pos2(*x_range.start(), y), pos2(*x_range.end(), y)],
        Stroke::new(1.0, color),
    );
}

pub fn vline(painter: &Painter, x: f32, y_range: std::ops::RangeInclusive<f32>, color: Color32) {
    painter.line_segment(
        [pos2(x, *y_range.start()), pos2(x, *y_range.end())],
        Stroke::new(1.0, color),
    );
}

/// Width of `text` in `font` (one layout; callers keep it to visible rows).
pub fn text_width(painter: &Painter, text: &str, font: &FontId) -> f32 {
    painter
        .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x
}

/// Truncate `text` with a trailing ellipsis so it fits `max_width`.
pub fn elide_right(painter: &Painter, text: &str, font: &FontId, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    if text_width(painter, text, font) <= max_width {
        return text.to_owned();
    }
    let ellipsis = "…";
    let ellipsis_w = text_width(painter, ellipsis, font);
    if ellipsis_w > max_width {
        return String::new();
    }
    let budget = max_width - ellipsis_w;
    let mut lo = 0usize;
    let mut hi = text.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        // Char-boundary safe cut.
        let mut cut = mid.min(text.len());
        while cut > 0 && !text.is_char_boundary(cut) {
            cut -= 1;
        }
        if text_width(painter, &text[..cut], font) <= budget {
            lo = cut;
            if cut == text.len() {
                break;
            }
        } else {
            hi = cut.saturating_sub(1);
        }
        if lo >= text.len() {
            break;
        }
    }
    format!("{}…", &text[..lo.min(text.len())])
}

/// Word-wrap `text` into at most two lines fitting `max_width`;
/// the second line is elided. Used by grid cells (fixed two-line box).
pub fn wrap_two_lines(painter: &Painter, text: &str, font: &FontId, max_width: f32) -> Vec<String> {
    if max_width <= 0.0 {
        return vec![String::new()];
    }
    if text_width(painter, text, font) <= max_width {
        return vec![text.to_owned()];
    }
    let mut first = String::new();
    let mut offset = 0usize; // byte offset of the current word in `text`
    for word in text.split(' ') {
        // A word longer than the line with no break opportunity
        // before it: split it mid-word across the two lines (the
        // remainder is elided on line two if it still overflows).
        if first.is_empty() && text_width(painter, word, font) > max_width {
            let head_len = fitting_prefix_len(painter, word, font, max_width);
            let head = &word[..head_len];
            let tail = &text[offset + head_len..];
            return vec![head.to_owned(), elide_right(painter, tail, font, max_width)];
        }
        let candidate = if first.is_empty() {
            word.to_owned()
        } else {
            format!("{first} {word}")
        };
        if text_width(painter, &candidate, font) > max_width && !first.is_empty() {
            return vec![
                first,
                elide_right(painter, &text[offset..], font, max_width),
            ];
        }
        first = candidate;
        offset += word.len() + 1;
    }
    vec![first]
}

/// Byte length of the longest char prefix of `word` fitting `max_width`
/// (at least one char, even if a single char already overflows).
fn fitting_prefix_len(painter: &Painter, word: &str, font: &FontId, max_width: f32) -> usize {
    let chars: Vec<char> = word.chars().collect();
    let mut lo = 1usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let prefix: String = chars[..mid].iter().collect();
        if text_width(painter, &prefix, font) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().map(|c| c.len_utf8()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_clamp_to_half_size() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), eframe::egui::vec2(20.0, 10.0));
        let pts = chamfer_points(rect, Cuts::one_br(100.0), 0.0);
        // Bottom-right diagonal endpoints must stay within the rect.
        assert!(
            pts.iter()
                .all(|p| p.x >= 0.0 && p.x <= 20.0 && p.y >= 0.0 && p.y <= 10.0)
        );
    }

    #[test]
    fn square_cuts_give_corners() {
        let rect = Rect::from_min_size(pos2(5.0, 5.0), eframe::egui::vec2(100.0, 40.0));
        let pts = chamfer_points(rect, Cuts::NONE, 2.0);
        assert_eq!(pts[0], pos2(6.0, 6.0));
        assert_eq!(pts[2], pos2(104.0, 6.0));
    }
}
