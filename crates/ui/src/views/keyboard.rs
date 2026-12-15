//! Mode-routed keyboard shortcuts (decisions/0001): keys act on the
//! active tab's current item; there are no focus states or Tab stops
//! in tab content. Text editors and dialogs own the keyboard while
//! open.

use eframe::egui::{Context, Key, ViewportCommand};

use aperture_core::settings::ViewMode;

use crate::app::ApertureApp;
use crate::state::{Dialog, TabKind};

impl ApertureApp {
    pub fn handle_keyboard(&mut self, ctx: &Context) {
        if self.dialog.is_some() {
            return; // dialogs handle their own keys
        }
        let ctrl = ctx.input(|i| i.modifiers.ctrl);
        let shift = ctx.input(|i| i.modifiers.shift);
        let alt = ctx.input(|i| i.modifiers.alt);
        let pressed = |key: Key| ctx.input(|i| i.key_pressed(key));

        // Tab cycling works even while a text editor is open.
        if ctrl && pressed(Key::Tab) {
            self.cycle_tab(!shift);
            return;
        }
        if ctrl && pressed(Key::W) {
            if self.is_browser_active() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else {
                let active = self.active_tab;
                self.close_tab(active);
            }
            return;
        }

        match &self.active_tab().kind {
            TabKind::Image(_) => {
                if pressed(Key::Escape) {
                    let active = self.active_tab;
                    self.close_tab(active);
                } else if pressed(Key::ArrowLeft) {
                    self.viewer_step(-1);
                } else if pressed(Key::ArrowRight) {
                    self.viewer_step(1);
                } else if pressed(Key::Plus) || pressed(Key::Equals) {
                    if let Some(params) = self.view_params {
                        self.viewer_zoom_step(params.rect, 1.25);
                    }
                } else if pressed(Key::Minus) {
                    if let Some(params) = self.view_params {
                        self.viewer_zoom_step(params.rect, 0.8);
                    }
                } else if pressed(Key::Num0) {
                    self.viewer_zoom = None;
                    self.viewer_pan = eframe::egui::Vec2::ZERO;
                } else if pressed(Key::W) {
                    self.viewer_pan.y -= 80.0;
                } else if pressed(Key::S) {
                    self.viewer_pan.y += 80.0;
                } else if pressed(Key::A) {
                    self.viewer_pan.x -= 80.0;
                } else if pressed(Key::D) {
                    self.viewer_pan.x += 80.0;
                }
                return;
            }
            TabKind::Archive(_) => {
                self.handle_archive_keys(ctx);
                return;
            }
            TabKind::Browser => {}
        }

        // Text editors own the rest of the keyboard.
        if self.path_editing || self.edit.is_some() {
            return;
        }

        if ctrl && pressed(Key::L) {
            self.open_path_editor();
            return;
        }
        if ctrl && shift && pressed(Key::S) {
            if let Some(params) = self.view_params {
                let pos = eframe::egui::pos2(params.rect.max.x - 260.0, params.rect.min.y + 48.0);
                self.popup = Some(self.sort_menu(pos));
            }
            return;
        }
        if ctrl && shift && pressed(Key::N) {
            self.edit = Some(crate::state::InlineEdit {
                kind: crate::state::EditKind::NewFolder,
                text: String::new(),
                focus_requested: true,
            });
            return;
        }
        if ctrl && pressed(Key::H) {
            self.toggle_hidden();
            return;
        }
        if ctrl && pressed(Key::Num1) {
            self.set_view_mode(ViewMode::List);
            return;
        }
        if ctrl && pressed(Key::Num2) {
            self.set_view_mode(ViewMode::Icons);
            return;
        }
        if ctrl && pressed(Key::A) {
            self.select_all();
            return;
        }
        if ctrl && pressed(Key::C) {
            self.copy_selection(false, ctx);
            return;
        }
        if ctrl && pressed(Key::X) {
            self.copy_selection(true, ctx);
            return;
        }
        if ctrl && pressed(Key::V) {
            self.paste();
            return;
        }
        if ctrl && pressed(Key::I) {
            if let Some(caret) = self.selection.caret
                && let Some(path) = self.path_at_visible(caret)
            {
                self.dialog = Some(Dialog::Properties { path });
            }
            return;
        }
        // Place/device shortcuts by position.
        if alt && !ctrl {
            let keys = [
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
                Key::Num8,
                Key::Num9,
            ];
            if let Some(pos) = keys.iter().position(|&key| pressed(key)) {
                if shift {
                    if let Some(device) = self.devices.get(pos) {
                        let path = device.path.clone();
                        self.navigate(path);
                    }
                } else if let Some(place) = self.places.get(pos) {
                    let path = place.path.clone();
                    let id = place.id.clone();
                    self.settings.record_place_use(&id);
                    self.persist_settings();
                    self.refresh_places();
                    self.navigate(path);
                }
                return;
            }
        }
        if alt && pressed(Key::ArrowLeft) {
            self.go_back();
            return;
        }
        if alt && pressed(Key::ArrowRight) {
            self.go_forward();
            return;
        }
        if (alt && pressed(Key::ArrowUp)) || pressed(Key::Backspace) {
            self.go_up();
            return;
        }
        if pressed(Key::F2) {
            let target = self
                .selection
                .caret
                .and_then(|caret| self.path_at_visible(caret));
            if let Some(path) = target {
                self.edit = Some(crate::state::InlineEdit {
                    kind: crate::state::EditKind::Rename(path.clone()),
                    text: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    focus_requested: true,
                });
            }
            return;
        }
        if shift && pressed(Key::F10) {
            self.open_caret_context_menu();
            return;
        }
        if shift && pressed(Key::Delete) {
            let paths = self.visible_selected_paths();
            if !paths.is_empty() {
                self.dialog = Some(Dialog::Confirm {
                    title: "Delete permanently".into(),
                    message: format!(
                        "Delete {} item(s) permanently? This cannot be undone.",
                        paths.len()
                    ),
                    confirm_label: "Delete permanently".into(),
                    danger: true,
                    action: crate::state::ConfirmAction::DeletePermanent(paths),
                });
            }
            return;
        }
        if pressed(Key::Delete) {
            self.trash_selection();
            return;
        }
        if pressed(Key::Escape) {
            if self.popup.is_some() {
                self.popup = None;
            } else {
                self.clear_selection();
            }
            return;
        }
        if shift && pressed(Key::Q) {
            self.dialog = Some(Dialog::Shortcuts);
            return;
        }

        // Current-item movement.
        let cols = self.view_params.map_or(1, |p| p.grid_cols.max(1)) as i32;
        let vertical = |direction: i32, extend: bool, this: &mut ApertureApp| {
            let delta = match this.settings.view_mode {
                ViewMode::List => direction,
                ViewMode::Icons => direction * cols,
            };
            this.move_caret(delta, extend);
            this.ensure_caret_visible();
        };
        if pressed(Key::ArrowUp) {
            vertical(-1, shift, self);
        } else if pressed(Key::ArrowDown) {
            vertical(1, shift, self);
        } else if pressed(Key::ArrowLeft) {
            self.move_caret(-1, shift);
            self.ensure_caret_visible();
        } else if pressed(Key::ArrowRight) {
            self.move_caret(1, shift);
            self.ensure_caret_visible();
        } else if pressed(Key::PageUp) {
            let delta = self.page_delta(-1);
            self.move_caret(delta, shift);
            self.ensure_caret_visible();
        } else if pressed(Key::PageDown) {
            let delta = self.page_delta(1);
            self.move_caret(delta, shift);
            self.ensure_caret_visible();
        } else if pressed(Key::Home) {
            if let Some(caret) = self.caret_or_first() {
                self.move_caret(-(caret as i32), shift);
                self.ensure_caret_visible();
            }
        } else if pressed(Key::End) {
            if let Some(caret) = self.caret_or_first() {
                let last = self.visible_count().saturating_sub(1) as i32;
                self.move_caret(last - caret as i32, shift);
                self.ensure_caret_visible();
            }
        } else if (pressed(Key::Enter) || pressed(Key::Space))
            && let Some(caret) = self.selection.caret
        {
            self.open_row(caret);
        }
    }

    fn open_caret_context_menu(&mut self) {
        let Some(caret) = self.selection.caret else {
            return;
        };
        let pos = self
            .caret_rect
            .map(|rect| eframe::egui::pos2(rect.min.x + 12.0, rect.max.y))
            .unwrap_or_else(|| eframe::egui::Pos2::ZERO);
        if let Some(popup) = self.file_menu(caret, pos) {
            self.popup = Some(popup);
        }
    }

    fn handle_archive_keys(&mut self, ctx: &Context) {
        let pressed = |key: Key| ctx.input(|i| i.key_pressed(key));
        let alt = ctx.input(|i| i.modifiers.alt);
        if pressed(Key::Escape) {
            let active = self.active_tab;
            self.close_tab(active);
            return;
        }
        if pressed(Key::Backspace) || (alt && pressed(Key::ArrowUp)) {
            if let Some(parent) = self.archive_listing().and_then(|l| l.parent()) {
                self.archive_dir = parent;
                self.archive_caret = None;
            }
            return;
        }
        let Some(listing) = self.archive_listing() else {
            return;
        };
        let count = listing.entries.len() as i32;
        if count == 0 {
            return;
        }
        let caret = self.archive_caret.unwrap_or(0);
        let move_to = |target: i32| target.clamp(0, count - 1) as usize;
        if pressed(Key::ArrowDown) {
            self.archive_caret = Some(move_to(caret as i32 + 1));
        } else if pressed(Key::ArrowUp) {
            self.archive_caret = Some(move_to(caret as i32 - 1));
        } else if pressed(Key::PageDown) {
            self.archive_caret = Some(move_to(caret as i32 + 10));
        } else if pressed(Key::PageUp) {
            self.archive_caret = Some(move_to(caret as i32 - 10));
        } else if pressed(Key::Home) {
            self.archive_caret = Some(0);
        } else if pressed(Key::End) {
            self.archive_caret = Some((count - 1) as usize);
        } else if pressed(Key::Enter) || pressed(Key::Space) {
            self.archive_open_caret();
        }
    }
}
