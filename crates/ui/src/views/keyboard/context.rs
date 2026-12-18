//! Context-menu and archive-tab keys, split from the browser key
//! routing in the parent module (same `ApertureApp` impl).

use eframe::egui::{Context, Event, Key};

use crate::app::ApertureApp;

impl ApertureApp {
    pub(super) fn open_caret_context_menu(&mut self) {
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

    pub(super) fn handle_archive_keys(&mut self, ctx: &Context) {
        let pressed = |key: Key| ctx.input(|i| i.key_pressed(key));
        let alt = ctx.input(|i| i.modifiers.alt);
        if pressed(Key::Escape) {
            let active = self.active_tab;
            self.close_tab(active);
            return;
        }
        // Ctrl+C copies the caret entry out of the archive (via
        // extraction) onto the clipboard; Ctrl+V elsewhere then
        // pastes it like any copied file. egui-winit translates
        // Ctrl+C into Event::Copy (clipboard_shortcuts), so accept
        // both, mirroring the browser handler.
        let ctrl = ctx.input(|i| i.modifiers.ctrl);
        let copy = (ctrl && pressed(Key::C))
            || ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy)));
        if copy {
            self.copy_archive_caret();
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
