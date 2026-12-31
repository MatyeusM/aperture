//! Popup menu painting and hit-testing.

use eframe::egui::{Align2, Area, Id, Key, Order, Rect, Sense, pos2, vec2};

use crate::app::ApertureApp;
use crate::color;
use crate::shapes;
use crate::theme::{F_MEDIUM, FONT_BASE, font};
use crate::views::paint_text;

impl ApertureApp {
    pub fn paint_popup(&mut self, ui: &mut eframe::egui::Ui, window: Rect) -> bool {
        let Some(mut popup) = self.popup.as_ref() else {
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
        let bounds = |popup: &crate::state::Popup| {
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
            Rect::from_min_size(pos2(clamped_x, clamped_y), vec2(width, height))
        };
        let mut menu_rect = bounds(popup);

        // Outside click closes (the menu itself is in the foreground
        // layer, so its clicks win on its own rect).
        let outside = ui.interact(window, Id::unique("popup-outside"), Sense::CLICK);
        if (outside.clicked() || outside.secondary_clicked())
            && let Some(pos) = outside.interact_pointer_pos()
            && !menu_rect.contains(pos)
        {
            let replacement = popup.folder_target.as_ref().and_then(|old| {
                let (vi, anchor) = self.folder_menu_at(pos)?;
                (self.is_browser_active()
                    && self.kind_at_visible(vi) == Some(aperture_core::entry::FileKind::Folder)
                    && self.path_at_visible(vi).as_ref() != Some(old))
                .then_some((vi, anchor))
            });
            let Some((vi, anchor)) = replacement else {
                self.popup = None;
                return false;
            };
            if !self.is_selected_visible(vi) {
                self.select_single(vi);
            }
            self.popup = self.file_menu(vi, anchor);
            let Some(next) = self.popup.as_ref() else {
                return false;
            };
            // Paint and register the replacement in this frame, before the
            // next press can hit a stale row or the browser underneath.
            popup = next;
            menu_rect = bounds(popup);
            ctx.request_repaint();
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
            if item.enabled {
                resp.clone()
                    .on_hover_cursor(eframe::egui::CursorIcon::PointingHand);
            }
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
}
