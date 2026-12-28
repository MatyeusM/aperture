//! Settings persistence and view/sort/theme toggles.

use aperture_core::settings::{ThemeMode, ViewMode};

use crate::theme::Tokens;

use super::{ApertureApp, resolve_dark};

impl ApertureApp {
    // -- settings --------------------------------------------------------

    pub fn persist_settings(&self) {
        let _ = self.settings_tx.send(self.settings.clone());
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

pub(super) fn writer(
    tx: std::sync::mpsc::Sender<crate::worker::TaskEvent>,
) -> std::sync::mpsc::Sender<aperture_core::settings::Settings> {
    writer_with(tx, |settings| settings.save().map_err(|e| e.to_string()))
}

fn writer_with(
    tx: std::sync::mpsc::Sender<crate::worker::TaskEvent>,
    mut save: impl FnMut(aperture_core::settings::Settings) -> Result<(), String> + Send + 'static,
) -> std::sync::mpsc::Sender<aperture_core::settings::Settings> {
    let (send, recv) = std::sync::mpsc::channel::<aperture_core::settings::Settings>();
    std::thread::spawn(move || {
        while let Ok(mut settings) = recv.recv() {
            for latest in recv.try_iter() {
                settings = latest;
            }
            if let Err(e) = save(settings) {
                let _ = tx.send(crate::worker::TaskEvent::SettingsError(e));
            }
        }
    });
    send
}

#[test]
fn writer_finishes_with_latest_snapshot() {
    let (events, _) = std::sync::mpsc::channel();
    let (tx, rx) = std::sync::mpsc::channel();
    let writer = writer_with(events, move |s| {
        tx.send(s.icon_size).unwrap();
        Ok(())
    });
    for icon_size in 1..=100 {
        writer
            .send(aperture_core::settings::Settings {
                icon_size,
                ..Default::default()
            })
            .unwrap();
    }
    drop(writer);
    let saved: Vec<_> = rx.into_iter().collect();
    assert!(saved.windows(2).all(|p| p[0] < p[1]));
    assert_eq!(saved.last(), Some(&100));
}
