//! Browser page: toolbar, loading rule, sidebar + content (list or
//! icons), status bar. Content views are windowed: only rows/cells
//! intersecting the viewport at the animated scroll offset are ever
//! painted, and wheel input accumulates into whole-row snap targets
//! — the QML views' behaviour without delegate objects.

use eframe::egui::{Rect, pos2};

use crate::shapes;

mod drag;
mod edit;
mod filename;
mod grid;
mod list;
mod opchips;
mod page;
mod scroll;

/// Width reserved for the scrollbar when content overflows: the
/// drawable area shrinks by this much so the scrollbar never
/// paints over selection markers at the right edge.
const SCROLLBAR_W: f32 = 4.0;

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
