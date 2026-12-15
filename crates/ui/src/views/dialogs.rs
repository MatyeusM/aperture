//! Popups (menus), modal dialogs, and the toast. Dialogs follow
//! `decisions/0001`: visible trapped focus with a safe default,
//! Enter/Escape accepted, brand-inverted primary buttons.

use std::time::{Duration, Instant};

use eframe::egui::{
    Align2, Area, Color32, FontId, Frame, Id, Key, Order, Painter, Pos2, Rect, Sense, TextFormat,
    pos2, vec2,
};
use eframe::epaint::text::{LayoutJob, TextWrapping};

use crate::app::ApertureApp;
use crate::color;
use crate::shapes;
use crate::state::{ConfirmAction, Dialog, TextDialogKind};
use crate::theme::{F_MEDIUM, F_SEMIBOLD, FONT_BASE, FONT_LG, FONT_SM, font};
use crate::views::{child, paint_text};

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

impl ApertureApp {
    pub fn paint_popup(&mut self, ui: &mut eframe::egui::Ui, window: Rect) -> bool {
        let Some(popup) = self.popup.clone() else {
            return false;
        };
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.popup = None;
            return false;
        }
        let p = self.tokens.palette;
        let item_font = font(FONT_BASE, F_MEDIUM);
        let painter = ui.painter();
        let label_w = popup
            .items
            .iter()
            .map(|item| shapes::text_width(painter, &item.label, &item_font))
            .fold(0.0f32, f32::max);
        let width = (label_w + 48.0).clamp(220.0, 340.0);
        let height: f32 = popup
            .items
            .iter()
            .map(|item| if item.is_separator() { 9.0 } else { 30.0 })
            .sum::<f32>()
            + 2.0;
        let clamped_x = popup
            .pos
            .x
            .min(window.max.x - width - 4.0)
            .max(window.min.x + 4.0);
        let clamped_y = popup
            .pos
            .y
            .min(window.max.y - height - 4.0)
            .max(window.min.y + 4.0);
        let menu_rect = Rect::from_min_size(pos2(clamped_x, clamped_y), vec2(width, height));

        // Outside click closes (the menu itself is in the foreground
        // layer, so its clicks win on its own rect).
        let outside = ui.interact(window, Id::unique("popup-outside"), Sense::CLICK);
        if outside.clicked() {
            self.popup = None;
            return false;
        }

        let mut chosen: Option<usize> = None;
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        Area::new(Id::unique("popup-menu"))
            .fixed_pos(menu_rect.min)
            .order(Order::Foreground)
            .show(&ctx, |ui| {
                let painter = ui.painter();
                shapes::fill_rect(painter, menu_rect, p.surface_raised);
                shapes::stroke_chamfer(painter, menu_rect, shapes::Cuts::NONE, 1.0, p.border);
                let mut yy = menu_rect.min.y + 1.0;
                for item in popup.items.iter() {
                    if item.is_separator() {
                        shapes::hline(
                            painter,
                            yy + 4.0,
                            (menu_rect.min.x + 8.0)..=(menu_rect.max.x - 8.0),
                            p.border,
                        );
                        yy += 9.0;
                        continue;
                    }
                    let row = Rect::from_min_size(
                        pos2(menu_rect.min.x + 1.0, yy),
                        vec2(menu_rect.width() - 2.0, 30.0),
                    );
                    let hovered = item.enabled && pointer.is_some_and(|pos| row.contains(pos));
                    if hovered {
                        shapes::fill_rect(painter, row, p.accent);
                    }
                    let text_color = if !item.enabled {
                        color::with_alpha(p.text_muted, 0.5)
                    } else if hovered {
                        p.accent_text
                    } else {
                        p.text
                    };
                    let mut text_x = row.min.x + 12.0;
                    if item.checked {
                        self.icons.paint(
                            painter,
                            ui.ctx(),
                            "check",
                            pos2(row.min.x + 13.0, row.center().y),
                            14.0,
                            text_color,
                        );
                        text_x += 20.0;
                    }
                    paint_text(
                        painter,
                        pos2(text_x, row.center().y),
                        Align2::LEFT_CENTER,
                        &item.label,
                        &item_font,
                        text_color,
                    );
                    yy += 30.0;
                }
            });
        // Hit-test rows in the root Ui (the Area is paint-only here).
        let mut yy = menu_rect.min.y + 1.0;
        for (index, item) in popup.items.iter().enumerate() {
            if item.is_separator() {
                yy += 9.0;
                continue;
            }
            let row = Rect::from_min_size(
                pos2(menu_rect.min.x + 1.0, yy),
                vec2(menu_rect.width() - 2.0, 30.0),
            );
            let resp = ui.interact(row, Id::unique(("popup-item", index)), Sense::CLICK);
            if resp.clicked() && item.enabled {
                chosen = Some(index);
            }
            yy += 30.0;
        }
        if let Some(index) = chosen {
            let action = popup.items[index].action.clone();
            self.popup = None;
            self.execute_menu_action(action, &ctx);
        }
        false
    }

    pub fn paint_dialog(&mut self, ui: &mut eframe::egui::Ui, window: Rect) -> bool {
        let Some(dialog) = self.dialog.clone() else {
            return false;
        };
        let ctx = ui.ctx().clone();
        let p = self.tokens.palette;
        let painter = ui.painter();

        // Dim + block the page beneath.
        shapes::fill_rect(painter, window, color::with_alpha(Color32::BLACK, 0.55));
        let _block = ui.interact(window, Id::unique("dialog-block"), Sense::click_and_drag());

        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));

        let width = (window.width() - 32.0).clamp(280.0, 460.0);
        let (title, panel_h) = match &dialog {
            Dialog::Confirm { title, message, .. } => {
                let mh = measure_wrap(painter, message, &font(FONT_BASE, F_MEDIUM), width - 32.0);
                (title.clone(), 16.0 + 28.0 + mh + 20.0 + 40.0 + 16.0)
            }
            Dialog::TextInput { title, .. } => {
                (title.clone(), 16.0 + 28.0 + 22.0 + 12.0 + 40.0 + 16.0)
            }
            Dialog::Properties { .. } => (
                "Properties".to_owned(),
                16.0 + 28.0 + 5.0 * 26.0 + 20.0 + 40.0 + 16.0,
            ),
            Dialog::Shortcuts => (
                "Keyboard shortcuts".to_owned(),
                16.0 + 28.0 + 16.0 * 24.0 + 20.0 + 40.0 + 16.0,
            ),
        };
        let panel = Rect::from_center_size(window.center(), vec2(width, panel_h));
        shapes::chamfer(
            painter,
            panel,
            shapes::Cuts::NONE,
            p.surface_raised,
            1.0,
            p.border,
        );

        let mut y = panel.min.y + 16.0;
        paint_text(
            painter,
            pos2(panel.min.x + 16.0, y + 10.0),
            Align2::LEFT_CENTER,
            &title,
            &font(FONT_LG, F_SEMIBOLD),
            p.text,
        );
        y += 28.0;

        let mut close = escape;
        match &dialog {
            Dialog::Confirm {
                message,
                confirm_label,
                danger,
                action,
                ..
            } => {
                paint_wrap(
                    painter,
                    pos2(panel.min.x + 16.0, y),
                    message,
                    &font(FONT_BASE, F_MEDIUM),
                    p.text,
                    width - 32.0,
                );
                let _ = measure_wrap(painter, message, &font(FONT_BASE, F_MEDIUM), width - 32.0);
                let buttons_y = panel.max.y - 16.0 - 40.0;
                let cancel_rect = Rect::from_min_size(
                    pos2(panel.max.x - 16.0 - 120.0 - 12.0 - 130.0, buttons_y),
                    vec2(130.0, 40.0),
                );
                let confirm_rect = Rect::from_min_size(
                    pos2(panel.max.x - 16.0 - 120.0, buttons_y),
                    vec2(120.0, 40.0),
                );
                // Safe default: danger confirms default to Cancel.
                if enter && !danger {
                    self.confirm_dialog_action(action.clone());
                    self.dialog = None;
                    return false;
                }
                if self
                    .text_button(ui, cancel_rect, "Cancel", false, false, true)
                    .clicked()
                {
                    close = true;
                }
                if self
                    .text_button(ui, confirm_rect, confirm_label, true, *danger, true)
                    .clicked()
                {
                    self.confirm_dialog_action(action.clone());
                    self.dialog = None;
                    return false;
                }
            }
            Dialog::TextInput { label, kind, .. } => {
                paint_text(
                    painter,
                    pos2(panel.min.x + 16.0, y + 8.0),
                    Align2::LEFT_CENTER,
                    label,
                    &font(FONT_SM, F_MEDIUM),
                    p.text_muted,
                );
                y += 22.0;
                let field_rect =
                    Rect::from_min_size(pos2(panel.min.x + 16.0, y), vec2(width - 32.0, 34.0));
                shapes::fill_rect(painter, field_rect, p.surface);
                shapes::stroke_chamfer(painter, field_rect, shapes::Cuts::NONE, 1.0, p.border);
                let text_id = Id::unique("dialog-text");
                ctx.memory_mut(|m| m.request_focus(text_id));
                let mut child_ui = child(ui, field_rect);
                let resp = child_ui.add(
                    eframe::egui::TextEdit::singleline(&mut self.dialog_text)
                        .id(text_id)
                        .desired_width(field_rect.width() - 8.0)
                        .font(font(FONT_BASE, F_MEDIUM))
                        .text_color(p.text)
                        .frame(Frame::NONE),
                );
                if resp.gained_focus() {
                    let text = self.dialog_text.clone();
                    crate::views::select_text_range(
                        ui.ctx(),
                        text_id,
                        eframe::egui::text_selection::CCursorRange::select_all_str(&text),
                    );
                }
                let border = if resp.has_focus() { p.focus } else { p.border };
                let painter = ui.painter();
                shapes::stroke_chamfer(painter, field_rect, shapes::Cuts::NONE, 1.0, border);
                let buttons_y = panel.max.y - 16.0 - 40.0;
                let cancel_rect = Rect::from_min_size(
                    pos2(panel.max.x - 16.0 - 100.0 - 12.0 - 110.0, buttons_y),
                    vec2(110.0, 40.0),
                );
                let ok_rect = Rect::from_min_size(
                    pos2(panel.max.x - 16.0 - 100.0, buttons_y),
                    vec2(100.0, 40.0),
                );
                if enter {
                    self.accept_text_dialog(kind.clone());
                    self.dialog = None;
                    return false;
                }
                if self
                    .text_button(ui, cancel_rect, "Cancel", false, false, true)
                    .clicked()
                {
                    close = true;
                }
                if self
                    .text_button(ui, ok_rect, "OK", true, false, true)
                    .clicked()
                {
                    self.accept_text_dialog(kind.clone());
                    self.dialog = None;
                    return false;
                }
            }
            Dialog::Properties { path } => {
                let rows = self.properties_rows(path);
                for (label, value) in &rows {
                    paint_text(
                        painter,
                        pos2(panel.min.x + 16.0, y + 10.0),
                        Align2::LEFT_CENTER,
                        label,
                        &font(FONT_BASE, F_MEDIUM),
                        p.text_muted,
                    );
                    let shown = shapes::elide_right(
                        painter,
                        value,
                        &font(FONT_BASE, F_MEDIUM),
                        width - 32.0 - 90.0,
                    );
                    paint_text(
                        painter,
                        pos2(panel.min.x + 16.0 + 90.0, y + 10.0),
                        Align2::LEFT_CENTER,
                        &shown,
                        &font(FONT_BASE, F_MEDIUM),
                        p.text,
                    );
                    y += 26.0;
                }
                let ok_rect = Rect::from_min_size(
                    pos2(panel.max.x - 16.0 - 110.0, panel.max.y - 16.0 - 40.0),
                    vec2(110.0, 40.0),
                );
                if enter
                    || self
                        .text_button(ui, ok_rect, "OK", true, false, true)
                        .clicked()
                {
                    close = true;
                }
            }
            Dialog::Shortcuts => {
                for (keys, what) in SHORTCUTS {
                    paint_text(
                        painter,
                        pos2(panel.min.x + 16.0, y + 10.0),
                        Align2::LEFT_CENTER,
                        keys,
                        &font(FONT_BASE, F_SEMIBOLD),
                        p.accent,
                    );
                    paint_text(
                        painter,
                        pos2(panel.min.x + 16.0 + 150.0, y + 10.0),
                        Align2::LEFT_CENTER,
                        what,
                        &font(FONT_BASE, F_MEDIUM),
                        p.text,
                    );
                    y += 24.0;
                }
                let ok_rect = Rect::from_min_size(
                    pos2(panel.max.x - 16.0 - 110.0, panel.max.y - 16.0 - 40.0),
                    vec2(110.0, 40.0),
                );
                if enter
                    || self
                        .text_button(ui, ok_rect, "OK", true, false, true)
                        .clicked()
                {
                    close = true;
                }
            }
        }
        if close {
            self.dialog = None;
        }
        false
    }

    fn confirm_dialog_action(&mut self, action: ConfirmAction) {
        match action {
            ConfirmAction::DeletePermanent(paths) => {
                self.selection.paths.clear();
                self.spawn_op("Deleting…", true, move || {
                    aperture_core::ops::delete_permanent(&paths)
                        .map(|_| "Deleted".to_string())
                        .map_err(|e| e.to_string())
                });
            }
            ConfirmAction::EmptyTrash => {
                self.spawn_op("Emptying trash…", true, move || {
                    aperture_core::ops::empty_trash()
                        .map(|_| "Trash emptied".to_string())
                        .map_err(|e| e.to_string())
                });
            }
        }
    }

    fn accept_text_dialog(&mut self, kind: TextDialogKind) {
        let name = self.dialog_text.trim().to_owned();
        self.dialog_text.clear();
        if name.is_empty() {
            return;
        }
        match kind {
            TextDialogKind::Rename(path) => {
                self.spawn_op("Renaming…", true, move || {
                    aperture_core::ops::rename(&path, &name)
                        .map(|p| format!("Renamed to {}", p.display()))
                        .map_err(|e| e.to_string())
                });
            }
            TextDialogKind::NewFolder => {
                let parent = self.listing.path.clone();
                self.spawn_op("Creating folder…", true, move || {
                    aperture_core::ops::create_folder(&parent, &name)
                        .map(|p| format!("Created {}", p.display()))
                        .map_err(|e| e.to_string())
                });
            }
            TextDialogKind::NewFile => {
                let parent = self.listing.path.clone();
                self.spawn_op("Creating file…", true, move || {
                    aperture_core::ops::create_file_named(&parent, &name)
                        .map(|p| format!("Created {}", p.display()))
                        .map_err(|e| e.to_string())
                });
            }
            TextDialogKind::ArchivePassword(path) => {
                self.archive_loading = true;
                self.archive_error = None;
                crate::worker::spawn_archive_load_pw(self.task_tx.clone(), path, Some(name));
            }
        }
    }

    fn properties_rows(&self, path: &std::path::Path) -> Vec<(String, String)> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let mut kind = "Folder".to_string();
        let mut size = "—".to_string();
        let mut modified = "—".to_string();
        let mut location = path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        if location.is_empty() {
            location = "/".into();
        }
        let found = (0..self.listing.entries.len()).find(|&i| self.listing.path_at(i) == path);
        if let Some(ei) = found {
            let entry = self.listing.entries[ei];
            kind = entry.description().to_owned();
            size = if entry.is_dir() {
                match entry.item_count() {
                    Some(n) => format!("{n} items"),
                    None => "—".into(),
                }
            } else {
                crate::state::format_size(entry.size)
            };
            modified = aperture_core::entry::format_modified(entry.modified());
        } else if path == self.listing.path {
            kind = "Folder".into();
            size = self.listing.summary();
        }
        vec![
            ("Name".into(), name),
            ("Location".into(), location),
            ("Kind".into(), kind),
            ("Size".into(), size),
            ("Modified".into(), modified),
        ]
    }

    pub fn paint_toast(&mut self, ui: &mut eframe::egui::Ui, window: Rect) {
        let Some(toast) = self.toast.clone() else {
            return;
        };
        if Instant::now() >= toast.expires {
            self.toast = None;
            return;
        }
        let p = self.tokens.palette;
        let painter = ui.painter();
        let font_id = font(FONT_BASE, F_MEDIUM);
        let max_text_w = (window.width() - 64.0).min(520.0 - 64.0);
        let text_h = measure_wrap(painter, &toast.message, &font_id, max_text_w.max(40.0));
        let text_w =
            shapes::text_width(painter, &toast.message, &font_id).min(max_text_w.max(40.0));
        let w = (text_w + 64.0).min(window.width() - 32.0);
        let h = text_h.max(20.0) + 32.0;
        let toast_rect = Rect::from_min_size(
            pos2(window.center().x - w / 2.0, window.max.y - 16.0 - 30.0 - h),
            vec2(w, h),
        );
        shapes::chamfer(
            painter,
            toast_rect,
            shapes::Cuts::toast(12.0),
            p.surface_raised,
            1.0,
            if toast.error { p.danger } else { p.accent },
        );
        self.icons.paint(
            painter,
            ui.ctx(),
            if toast.error {
                "alert-circle-outline"
            } else {
                "information-outline"
            },
            pos2(toast_rect.min.x + 24.0, toast_rect.center().y),
            18.0,
            if toast.error { p.danger } else { p.accent },
        );
        paint_wrap(
            painter,
            pos2(toast_rect.min.x + 40.0, toast_rect.min.y + 16.0),
            &toast.message,
            &font_id,
            p.text,
            max_text_w.max(40.0),
        );
        let resp = ui.interact(toast_rect, Id::unique("toast"), Sense::CLICK);
        if resp.clicked() {
            self.toast = None;
        }
        if resp.hovered() {
            // Errors stay until read; hovering pauses expiry.
            if self
                .toast
                .as_mut()
                .is_some_and(|t| Instant::now() < t.expires)
            {
                let ttl = if toast.error { 10_000 } else { 3_400 };
                if let Some(t) = &mut self.toast {
                    t.expires = Instant::now() + Duration::from_millis(ttl);
                }
            }
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
    }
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
    ("Enter, Space", "Open current item"),
    ("F2", "Rename"),
    ("Delete", "Move to trash"),
    ("Shift+Delete", "Delete permanently"),
    ("Ctrl+A", "Select all"),
    ("Ctrl+C / X / V", "Copy / cut / paste"),
    ("Menu, Shift+F10", "Context menu"),
    ("Ctrl+I", "Properties"),
    ("Escape", "Clear selection / close tab"),
    ("Alt+1…9", "Go to place"),
];
