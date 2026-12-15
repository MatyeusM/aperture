//! Presentation tokens: the Qt `Theme.qml` values, sourced from the
//! same `aperture_core::Theme` the QML bridge reads, converted to
//! `Color32`. Colour *mixing* stays in Oklch (`color.rs`); tokens are
//! endpoints only.

use aperture_core::theme::{PaletteColors, Theme as CoreTheme};
use eframe::egui::{Color32, Context, CornerRadius, FontFamily, FontId, Stroke, Visuals};

use crate::color;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub background: Color32,
    pub surface: Color32,
    pub surface_raised: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub danger: Color32,
    pub selection: Color32,
    pub focus: Color32,
}

fn parse_color(hex: &str) -> Color32 {
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    let byte = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).unwrap_or(0);
    if hex.len() == 8 {
        Color32::from_rgba_unmultiplied(byte(0), byte(2), byte(4), byte(6))
    } else {
        Color32::from_rgb(byte(0), byte(2), byte(4))
    }
}

impl Palette {
    pub fn from_core(colors: &PaletteColors) -> Self {
        Self {
            background: parse_color(colors.background.as_str()),
            surface: parse_color(colors.surface.as_str()),
            surface_raised: parse_color(colors.surface_raised.as_str()),
            border: parse_color(colors.border.as_str()),
            text: parse_color(colors.text.as_str()),
            text_muted: parse_color(colors.text_muted.as_str()),
            accent: parse_color(colors.accent.as_str()),
            accent_text: parse_color(colors.accent_text.as_str()),
            danger: parse_color(colors.danger.as_str()),
            selection: parse_color(colors.selection.as_str()),
            focus: parse_color(colors.focus.as_str()),
        }
    }

    /// Transparent → surface_raised hover fill, mixed in Oklch. `f` is
    /// the eased hover factor from `anim::HoverFades`.
    pub fn hover_fill(&self, f: f32) -> Color32 {
        color::mix(Color32::TRANSPARENT, self.surface_raised, f)
    }
}

/// Font family names registered by `fonts.rs`.
pub const F_REGULAR: &str = "rajdhani";
pub const F_MEDIUM: &str = "rajdhani-medium";
pub const F_SEMIBOLD: &str = "rajdhani-semibold";
pub const F_BOLD: &str = "rajdhani-bold";

pub fn font(size: f32, family: &str) -> FontId {
    FontId::new(size, FontFamily::Name(family.into()))
}

// Type scale (Theme.qml): 14/16/18/20/30.
pub const FONT_SM: f32 = 14.0;
pub const FONT_BASE: f32 = 16.0;
pub const FONT_LG: f32 = 18.0;
pub const FONT_XL: f32 = 20.0;
pub const FONT_DISPLAY: f32 = 30.0;

// 4 px spacing scale.
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;
pub const SPACE_LG: f32 = 16.0;
pub const SPACE_XL: f32 = 24.0;
pub const SPACE_2XL: f32 = 32.0;

#[derive(Debug, Clone)]
pub struct Tokens {
    pub palette: Palette,
    pub dark: bool,
    pub animations: bool,
    pub row_height: f32,
    pub sidebar_width: f32,
    pub fast_ms: u32,
    pub slow_ms: u32,
}

impl Tokens {
    pub fn from_core(theme: &CoreTheme, dark: bool, animations: bool) -> Self {
        let colors = if dark {
            &theme.dark.colors
        } else {
            &theme.light.colors
        };
        Self {
            palette: Palette::from_core(colors),
            dark,
            animations,
            row_height: theme.metrics.row_height as f32,
            sidebar_width: theme.metrics.sidebar_width as f32,
            fast_ms: theme.motion.fast_ms,
            slow_ms: theme.motion.slow_ms,
        }
    }

    /// Animation duration in ms, or 0 when motion is off
    /// (`Theme.duration()` in QML).
    pub fn duration(&self, ms: u32) -> std::time::Duration {
        if self.animations {
            std::time::Duration::from_millis(ms as u64)
        } else {
            std::time::Duration::ZERO
        }
    }

    /// Push the palette into egui's visuals so stock widgets we still
    /// use (TextEdit) blend in. Our own chrome paints directly.
    pub fn apply(&self, ctx: &Context) {
        let p = &self.palette;
        let mut visuals = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.panel_fill = p.background;
        visuals.window_fill = p.surface_raised;
        visuals.extreme_bg_color = p.surface;
        visuals.faint_bg_color = p.surface;
        visuals.text_edit_bg_color = Some(p.surface);
        visuals.selection.bg_fill = p.selection;
        visuals.selection.stroke = Stroke::new(1.0, p.accent);
        visuals.hyperlink_color = p.accent;
        visuals.warn_fg_color = p.danger;
        visuals.error_fg_color = p.danger;
        visuals.override_text_color = Some(p.text);
        let zero = CornerRadius::ZERO;
        visuals.widgets.noninteractive.corner_radius = zero;
        visuals.widgets.inactive.corner_radius = zero;
        visuals.widgets.hovered.corner_radius = zero;
        visuals.widgets.active.corner_radius = zero;
        visuals.widgets.open.corner_radius = zero;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
        visuals.widgets.inactive.weak_bg_fill = p.surface;
        visuals.widgets.inactive.bg_fill = p.surface_raised;
        visuals.widgets.hovered.bg_fill = color::shade(p.surface_raised, 1.12);
        visuals.widgets.active.bg_fill = color::shade(p.surface_raised, 0.9);
        visuals.window_corner_radius = zero;
        visuals.menu_corner_radius = zero;
        let mut style = (*ctx.global_style()).clone();
        style.spacing.item_spacing = eframe::egui::vec2(SPACE_SM, SPACE_XS);
        style.visuals = visuals;
        ctx.set_global_style(std::sync::Arc::new(style));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_parses_core_hex() {
        let theme = CoreTheme::builtin();
        let dark = Palette::from_core(&theme.dark.colors);
        assert_eq!(dark.accent, Color32::from_rgb(0x2B, 0xFD, 0xF4));
        assert_eq!(dark.background, Color32::from_rgb(0x02, 0x03, 0x07));
        let light = Palette::from_core(&theme.light.colors);
        assert_eq!(light.accent, Color32::from_rgb(0x00, 0x7C, 0x78));
    }

    #[test]
    fn durations_respect_motion_preference() {
        let theme = CoreTheme::builtin();
        let on = Tokens::from_core(&theme, true, true);
        assert_eq!(on.duration(120), std::time::Duration::from_millis(120));
        let off = Tokens::from_core(&theme, true, false);
        assert_eq!(off.duration(120), std::time::Duration::ZERO);
    }
}
