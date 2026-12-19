//! Title bar: brand mark, the tab strip with its sliding bulge, and
//! window controls. Mirrors `TitleBar.qml` + `TabStrip.qml`: a 38 px
//! bar, an always-laid-out accent rule at its bottom (transparent
//! until viewer tabs exist, so layout never shifts), and one shared
//! bulge outline that slides/stretches to the active tab.

use std::time::Duration;

use eframe::egui::{Align2, Id, PointerButton, Rect, Sense, Stroke, ViewportCommand, pos2, vec2};

use crate::anim::AnimatedRect;
use crate::app::ApertureApp;
use crate::color;
use crate::shapes;
use crate::theme::{F_BOLD, F_MEDIUM, FONT_BASE, font};
use crate::views::{child, paint_text};

const BAR_H: f32 = 38.0;
const TAB_H: f32 = 34.0;
const TAB_SPACING: f32 = 2.0;
const TAB_MAX_W: f32 = 600.0;

impl ApertureApp {
    pub fn paint_titlebar(&mut self, ui: &mut eframe::egui::Ui, rect: Rect, dt: Duration) -> bool {
        let p = self.tokens.palette;
        let painter = ui.painter();
        shapes::fill_rect(painter, rect, p.background);

        // The accent rule the tabs sit on (transparent until viewers).
        if self.has_viewers() {
            shapes::fill_rect(
                painter,
                Rect::from_min_max(
                    pos2(rect.min.x, rect.max.y - 1.0),
                    pos2(rect.max.x, rect.max.y),
                ),
                p.accent,
            );
        }

        // Window dragging (the empty bar area): press-drag moves, a
        // double-click toggles maximize. Tabs/buttons added later
        // sit above this and keep their own clicks.
        let drag = ui.interact(rect, Id::unique("titlebar-drag"), Sense::click_and_drag());
        let ctx = ui.ctx().clone();
        if drag.double_clicked() {
            let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }
        if drag.drag_started_by(PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        let mut unsettled = false;

        // Brand square + wordmark. The square is cap-height (10 px
        // at the 16 px wordmark size) and aligned to the cap: its
        // centre sits 1 px above the bar centre so top and baseline
        // match the "A" (measured against the rendered glyphs).
        let square = Rect::from_center_size(
            pos2(rect.min.x + 17.0, rect.center().y - 1.0),
            vec2(10.0, 10.0),
        );
        shapes::fill_rect(painter, square, p.accent);
        let title_w =
            crate::views::tracked_width(painter, "APERTURE", &font(FONT_BASE, F_BOLD), 2.0);
        crate::views::paint_tracked_text(
            painter,
            pos2(rect.min.x + 34.0, rect.center().y),
            Align2::LEFT_CENTER,
            "APERTURE",
            &font(FONT_BASE, F_BOLD),
            p.text,
            2.0,
        );

        let tabs_x = rect.min.x + 34.0 + title_w + 12.0;
        let controls_w = if self.system.is_tiling {
            0.0
        } else {
            3.0 * BAR_H
        };
        let tabs_max_x = (rect.max.x - controls_w - 12.0).min(tabs_x + TAB_MAX_W);

        if self.has_viewers() {
            unsettled |= self.paint_tabs(ui, rect, tabs_x, tabs_max_x, dt);
        } else {
            self.tab_rects.clear();
            self.bulge = None;
        }

        // Window controls (stacking desktops only).
        if !self.system.is_tiling {
            let mut x = rect.max.x - controls_w;
            let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            for (icon, label) in [
                ("window-minimize", "Minimize"),
                (
                    if maximized {
                        "window-restore"
                    } else {
                        "window-maximize"
                    },
                    "Maximize",
                ),
                ("window-close", "Close window"),
            ] {
                // `window-restore` is not in the curated set; QML
                // swaps label only. Fall back to maximize glyph.
                let glyph = if icon == "window-restore" {
                    "window-maximize"
                } else {
                    icon
                };
                let btn = Rect::from_min_size(pos2(x, rect.min.y), vec2(BAR_H, BAR_H));
                let resp = self.icon_button(ui, btn, glyph, label, 14.0, p.text, false, true);
                if resp.clicked() {
                    match label {
                        "Minimize" => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                        "Maximize" => ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized)),
                        _ => ctx.send_viewport_cmd(ViewportCommand::Close),
                    }
                }
                x += BAR_H;
            }
        }
        unsettled
    }

    // Index loop: tab snapshots are cloned per iteration so painting
    // can mutate self (hover fades, close/activate) mid-loop.
    #[allow(clippy::needless_range_loop)]
    fn paint_tabs(
        &mut self,
        ui: &mut eframe::egui::Ui,
        bar: Rect,
        tabs_x: f32,
        tabs_max_x: f32,
        dt: Duration,
    ) -> bool {
        let p = self.tokens.palette;
        let painter = ui.painter();
        let tab_font = font(FONT_BASE, F_MEDIUM);
        let y0 = bar.max.y - TAB_H;

        let mut rects: Vec<Rect> = Vec::with_capacity(self.tabs.len());
        let mut x = tabs_x;
        for tab in self.tabs.iter() {
            let title = tab.title();
            let text_w = shapes::text_width(painter, &title, &tab_font);
            let w = (text_w + 72.0).clamp(132.0, 220.0);
            let rect = Rect::from_min_size(pos2(x, y0), vec2(w, TAB_H));
            rects.push(rect);
            x += w + TAB_SPACING;
        }
        let active_rect = rects.get(self.active_tab).copied();
        self.tab_rects = rects.clone();

        // Bulge target / animation (settle drives repaint requests).
        let mut unsettled = false;
        if let Some(target) = active_rect {
            match &mut self.bulge {
                None => {
                    self.bulge = Some(AnimatedRect::new(
                        target,
                        self.tokens.duration(self.tokens.slow_ms),
                    ));
                }
                Some(bulge) => {
                    if (bulge.x.target() - target.min.x).abs() > 0.5
                        || (bulge.width.target() - target.width()).abs() > 0.5
                    {
                        bulge.set_target(target, self.tokens.duration(self.tokens.slow_ms));
                    }
                    unsettled = !bulge.settled();
                }
            }
        }

        let mut close_index: Option<usize> = None;
        let mut activate_index: Option<usize> = None;
        for index in 0..self.tabs.len() {
            let (tab_title, tab_subtitle, tab_icon, closable) = {
                let tab = &self.tabs[index];
                (tab.title(), tab.subtitle(), tab.icon(), tab.closable())
            };
            let rect = rects[index];
            if rect.max.x > tabs_max_x + TAB_SPACING {
                continue; // clipped by the strip's max width
            }
            let is_active = index == self.active_tab;
            let pointer = ui.ctx().input(|i| i.pointer.latest_pos());
            let hovered = pointer.is_some_and(|pos| rect.contains(pos));
            let (f, u) = self.hovers.step(
                &format!("tab:{}:{}", tab_subtitle, tab_title),
                hovered && !is_active,
                dt,
                self.tokens.fast_ms,
            );
            unsettled |= u;

            // Inactive hover elevation, stopping 1 px short of the
            // bottom so the accent rule stays visible under it.
            if f > 0.01 {
                let fill_rect = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - 1.0));
                shapes::fill_rect(painter, fill_rect, p.hover_fill(f));
            }

            let tint = if is_active {
                p.accent
            } else {
                color::mix(p.text_muted, p.text, f)
            };
            let content_x = rect.min.x + 8.0;
            self.icons.paint(
                painter,
                ui.ctx(),
                tab_icon,
                pos2(content_x + 8.0, rect.center().y),
                16.0,
                tint,
            );
            let close_w = if closable { 20.0 } else { 0.0 };
            let text_max_w = (rect.width() - 16.0 - 20.0 - close_w - 4.0).max(0.0);
            let shown = shapes::elide_right(painter, &tab_title, &tab_font, text_max_w);
            paint_text(
                painter,
                pos2(content_x + 16.0 + 4.0, rect.center().y),
                Align2::LEFT_CENTER,
                &shown,
                &tab_font,
                tint,
            );

            // Register the tab's own click first and the close button
            // after it: egui hit-testing gives the click to the
            // last-registered (topmost) widget, so the × must come
            // after the full-tab interact or it never sees clicks.
            let resp = ui.interact(rect, Id::unique(("tab", index)), Sense::CLICK);
            resp.clone()
                .on_hover_cursor(eframe::egui::CursorIcon::PointingHand);
            if resp.clicked() {
                activate_index = Some(index);
            }

            if closable {
                let close_rect = Rect::from_center_size(
                    pos2(rect.max.x - 10.0, rect.center().y),
                    vec2(20.0, 20.0),
                );
                let close_resp = self.icon_button(
                    ui,
                    close_rect,
                    "close",
                    &format!("Close {}", tab_title),
                    12.0,
                    tint,
                    false,
                    true,
                );
                if close_resp.clicked() {
                    close_index = Some(index);
                }
            }
            let _ = child; // (child Ui helper kept for other views)
        }

        // The bulge: accent top/left/right, open at the bottom, with
        // a background mask breaking the rule beneath it. Drawn over
        // the tabs but interact-free, so clicks pass to delegates.
        if self.has_viewers()
            && let Some(bulge) = &self.bulge
        {
            let template = active_rect.unwrap_or(bar);
            let r = bulge.rect(template);
            let stroke = Stroke::new(1.0, p.accent);
            painter.line_segment([pos2(r.min.x, r.min.y), pos2(r.max.x, r.min.y)], stroke);
            painter.line_segment([pos2(r.min.x, r.min.y), pos2(r.min.x, r.max.y)], stroke);
            painter.line_segment([pos2(r.max.x, r.min.y), pos2(r.max.x, r.max.y)], stroke);
            shapes::fill_rect(
                painter,
                Rect::from_min_max(pos2(r.min.x, r.max.y - 1.0), pos2(r.max.x, r.max.y)),
                p.background,
            );
        }

        if let Some(index) = close_index {
            self.close_tab(index);
        } else if let Some(index) = activate_index {
            self.activate_tab(index);
        }
        unsettled
    }
}
