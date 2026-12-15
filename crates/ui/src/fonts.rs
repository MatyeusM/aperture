//! Fonts.
//!
//! Rajdhani (vendored subset) is embedded — it is small (~260 KiB
//! for four weights) and guarantees the exact look everywhere.
//!
//! egui's bundled default fonts are **never** used: the eframe
//! `default_fonts` feature is not enabled, definitions start from
//! `FontDefinitions::empty()`, and `audit_default_fonts` strips and
//! warns about any egui default font name that ever appears in the
//! definitions (e.g. if the feature is re-enabled by mistake).
//!
//! Glyphs Rajdhani lacks (CJK, symbols in filenames) fall back to a
//! few system fonts loaded from the usual font directories.

use std::path::PathBuf;

use eframe::egui::Context;
use eframe::egui::text::{FontData, FontDefinitions, FontFamily};

use crate::theme::{F_BOLD, F_MEDIUM, F_REGULAR, F_SEMIBOLD};

const REGULAR: &[u8] = include_bytes!("../../../assets/fonts/rajdhani/Rajdhani-Regular.ttf");
const MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/rajdhani/Rajdhani-Medium.ttf");
const SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/rajdhani/Rajdhani-SemiBold.ttf");
const BOLD: &[u8] = include_bytes!("../../../assets/fonts/rajdhani/Rajdhani-Bold.ttf");

/// Font names egui ships in its `default_fonts` bundle. None of these
/// may appear in our definitions; see `audit_default_fonts`.
const EGUI_DEFAULT_FONT_NAMES: &[&str] = &[
    "Ubuntu-Light",
    "Hack",
    "NotoEmoji-Regular",
    "emoji-icon-font",
    "egui-icons",
];

const MAX_FALLBACK_FILES: usize = 6;
const MAX_FALLBACK_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SINGLE_FALLBACK: u64 = 4 * 1024 * 1024;

pub fn install(ctx: &Context) {
    // Start empty: no egui default fonts, by construction.
    let mut fonts = FontDefinitions::empty();
    for (family, bytes) in [
        (F_REGULAR, REGULAR),
        (F_MEDIUM, MEDIUM),
        (F_SEMIBOLD, SEMIBOLD),
        (F_BOLD, BOLD),
    ] {
        fonts.font_data.insert(
            family.to_owned(),
            std::sync::Arc::new(FontData::from_static(bytes)),
        );
        fonts
            .families
            .insert(FontFamily::Name(family.into()), vec![family.to_owned()]);
    }
    if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
        list.insert(0, F_MEDIUM.to_owned());
    }
    // System fallbacks for glyphs Rajdhani lacks (CJK, symbols, …).
    for (index, bytes) in load_system_fallbacks().into_iter().enumerate() {
        let name = format!("system-fallback-{index}");
        fonts.font_data.insert(
            name.clone(),
            std::sync::Arc::new(FontData::from_owned(bytes)),
        );
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.push(name.clone());
        }
        if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
            list.push(name);
        }
    }
    audit_default_fonts(&mut fonts);
    ctx.set_fonts(fonts);
}

/// Warn (and strip) if any egui default font would be used anywhere
/// in the definitions, and verify the proportional family resolves
/// to a font we loaded. With the `default_fonts` feature disabled
/// and `FontDefinitions::empty()` as the starting point this should
/// never fire — it exists so re-enabling the feature, or an epaint
/// change, is caught loudly at startup instead of silently
/// rendering UI text in Ubuntu-Light.
fn audit_default_fonts(fonts: &mut FontDefinitions) {
    let mut stripped: Vec<String> = Vec::new();
    for names in fonts.families.values_mut() {
        names.retain(|name| {
            if EGUI_DEFAULT_FONT_NAMES.contains(&name.as_str()) {
                stripped.push(name.clone());
                false
            } else {
                true
            }
        });
    }
    fonts.font_data.retain(|name, _| {
        if EGUI_DEFAULT_FONT_NAMES.contains(&name.as_str()) {
            if !stripped.contains(name) {
                stripped.push(name.clone());
            }
            false
        } else {
            true
        }
    });
    if !stripped.is_empty() {
        eprintln!(
            "Aperture: warning: egui default font(s) {stripped:?} would have \
             been used; stripped. UI text must come from embedded Rajdhani \
             or system fallbacks (see crates/ui/src/fonts.rs)."
        );
    }
    let proportional_ok = fonts
        .families
        .get(&FontFamily::Proportional)
        .and_then(|names| names.first())
        .is_some_and(|name| fonts.font_data.contains_key(name));
    if !proportional_ok {
        eprintln!(
            "Aperture: warning: no proportional font available; \
             text may not render. Embedded Rajdhani is missing."
        );
    }
    debug_assert!(proportional_ok);
}

fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        dirs.push(PathBuf::from(xdg).join("fonts"));
    }
    if let Ok(home) = std::env::var("HOME") {
        let home = PathBuf::from(home);
        dirs.push(home.join(".local/share/fonts"));
        dirs.push(home.join(".fonts"));
    }
    dirs.push(PathBuf::from("/usr/share/fonts"));
    dirs.push(PathBuf::from("/usr/local/share/fonts"));
    dirs
}

/// Recursively list font files under the system font dirs (depth-limited).
fn font_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in font_dirs() {
        let mut stack = vec![(dir, 0usize)];
        while let Some((path, depth)) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&path) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if depth < 3 {
                        stack.push((path, depth + 1));
                    }
                } else if path.extension().is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf")
                }) {
                    out.push(path);
                }
            }
        }
    }
    out.sort();
    out
}

/// A few system fonts as glyph fallbacks (bounded total size; this
/// replaces egui's bundled Ubuntu-Light fallback role).
fn load_system_fallbacks() -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut total: u64 = 0;
    for path in font_files() {
        if out.len() >= MAX_FALLBACK_FILES {
            break;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let len = bytes.len() as u64;
        if len == 0 || len > MAX_SINGLE_FALLBACK || total + len > MAX_FALLBACK_BYTES {
            continue;
        }
        total += len;
        out.push(bytes);
    }
    out
}
