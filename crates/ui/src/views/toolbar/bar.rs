//! Toolbar bar painting: nav buttons, breadcrumbs/location editor,
//! view toggles.

use std::time::Duration;

use eframe::egui::{Align2, Frame, Id, Key, Rect, TextEdit, pos2, vec2};

use aperture_core::settings::ViewMode;

use crate::app::ApertureApp;
use crate::shapes;
use crate::state::{MenuAction, MenuEntry, MenuOrigin, Popup};
use crate::theme::{F_MEDIUM, F_SEMIBOLD, FONT_BASE, FONT_XL, font};
use crate::views::{child, paint_text};

use super::{build_crumbs, fit_crumbs, is_path_like};

impl ApertureApp {
    pub fn open_path_editor(&mut self) {
        self.path_text = self.listing.path.display().to_string();
        self.path_editing = true;
        self.path_focus_pending = true;
    }

    pub fn cancel_path_edit(&mut self) {
        self.set_filter("");
        self.path_editing = false;
    }

    fn accept_path_edit(&mut self) {
        let text = self.path_text.trim().to_owned();
        if text.is_empty() {
            self.cancel_path_edit();
            return;
        }
        if is_path_like(&text) {
            self.set_filter("");
            self.path_editing = false;
            let target = self.expand_path(&text);
            self.navigate(target);
        } else if self.visible_count() == 1 {
            // Sole match: capture it before clearing the filter (the
            // unfiltered listing would open the wrong row).
            let path = self.path_at_visible(0);
            let kind = self.kind_at_visible(0);
            self.set_filter("");
            self.path_editing = false;
            if let (Some(path), Some(kind)) = (path, kind) {
                self.open_classified(path, kind);
            }
        } else {
            self.path_editing = false;
        }
    }

    pub fn paint_toolbar(&mut self, ui: &mut eframe::egui::Ui, rect: Rect, _dt: Duration) -> bool {
        let p = self.tokens.palette;
        let btn = 32.0;
        let cy = rect.center().y;
        let mut x = rect.min.x + 12.0;

        let nav = [
            ("arrow-left", "Back", self.can_go_back()),
            ("arrow-right", "Forward", self.can_go_forward()),
            ("arrow-up", "Parent folder", self.can_go_up()),
        ];
        for (icon, label, enabled) in nav {
            let r = Rect::from_center_size(pos2(x + btn / 2.0, cy), vec2(btn, btn));
            let resp = self.icon_button(ui, r, icon, label, 18.0, p.text, false, enabled);
            if resp.clicked() && enabled {
                match label {
                    "Back" => self.go_back(),
                    "Forward" => self.go_forward(),
                    _ => self.go_up(),
                }
            }
            x += btn + 12.0;
        }

        // Breadcrumbs / location editor fill the middle.
        let right_buttons = 5.0 * btn + 4.0 * 12.0;
        let crumbs_rect = Rect::from_min_size(
            pos2(x, cy - 15.0),
            vec2((rect.max.x - 8.0 - right_buttons - x).max(0.0), 30.0),
        );
        self.paint_breadcrumbs(ui, crumbs_rect);
        x = rect.max.x - 8.0 - right_buttons;

        let toggles = [
            ("eye", "Show hidden files", self.settings.show_hidden),
            (
                "view-list",
                "List view",
                self.settings.view_mode == ViewMode::List,
            ),
            (
                "view-grid",
                "Icons view",
                self.settings.view_mode == ViewMode::Icons,
            ),
        ];
        for (icon, label, active) in toggles {
            let r = Rect::from_center_size(pos2(x + btn / 2.0, cy), vec2(btn, btn));
            let resp = self.icon_button(ui, r, icon, label, 18.0, p.text, active, true);
            if resp.clicked() {
                match label {
                    "Show hidden files" => self.toggle_hidden(),
                    "List view" => self.set_view_mode(ViewMode::List),
                    _ => self.set_view_mode(ViewMode::Icons),
                }
            }
            x += btn + 12.0;
        }

        let sort_rect = Rect::from_center_size(pos2(x + btn / 2.0, cy), vec2(btn, btn));
        let response = self.icon_button(ui, sort_rect, "sort", "Sort", 18.0, p.text, false, true);
        if self.menus.button_clicked(&response, MenuOrigin::Sort) {
            self.menus
                .show(self.sort_menu(pos2(sort_rect.min.x, sort_rect.max.y + 2.0)));
        }
        x += btn + 12.0;
        let more_rect = Rect::from_center_size(pos2(x + btn / 2.0, cy), vec2(btn, btn));
        let response = self.icon_button(
            ui,
            more_rect,
            "dots-vertical",
            "More",
            18.0,
            p.text,
            false,
            true,
        );
        if self.menus.button_clicked(&response, MenuOrigin::More) {
            self.menus
                .show(self.more_menu(pos2(more_rect.min.x, more_rect.max.y + 2.0)));
        }
        false
    }

    fn paint_breadcrumbs(&mut self, ui: &mut eframe::egui::Ui, rect: Rect) {
        let p = self.tokens.palette;

        if self.path_editing {
            let edit_font = font(FONT_BASE, F_MEDIUM);
            // Inset 4 px from the border so the text never touches
            // it (against the focused accent border the first
            // glyph otherwise nearly disappears into it).
            let mut edit_rect = crate::views::centered_line_rect(ui.ctx(), &edit_font, rect);
            edit_rect.min.x += 4.0;
            edit_rect.max.x -= 4.0;
            let mut child_ui = child(ui, edit_rect);
            let painter = ui.painter();
            let focused_border = p.focus;
            shapes::fill_rect(painter, rect, p.surface_raised);
            shapes::stroke_chamfer(painter, rect, shapes::Cuts::NONE, 1.0, p.border);
            let text_id = Id::unique("location-edit");
            if self.path_focus_pending {
                ui.ctx().memory_mut(|m| m.request_focus(text_id));
                self.path_focus_pending = false;
            }
            let edit = TextEdit::singleline(&mut self.path_text)
                .id(text_id)
                .desired_width(edit_rect.width())
                .font(edit_font)
                .text_color(p.text)
                .frame(Frame::NONE);
            let resp = child_ui.add(edit);
            if resp.gained_focus() {
                let text = self.path_text.clone();
                crate::views::select_text_range(
                    ui.ctx(),
                    text_id,
                    eframe::egui::text_selection::CCursorRange::select_all_str(&text),
                );
            }
            let border_color = if resp.has_focus() {
                focused_border
            } else {
                p.border
            };
            shapes::stroke_chamfer(painter, rect, shapes::Cuts::NONE, 1.0, border_color);
            if resp.changed() {
                let text = self.path_text.clone();
                if is_path_like(&text) {
                    self.set_filter("");
                } else {
                    self.set_filter(&text);
                }
            }
            let enter = ui.ctx().input(|i| i.key_pressed(Key::Enter));
            let escape = ui.ctx().input(|i| i.key_pressed(Key::Escape));
            // TextEdit surrenders focus on Enter before we see the
            // response, so accept on was-focused (has or just lost).
            let was_focused = resp.has_focus() || resp.lost_focus();
            if escape && was_focused {
                self.cancel_path_edit();
                ui.ctx().memory_mut(|m| m.surrender_focus(text_id));
            } else if enter && was_focused {
                self.accept_path_edit();
            } else if resp.lost_focus() && self.path_editing {
                self.cancel_path_edit();
            }
            return;
        }

        if rect.width() < 40.0 {
            return;
        }
        let painter = ui.painter();
        let sep_font = font(FONT_XL, F_SEMIBOLD);
        let label_font = font(FONT_BASE, F_SEMIBOLD);
        let mut crumbs = build_crumbs(
            &self.listing.path.display().to_string(),
            &self.system.home_dir.display().to_string(),
        );
        // Narrow windows: collapse/elide so the crumbs never
        // paint over the view-toggle buttons on the right.
        fit_crumbs(painter, &mut crumbs, rect.width(), &sep_font, &label_font);
        let last = crumbs.len().saturating_sub(1);
        let mut x = rect.min.x;
        for (index, crumb) in crumbs.iter().enumerate() {
            if index > 0 {
                let sep_w = shapes::text_width(painter, "›", &sep_font);
                paint_text(
                    painter,
                    pos2(x + sep_w / 2.0, rect.center().y - 2.0),
                    Align2::CENTER_CENTER,
                    "›",
                    &sep_font,
                    p.text_muted,
                );
                x += sep_w;
            }
            let w = shapes::text_width(painter, &crumb.label, &label_font) + 8.0;
            let btn = Rect::from_min_size(pos2(x, rect.min.y), vec2(w, rect.height()));
            let is_last = index == last;
            let label_color = if is_last {
                p.accent
            } else if crumb.ellipsis {
                p.text_muted
            } else {
                p.text
            };
            let resp = self.flat_text_button(ui, btn, &crumb.label, label_color, &label_font);
            if resp.clicked() {
                if is_last {
                    self.open_path_editor();
                } else if !crumb.path.as_os_str().is_empty() {
                    let path = crumb.path.clone();
                    self.execute_menu_action(MenuAction::Navigate(path), ui.ctx());
                }
            }
            if self.menus.context_click(&resp).is_some() && !crumb.path.as_os_str().is_empty() {
                let path = crumb.path.clone();
                self.menus.show(Popup {
                    origin: MenuOrigin::Context,
                    pos: pos2(btn.min.x, btn.max.y + 2.0),
                    items: vec![
                        MenuEntry::item("Copy path", MenuAction::CopyPath(path.clone())),
                        MenuEntry::item(
                            "Open terminal here",
                            MenuAction::OpenTerminal(path.clone()),
                        ),
                        MenuEntry::item("Open in new window", MenuAction::OpenNewWindow(path)),
                    ],
                });
            }
            x += w;
        }
    }
}
