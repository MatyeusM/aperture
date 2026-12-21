//! Zoom clamp rules for the image viewer: fit is the zoom-out
//! floor (capped so 100% is always in range), 16x the ceiling,
//! and steps crossing 100% land exactly on it.

/// Furthest zoom-in. The furthest zoom-out is the fit scale (see
/// [`viewer_zoom_min`]), never a fixed floor.
pub(super) const VIEWER_ZOOM_MAX: f32 = 16.0;

/// Smallest allowed zoom for a given fit scale: the fit scale
/// itself, capped at 1.0 so that 100% is always inside the zoom
/// range even for images smaller than the pane (whose fit scale
/// would otherwise upscale past actual size).
pub(super) fn viewer_zoom_min(fit: f32) -> f32 {
    fit.min(1.0)
}

/// Clamp `next` into `[viewer_zoom_min(fit), VIEWER_ZOOM_MAX]`,
/// landing exactly on 1.0 when a step crosses 100% so actual size
/// is reachable by continuous wheel/keyboard zoom, not only by
/// the double-click toggle.
pub(super) fn viewer_zoom_clamp(fit: f32, prev: f32, next: f32) -> f32 {
    let clamped = next.clamp(viewer_zoom_min(fit), VIEWER_ZOOM_MAX);
    if (prev - 1.0) * (next - 1.0) < 0.0 {
        1.0
    } else {
        clamped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_is_the_zoom_out_limit() {
        // Large image fitting at 30%: cannot zoom out past fit.
        assert_eq!(viewer_zoom_min(0.3), 0.3);
        assert_eq!(viewer_zoom_clamp(0.3, 0.5, 0.2), 0.3);
        assert_eq!(viewer_zoom_clamp(0.3, 0.3, 0.01), 0.3);
    }

    #[test]
    fn hundred_percent_is_always_in_range() {
        for fit in [0.01, 0.3, 0.99, 1.0, 1.5, 4.0] {
            let min = viewer_zoom_min(fit);
            assert!(min <= 1.0 && 1.0 <= VIEWER_ZOOM_MAX, "fit={fit}");
            assert_eq!(viewer_zoom_clamp(fit, 1.0, 1.0), 1.0);
        }
        // Small image fitting at 250% still offers actual size.
        assert_eq!(viewer_zoom_min(2.5), 1.0);
        assert_eq!(viewer_zoom_clamp(2.5, 2.0, 0.5), 1.0);
    }

    #[test]
    fn crossing_hundred_percent_lands_on_it() {
        assert_eq!(viewer_zoom_clamp(0.3, 0.9, 1.1), 1.0);
        assert_eq!(viewer_zoom_clamp(0.3, 1.1, 0.9), 1.0);
        assert_eq!(viewer_zoom_clamp(0.3, 0.5, 0.8), 0.8);
        assert_eq!(viewer_zoom_clamp(0.3, 1.5, 2.0), 2.0);
    }

    #[test]
    fn zoom_in_limit_is_unchanged() {
        assert_eq!(viewer_zoom_clamp(0.3, 15.0, 40.0), VIEWER_ZOOM_MAX);
    }
}
