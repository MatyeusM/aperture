//! Settings persistence and view/sort/theme toggles.

use aperture_core::settings::{ThemeMode, ViewMode};

use crate::theme::Tokens;

use super::{ApertureApp, resolve_dark};

impl ApertureApp {
    // -- settings --------------------------------------------------------

    pub fn persist_settings(&self) {
        let settings = self.settings.clone();
        std::thread::spawn(move || {
            let _ = settings.save();
        });
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode) {
        self.settings.theme = mode;
        self.persist_settings();
        self.refresh_tokens();
    }

    pub fn refresh_tokens(&mut self) {
        let dark = resolve_dark(self.settings.theme, self.system_dark, &self.core_theme);
        self.tokens = Tokens::from_core(&self.core_theme, dark, self.settings.animations);
    }

    pub fn toggle_hidden(&mut self) {
        self.settings.show_hidden = !self.settings.show_hidden;
        self.persist_settings();
        // Hidden filtering happens inside the scan options.
        let path = self.listing.path.clone();
        if !path.as_os_str().is_empty() {
            self.start_scan(path, false);
        }
    }

    pub fn set_sort(&mut self, key: aperture_core::sort::SortKey, ascending: bool) {
        self.settings.sort_key = key;
        self.settings.sort_ascending = ascending;
        self.persist_settings();
        let path = self.listing.path.clone();
        if !path.as_os_str().is_empty() {
            self.start_scan(path, false);
        }
    }

    pub fn set_view_mode(&mut self, mode: ViewMode) {
        if self.settings.view_mode == mode {
            return;
        }
        // Preserve the first visible entry across the switch.
        let anchor_visible = self.first_visible_index();
        self.settings.view_mode = mode;
        self.persist_settings();
        if let Some(params) = self.view_params {
            let row_h = params.row_h_for(mode);
            let row = match mode {
                ViewMode::List => anchor_visible,
                ViewMode::Icons => anchor_visible / params.grid_cols.max(1),
            };
            self.scroll.snap_to_row(row, row_h, f32::MAX);
        }
    }

    pub fn first_visible_index(&self) -> usize {
        let Some(params) = self.view_params else {
            return 0;
        };
        let row_h = params.row_h_for(self.settings.view_mode);
        let row = (self.scroll.px.value() / row_h.max(1.0)).floor() as usize;
        match self.settings.view_mode {
            ViewMode::List => row,
            ViewMode::Icons => row * params.grid_cols.max(1),
        }
    }
}
