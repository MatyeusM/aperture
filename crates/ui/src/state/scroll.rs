//! Windowed snap-scroll and selection models, split from the
//! parent `state` module; re-exported there.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use crate::anim::Animated;

/// Windowed snap-scroll state. The scroll position is an animated
/// pixel offset chasing a target row; only rows intersecting the
/// viewport at the animated offset are ever drawn.
#[derive(Debug)]
pub struct Scroll {
    pub px: Animated,
    pub target_row: i32,
    /// Fractional wheel remainder (high-resolution wheels/touchpads
    /// emit many small deltas; whole rows are emitted per notch).
    pub wheel_accum: f32,
}

impl Scroll {
    pub fn new() -> Self {
        Self {
            px: Animated::new(0.0, Duration::from_millis(110)),
            target_row: 0,
            wheel_accum: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.px.snap(0.0);
        self.target_row = 0;
        self.wheel_accum = 0.0;
    }

    pub fn max_px(&self, content_rows: usize, row_h: f32, view_h: f32) -> f32 {
        (content_rows as f32 * row_h - view_h).max(0.0)
    }

    /// Retarget by whole rows (wheel notches, keys that only scroll).
    pub fn scroll_rows(&mut self, rows: i32, row_h: f32, max_px: f32, duration: Duration) {
        let base_row = (self.px.target() / row_h.max(1.0)).round() as i32;
        let next = (base_row + rows).clamp(0, (max_px / row_h.max(1.0)).ceil() as i32);
        self.target_row = next;
        self.px
            .set_target((next as f32 * row_h).clamp(0.0, max_px), duration);
    }

    /// Jump (no animation) so `row` is inside the viewport.
    pub fn ensure_visible(&mut self, row: usize, row_h: f32, view_h: f32, max_px: f32) {
        let top = self.px.value();
        let row_top = row as f32 * row_h;
        let row_bottom = row_top + row_h;
        if row_top < top {
            self.px.snap(row_top.clamp(0.0, max_px));
        } else if row_bottom > top + view_h {
            self.px.snap((row_bottom - view_h).clamp(0.0, max_px));
        }
        self.target_row = (self.px.value() / row_h.max(1.0)).round() as i32;
    }

    pub fn snap_to_row(&mut self, row: usize, row_h: f32, max_px: f32) {
        self.px.snap((row as f32 * row_h).clamp(0.0, max_px));
        self.target_row = row as i32;
    }
}

impl Default for Scroll {
    fn default() -> Self {
        Self::new()
    }
}

/// Selection model: paths (stable across reloads/sorts), the keyboard
/// caret and the shift-anchor, both as *visible* indices.
#[derive(Debug, Default)]
pub struct Selection {
    pub paths: HashSet<PathBuf>,
    pub caret: Option<usize>,
    pub anchor: Option<usize>,
}
