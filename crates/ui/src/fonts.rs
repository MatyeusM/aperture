//! Rajdhani, vendored under `assets/fonts/rajdhani/` (subsetted by the
//! same script that feeds the Qt build). Four weights are registered
//! as separate families so callers pick weight via family, matching
//! QML's `font.weight` usage.

use std::sync::Arc;

use eframe::egui::Context;
use eframe::egui::text::{FontData, FontDefinitions, FontFamily};

use crate::theme::{F_BOLD, F_MEDIUM, F_REGULAR, F_SEMIBOLD};

const REGULAR: &[u8] = include_bytes!("../../../assets/fonts/rajdhani/Rajdhani-Regular.ttf");
const MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/rajdhani/Rajdhani-Medium.ttf");
const SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/rajdhani/Rajdhani-SemiBold.ttf");
const BOLD: &[u8] = include_bytes!("../../../assets/fonts/rajdhani/Rajdhani-Bold.ttf");

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [
        (F_REGULAR, REGULAR),
        (F_MEDIUM, MEDIUM),
        (F_SEMIBOLD, SEMIBOLD),
        (F_BOLD, BOLD),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
        fonts
            .families
            .insert(FontFamily::Name(name.into()), vec![name.to_owned()]);
    }
    // Proportional text falls back to Medium, then egui's bundled fonts
    // for glyphs Rajdhani lacks (arrows, ellipsis variants, …).
    if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
        list.insert(0, F_MEDIUM.to_owned());
    }
    ctx.set_fonts(fonts);
}
