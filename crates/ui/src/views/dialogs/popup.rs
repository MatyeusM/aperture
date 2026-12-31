//! Popup menu painting and hit-testing.

use eframe::egui::{Align2, Area, Id, Order, Rect, Sense, pos2, vec2};

use crate::app::{ApertureApp, menus::MenuController};
use crate::color;
use crate::shapes;
use crate::theme::{F_MEDIUM, FONT_BASE, font};
use crate::views::paint_text;

impl ApertureApp {
    pub fn paint_popup(&mut self, ui: &mut eframe::egui::Ui, window: Rect) -> bool {
        let Some(popup) = self.menus.current() else {
            return false;
        };
        let ctx = ui.ctx().clone();
        ui.interact(window, MenuController::backdrop_id(), Sense::CLICK);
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
        // Block clicks in separators and borders too.
        ui.interact(menu_rect, Id::unique("popup-surface"), Sense::CLICK);
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let root = ui;
        Area::new(Id::unique("popup-menu"))
            .fixed_pos(menu_rect.min)
            .order(Order::Foreground)
            .interactable(false)
            .show(&ctx, |ui| {
                let painter = ui.painter();
                shapes::fill_rect(painter, menu_rect, p.surface_raised);
                shapes::stroke_chamfer(painter, menu_rect, shapes::Cuts::NONE, 1.0, p.border);
                let mut yy = menu_rect.min.y + 1.0;
                for (index, item) in popup.items.iter().enumerate() {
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
                    let response = root.interact(row, MenuController::row_id(index), Sense::CLICK);
                    if item.enabled {
                        response.on_hover_cursor(eframe::egui::CursorIcon::PointingHand);
                    }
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
        false
    }
}
