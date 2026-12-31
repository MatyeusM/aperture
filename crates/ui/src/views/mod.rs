//! Painting. Views are inherent methods on `ApertureApp` split
//! across modules by surface: title bar/tabs, toolbar, sidebar,
//! browser (list + grid), status bar, viewer tabs, dialogs/popups,
//! and keyboard routing. Shared text/button primitives live in
//! `text`/`buttons`; the root layout (`paint`) stays here.

pub mod browser;
pub mod dialogs;
pub mod keyboard;
pub mod sidebar;
pub mod statusbar;
pub mod titlebar;
pub mod toolbar;
pub mod viewer;

mod buttons;
mod text;

pub use text::{
    centered_line_rect, child, paint_text, paint_tracked_text, select_text_range, tracked_width,
};

use std::time::Duration;

use eframe::egui::Ui;

use crate::app::ApertureApp;
use crate::state::TabKind;

impl ApertureApp {
    /// Root layout: title bar, then the active tab's page fills the
    /// rest. Returns whether anything is still animating (the caller
    /// decides repaint scheduling).
    pub fn paint(&mut self, ui: &mut Ui) -> bool {
        let menu_action = self.menus.begin(ui.ctx());
        // Busy cursor while a launched program's window is pending
        // (set before widgets paint so hover cursors can override).
        if self.opening.is_some() {
            ui.ctx().set_cursor_icon(eframe::egui::CursorIcon::Progress);
        }
        let desired_title = match &self.active_tab().kind {
            TabKind::Browser => format!(
                "Aperture — {}",
                crate::app::display_path(&self.listing.path, &self.system.home_dir)
            ),
            _ => format!("Aperture — {}", self.active_tab().title()),
        };
        if desired_title != self.window_title {
            self.window_title = desired_title;
            ui.ctx()
                .send_viewport_cmd(eframe::egui::ViewportCommand::Title(
                    self.window_title.clone(),
                ));
        }
        let rect = ui.max_rect();
        // Frame-rate independent dt for hover fades.
        let dt = ui.ctx().input(|i| i.predicted_dt);
        let dt = if dt == 0.0 {
            Duration::from_millis(16)
        } else {
            Duration::from_secs_f32(dt.clamp(0.001, 0.1))
        };

        let mut title_rect = rect;
        title_rect.max.y = rect.min.y + 38.0;
        let mut unsettled = self.paint_titlebar(ui, title_rect, dt);

        let mut rest = rect;
        rest.min.y += 38.0;
        match &self.active_tab().kind {
            TabKind::Browser => {
                unsettled |= self.paint_browser(ui, rest, dt);
            }
            TabKind::Image(path) => {
                let path = path.clone();
                unsettled |= self.paint_image_viewer(ui, rest, &path, dt);
            }
            TabKind::Archive(path) => {
                let path = path.clone();
                unsettled |= self.paint_archive(ui, rest, &path, dt);
            }
        }

        // An editor opened by a menu action must not see the click that
        // chose the action as an outside click on its first frame.
        if let Some(action) = menu_action {
            self.execute_menu_action(action, ui.ctx());
            ui.ctx().request_repaint();
        }
        unsettled |= self.paint_popup(ui, rect);
        unsettled |= self.paint_dialog(ui, rect);
        self.paint_toast(ui, rect);

        if unsettled || self.listing.loading {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        } else {
            // Slow poll so worker/watcher events land even though
            // egui only wakes on input. A production build would
            // wake winit from the worker threads instead.
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        unsettled
    }
}
