//! Sidebar: Places (usage-ordered XDG folders + Trash) and Devices
//! with free-space bars. Animated width like QML; rows clip when the
//! sidebar is collapsing.

use std::time::Duration;

use eframe::egui::{Align2, Color32, Id, Rect, Sense, pos2, vec2};

use crate::app::ApertureApp;
use crate::color;
use crate::shapes;
use crate::state::{MenuAction, MenuEntry, MenuOrigin, Popup};
use crate::theme::{F_MEDIUM, F_SEMIBOLD, FONT_BASE, FONT_SM, font};
use crate::views::paint_text;

impl ApertureApp {
    pub fn paint_sidebar(&mut self, ui: &mut eframe::egui::Ui, rect: Rect, _dt: Duration) -> bool {
        if rect.width() < 24.0 {
            return false;
        }
        let p = self.tokens.palette;
        let painter = ui.painter();
        shapes::fill_rect(painter, rect, p.surface);
        // Right border.
        shapes::fill_rect(
            painter,
            Rect::from_min_max(pos2(rect.max.x - 1.0, rect.min.y), rect.max),
            p.border,
        );

        // Qt layout: 8 px content margin + PLACES top margin 8, so
        // the label row starts 16 px below the sidebar top.
        let mut y = rect.min.y + 16.0;
        y = self.sidebar_section(ui, rect, y, "PLACES");
        // Places (snapshot first: clicks mutate places via usage).
        let places = self.places.clone();
        for place in &places {
            if y + 34.0 > rect.max.y {
                break;
            }
            let row =
                Rect::from_min_size(pos2(rect.min.x + 8.0, y), vec2(rect.width() - 16.0, 34.0));
            let selected = self.listing.path == place.path;
            let pointer = ui.ctx().input(|i| i.pointer.latest_pos());
            let hovered = pointer.is_some_and(|pos| row.contains(pos));
            let (f, _) = self.hovers.step(
                &format!("place:{}", place.id),
                hovered,
                Duration::from_millis(16),
                self.tokens.fast_ms,
            );
            if f > 0.01 {
                shapes::chamfer(
                    painter,
                    row,
                    shapes::Cuts::TR8,
                    p.hover_fill(f),
                    0.0,
                    Color32::TRANSPARENT,
                );
            }
            let mut text_x = row.min.x + 8.0;
            if selected {
                shapes::fill_rect(
                    painter,
                    Rect::from_min_size(pos2(text_x, row.center().y - 8.0), vec2(3.0, 16.0)),
                    p.accent,
                );
                text_x += 3.0 + 8.0;
            }
            let icon_name = if place.id == "trash" {
                if self.trash_empty {
                    "trash-can-outline"
                } else {
                    "trash-can"
                }
            } else {
                place.icon.as_str()
            };
            let tint = if selected { p.accent } else { p.text_muted };
            self.icons.paint(
                painter,
                ui.ctx(),
                icon_name,
                pos2(text_x + 10.0, row.center().y),
                20.0,
                tint,
            );
            let label_color = if selected { p.text } else { p.text_muted };
            let name_font = font(FONT_BASE, F_SEMIBOLD);
            let shown = shapes::elide_right(
                painter,
                &place.name,
                &name_font,
                (row.max.x - 8.0 - (text_x + 20.0 + 8.0)).max(0.0),
            );
            paint_text(
                painter,
                pos2(text_x + 20.0 + 8.0, row.center().y),
                Align2::LEFT_CENTER,
                &shown,
                &name_font,
                label_color,
            );
            let resp = ui.interact(row, Id::unique(("place", &place.id)), Sense::CLICK);
            resp.clone()
                .on_hover_cursor(eframe::egui::CursorIcon::PointingHand);
            if resp.clicked() {
                let place = place.clone();
                self.execute_menu_action(MenuAction::Navigate(place.path.clone()), ui.ctx());
            }
            if self.menus.context_click(&resp).is_some() && place.id == "trash" {
                self.menus.show(Popup {
                    origin: MenuOrigin::Context,
                    pos: pos2(row.min.x, row.max.y + 2.0),
                    items: vec![
                        MenuEntry {
                            label: "Restore all items".into(),
                            enabled: !self.trash_empty,
                            checked: false,
                            action: MenuAction::RestoreAllTrash,
                        },
                        MenuEntry {
                            label: "Empty trash…".into(),
                            enabled: !self.trash_empty,
                            checked: false,
                            action: MenuAction::EmptyTrash,
                        },
                    ],
                });
            }
            y += 34.0;
        }

        // Qt: DEVICES top margin 12 (+ 4 spacing) below Places.
        y += 16.0;
        y = self.sidebar_section(ui, rect, y, "DEVICES");
        let devices = self.devices.clone();
        for device in &devices {
            if y + 40.0 > rect.max.y {
                break;
            }
            let row =
                Rect::from_min_size(pos2(rect.min.x + 8.0, y), vec2(rect.width() - 16.0, 40.0));
            let selected = self.listing.path == device.path;
            let pointer = ui.ctx().input(|i| i.pointer.latest_pos());
            let hovered = pointer.is_some_and(|pos| row.contains(pos));
            let (f, _) = self.hovers.step(
                &format!("device:{}", device.id),
                hovered,
                Duration::from_millis(16),
                self.tokens.fast_ms,
            );
            if f > 0.01 {
                shapes::chamfer(
                    painter,
                    row,
                    shapes::Cuts::TR8,
                    p.hover_fill(f),
                    0.0,
                    Color32::TRANSPARENT,
                );
            }
            self.icons.paint(
                painter,
                ui.ctx(),
                &device.icon,
                pos2(row.min.x + 8.0 + 15.0, row.center().y),
                30.0,
                if selected { p.accent } else { p.text_muted },
            );
            let name_font = font(FONT_BASE, F_SEMIBOLD);
            let size_font = font(FONT_BASE, F_MEDIUM);
            let col_x = row.min.x + 8.0 + 34.0;
            let col_w = (row.max.x - 8.0 - col_x).max(0.0);
            let size_label = format!(" · {}", device.total_label);
            let size_w = shapes::text_width(painter, &size_label, &size_font);
            let name_shown =
                shapes::elide_right(painter, &device.name, &name_font, (col_w - size_w).max(0.0));
            let name_w = shapes::text_width(painter, &name_shown, &name_font);
            // Text + bar form one centred block (Qt: ~22 px text,
            // 4 px gap, 6 px bar in the 40 px row).
            let text_y = row.center().y - 8.0;
            paint_text(
                painter,
                pos2(col_x, text_y),
                Align2::LEFT_CENTER,
                &name_shown,
                &name_font,
                p.text,
            );
            paint_text(
                painter,
                pos2(col_x + name_w, text_y),
                Align2::LEFT_CENTER,
                &size_label,
                &size_font,
                p.text_muted,
            );
            // Usage bar: track is text at 20%, fill is accent.
            let bar = Rect::from_min_size(pos2(col_x, row.center().y + 8.0), vec2(col_w, 6.0));
            shapes::fill_rect(painter, bar, color::with_alpha(p.text, 0.2));
            if device.total_space > 0 {
                let used = (bar.width()
                    * ((device.total_space - device.available_space) as f32
                        / device.total_space as f32))
                    .clamp(0.0, bar.width());
                shapes::fill_rect(
                    painter,
                    Rect::from_min_size(bar.min, vec2(used, 6.0)),
                    p.accent,
                );
            }
            let resp = ui.interact(row, Id::unique(("device", &device.id)), Sense::CLICK);
            resp.clone()
                .on_hover_cursor(eframe::egui::CursorIcon::PointingHand);
            if resp.clicked() {
                let path = device.path.clone();
                self.execute_menu_action(MenuAction::Navigate(path), ui.ctx());
            }
            y += 40.0;
        }
        false
    }

    fn sidebar_section(&self, ui: &eframe::egui::Ui, rect: Rect, y: f32, label: &str) -> f32 {
        let p = self.tokens.palette;
        let painter = ui.painter();
        // Label row is 20 px (square + text centred in it), then
        // 4 px spacing before the first row: returns y + 24.
        shapes::fill_rect(
            painter,
            Rect::from_min_size(pos2(rect.min.x + 8.0, y + 7.0), vec2(6.0, 6.0)),
            p.accent,
        );
        crate::views::paint_tracked_text(
            painter,
            pos2(rect.min.x + 8.0 + 6.0 + 8.0, y + 10.0),
            Align2::LEFT_CENTER,
            label,
            &font(FONT_SM, F_MEDIUM),
            p.text_muted,
            2.0,
        );
        y + 24.0
    }
}
