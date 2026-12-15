//! Hand-rolled easing for the three motions this UI has: hover colour
//! fades, the tab bulge slide, and snap scrolling. No animation crate —
//! everything here is a number chasing a target, with a settle check so
//! the caller knows when to stop requesting repaints (idle CPU ~0).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui::Rect;

/// Cubic ease-out, matching QML's `Easing.OutCubic`.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// A scalar that animates toward its target over a fixed duration,
/// retargeting from its current value (a wheel fling mid-animation
/// redirects instead of restarting from the old origin).
#[derive(Debug, Clone)]
pub struct Animated {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
}

impl Animated {
    pub fn new(value: f32, duration: Duration) -> Self {
        Self {
            from: value,
            to: value,
            start: Instant::now(),
            duration,
        }
    }

    pub fn value(&self) -> f32 {
        self.value_at(Instant::now())
    }

    pub fn value_at(&self, now: Instant) -> f32 {
        if self.duration.is_zero() {
            return self.to;
        }
        let t = now.duration_since(self.start).as_secs_f32() / self.duration.as_secs_f32();
        if t >= 1.0 {
            self.to
        } else {
            self.from + (self.to - self.from) * ease_out_cubic(t)
        }
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    /// Retarget from the current interpolated value. `duration` of zero
    /// (animations disabled) snaps.
    pub fn set_target(&mut self, to: f32, duration: Duration) {
        let now = Instant::now();
        self.from = self.value_at(now);
        self.to = to;
        self.start = now;
        self.duration = duration;
    }

    /// Jump without animating.
    pub fn snap(&mut self, value: f32) {
        self.from = value;
        self.to = value;
        self.start = Instant::now();
        self.duration = Duration::ZERO;
    }

    pub fn settled(&self) -> bool {
        self.settled_at(Instant::now())
    }

    pub fn settled_at(&self, now: Instant) -> bool {
        self.duration.is_zero()
            || now.duration_since(self.start) >= self.duration
            || (self.to - self.from).abs() < 0.01
    }
}

/// Exponential hover fade: moves a frame-rate-independent fraction of
/// the remaining distance each step, so it feels identical at 60/120 Hz.
#[derive(Debug, Clone, Copy)]
pub struct HoverFade {
    pub value: f32,
}

impl HoverFade {
    pub const fn new() -> Self {
        Self { value: 0.0 }
    }

    /// Step toward `target` (0/1). Returns false once settled (within
    /// epsilon), so callers can stop requesting repaints.
    pub fn step(&mut self, target: f32, dt: Duration, full_ms: u32) -> bool {
        if full_ms == 0 {
            self.value = target;
            return false;
        }
        // Time constant ≈ full duration / 3: ~95% there by `full_ms`.
        let tau = (full_ms as f32 / 1000.0) / 3.0;
        let k = 1.0 - (-dt.as_secs_f32() / tau).exp();
        self.value += (target - self.value) * k;
        if (target - self.value).abs() < 0.002 {
            self.value = target;
            false
        } else {
            true
        }
    }
}

impl Default for HoverFade {
    fn default() -> Self {
        Self::new()
    }
}

/// Per-widget hover fades keyed by a stable id string (entry path,
/// tab title, …). Entries for widgets no longer drawn are pruned by
/// the caller retiring ids idle for a while — in practice the map is
/// bounded by the visible window plus recently-hovered rows.
#[derive(Debug, Default)]
pub struct HoverFades {
    map: HashMap<String, HoverFade>,
}

impl HoverFades {
    /// Advance the fade for `key` toward `hovered`; returns the eased
    /// factor and whether the map is still unsettled (repaint needed).
    pub fn step(&mut self, key: &str, hovered: bool, dt: Duration, full_ms: u32) -> (f32, bool) {
        let fade = self.map.entry(key.to_owned()).or_default();
        let unsettled = fade.step(if hovered { 1.0 } else { 0.0 }, dt, full_ms);
        (fade.value, unsettled)
    }

    pub fn get(&self, key: &str) -> f32 {
        self.map.get(key).map_or(0.0, |fade| fade.value)
    }

    /// Drop fades resting at 0 so the map stays small.
    pub fn prune(&mut self) {
        self.map.retain(|_, fade| fade.value > 0.0);
    }
}

/// The tab bulge: an animated rect (x + width) sliding between tabs.
#[derive(Debug, Clone)]
pub struct AnimatedRect {
    pub x: Animated,
    pub width: Animated,
}

impl AnimatedRect {
    pub fn new(rect: Rect, duration: Duration) -> Self {
        Self {
            x: Animated::new(rect.min.x, duration),
            width: Animated::new(rect.width(), duration),
        }
    }

    pub fn rect(&self, template: Rect) -> Rect {
        Rect::from_min_size(
            eframe::egui::pos2(self.x.value(), template.min.y),
            eframe::egui::vec2(self.width.value().max(0.0), template.height()),
        )
    }

    pub fn set_target(&mut self, rect: Rect, duration: Duration) {
        self.x.set_target(rect.min.x, duration);
        self.width.set_target(rect.width(), duration);
    }

    pub fn snap(&mut self, rect: Rect) {
        self.x.snap(rect.min.x);
        self.width.snap(rect.width());
    }

    pub fn settled(&self) -> bool {
        self.x.settled() && self.width.settled()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_starts_fast_ends_slow() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!(ease_out_cubic(0.5) > 0.75);
        assert!(ease_out_cubic(0.25) < ease_out_cubic(0.5));
    }

    #[test]
    fn animated_retargets_from_current_value() {
        let mut a = Animated::new(0.0, Duration::from_millis(200));
        a.set_target(100.0, Duration::from_millis(200));
        // Pretend half the duration passed by backdating the start.
        a.start = Instant::now() - Duration::from_millis(100);
        let mid = a.value();
        assert!(mid > 80.0 && mid < 95.0, "mid={mid}");
        a.set_target(0.0, Duration::from_millis(200));
        // Backdate again so the assertion does not hinge on
        // microsecond-scale scheduling between the calls above.
        a.start = Instant::now() - Duration::from_millis(100);
        assert!(a.value() < mid - 10.0, "retarget should head back down");
        assert!(!a.settled());
    }

    #[test]
    fn hover_fade_settles_and_is_frame_rate_independent() {
        let mut slow = HoverFade::new();
        let mut fast = HoverFade::new();
        for _ in 0..6 {
            slow.step(1.0, Duration::from_millis(100), 120);
        }
        for _ in 0..12 {
            fast.step(1.0, Duration::from_millis(50), 120);
        }
        assert!(
            (slow.value - fast.value).abs() < 0.02,
            "{} vs {}",
            slow.value,
            fast.value
        );
        assert!(slow.value > 0.99);
        assert!(!slow.step(1.0, Duration::from_millis(16), 120));
    }

    #[test]
    fn zero_duration_snaps() {
        let mut a = Animated::new(1.0, Duration::ZERO);
        a.set_target(5.0, Duration::ZERO);
        assert_eq!(a.value(), 5.0);
        assert!(a.settled());
        let mut fade = HoverFade::new();
        assert!(!fade.step(1.0, Duration::from_millis(16), 0));
        assert_eq!(fade.value, 1.0);
    }
}
