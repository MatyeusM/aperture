//! Popups (menus), modal dialogs, and the toast. Dialogs follow
//! `decisions/0001`: visible trapped focus with a safe default,
//! Enter/Escape accepted, brand-inverted primary buttons.

use eframe::egui::{Color32, FontId, Painter, Pos2};
use eframe::epaint::text::{LayoutJob, TextFormat, TextWrapping};

mod actions;
mod popup;
mod toast;
mod windows;

fn measure_wrap(painter: &Painter, text: &str, font_id: &FontId, max_width: f32) -> f32 {
    let mut job = LayoutJob::default();
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: font_id.clone(),
            color: Color32::WHITE,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping {
        max_width,
        ..Default::default()
    };
    painter.layout_job(job).size().y
}

fn paint_wrap(
    painter: &Painter,
    pos: Pos2,
    text: &str,
    font_id: &FontId,
    color: Color32,
    max_width: f32,
) {
    let mut job = LayoutJob::default();
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: font_id.clone(),
            color,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping {
        max_width,
        ..Default::default()
    };
    let galley = painter.layout_job(job);
    painter.galley(pos, galley, color);
}

pub const SHORTCUTS: &[(&str, &str)] = &[
    ("Ctrl+Tab", "Next tab"),
    ("Ctrl+Shift+Tab", "Previous tab"),
    ("Ctrl+W", "Close tab / window"),
    ("Ctrl+L", "Edit path / filter"),
    ("Ctrl+H", "Show hidden files"),
    ("Ctrl+1 / 2", "List / icons view"),
    ("Alt+Left/Right", "Back / forward"),
    ("Alt+Up, Backspace", "Parent folder"),
    ("Arrows", "Move current item"),
    ("Shift+Arrows", "Extend selection"),
    ("PgUp / PgDn", "Page up / down"),
    ("Home / End", "First / last item"),
    ("Enter", "Open current item"),
    ("Space", "Preview current item (images/videos)"),
    ("F2", "Rename"),
    ("Delete", "Move to trash"),
    ("Shift+Delete", "Delete permanently"),
    ("Ctrl+A", "Select all"),
    ("Ctrl+C / X / V", "Copy / cut / paste"),
    ("Menu, Shift+F10", "Context menu"),
    ("Ctrl+I", "Properties"),
    ("Ctrl+Escape", "Cancel latest transfer"),
    ("Escape", "Clear selection / close tab"),
    ("Alt+1…9", "Go to place"),
];
