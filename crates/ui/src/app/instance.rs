//! Construction and derived/read-only state accessors.

use std::path::PathBuf;
use std::sync::mpsc::channel;

use aperture_core::entry::FileKind;
use aperture_core::listing::ListingOptions;
use aperture_core::settings::Settings;
use aperture_core::theme::Theme as CoreTheme;
use eframe::egui::Vec2;

use crate::anim::{Animated, HoverFades};
use crate::icons::IconCache;
use crate::state::{Listing, Scroll, Selection, Tab, TabKind};
use crate::theme::Tokens;
use crate::worker::{self, TaskEvent};

use super::{ApertureApp, normalized, resolve_dark, system_dark};

impl ApertureApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_path: Option<PathBuf>) -> Self {
        Self::with_request(cc, crate::Startup::Open(initial_path))
    }
    pub(crate) fn with_request(cc: &eframe::CreationContext<'_>, request: crate::Startup) -> Self {
        let ctx = &cc.egui_ctx;
        crate::fonts::install(ctx);

        let system = aperture_core::system::detect();
        let settings = Settings::load(&system);
        let core_theme = CoreTheme::load()
            .ok()
            .flatten()
            .unwrap_or_else(CoreTheme::builtin);
        let system_dark = system_dark(ctx);
        let mut app = Self::model(system, settings, core_theme, system_dark);
        app.tokens.apply(ctx);
        app.settings_tx = super::settings::writer(app.task_tx.clone());
        app.place_probes = aperture_core::places::places_for_with(
            &app.system,
            &app.settings.place_usage,
            &app.place_dirs,
        )
        .into_iter()
        .filter(|place| !place.always_visible())
        .map(|place| worker::spawn_place_probe(app.task_tx.clone(), place))
        .collect();
        app.sidebar_probes = worker::spawn_sidebar(app.task_tx.clone());
        app.refresh_places();

        app.start_request(request);
        app
    }

    pub(super) fn start_request(&mut self, request: crate::Startup) {
        match request {
            crate::Startup::Open(Some(path)) => self.start_scan(path, true),
            crate::Startup::Open(None) => {
                self.scan(self.settings.restore_path(&self.system), true, false)
            }
            crate::Startup::Folder(path) => self.scan(path, true, false),
            crate::Startup::Reveal {
                folder,
                items,
                properties,
            } => {
                self.scan(folder, true, false);
                self.reveal = Some((items, properties));
            }
        }
    }

    pub(super) fn model(
        system: aperture_core::system::SystemInfo,
        settings: Settings,
        core_theme: CoreTheme,
        system_dark: bool,
    ) -> Self {
        let dark = resolve_dark(settings.theme, system_dark, &core_theme);
        let tokens = Tokens::from_core(&core_theme, dark, settings.animations);
        let (scan_tx, scan_rx) = channel();
        let (task_tx, task_rx) = channel::<TaskEvent>();
        let place_dirs = aperture_core::XdgDirs::detect();
        let sidebar_px = Animated::new(
            if settings.sidebar_visible {
                tokens.sidebar_width
            } else {
                0.0
            },
            tokens.duration(tokens.slow_ms),
        );

        Self {
            tokens,
            core_theme,
            settings,
            system,
            system_dark,
            places: Vec::new(),
            place_dirs,
            visible_places: Default::default(),
            place_probes: Vec::new(),
            sidebar_probes: Vec::new(),
            devices: Vec::new(),
            trash_empty: true,
            listing: Listing::default(),
            reveal: None,
            scroll_to_reveal: false,
            visible: Vec::new(),
            filter: String::new(),
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            tabs: vec![Tab::browser()],
            active_tab: 0,
            selection: Selection::default(),
            drag: None,
            opening: None,
            drop_hover: false,
            hover_entry: None,
            preview: None,
            preview_request: None,
            scroll: Scroll::new(),
            view_params: None,
            caret_rect: None,
            window_title: String::new(),
            scan_tx_keep: scan_tx,
            scan_rx,
            task_rx,
            settings_tx: channel().0,
            task_tx,
            generation: 0,
            scan_cancel: Default::default(),
            refresh_pending: false,
            counts: Default::default(),
            watcher: std::sync::Arc::new(std::sync::Mutex::new(None)),
            watcher_generation: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            path_editing: false,
            path_focus_pending: false,
            path_text: String::new(),
            edit: None,
            menus: Default::default(),
            dialog: None,
            dialog_text: String::new(),
            toast: None,
            ops: Vec::new(),
            next_op_id: 0,
            clipboard: Vec::new(),
            clipboard_cut: false,
            clipboard_version: 0,
            icons: IconCache::default(),
            hovers: HoverFades::default(),
            sidebar_px,
            tab_rects: Vec::new(),
            bulge: None,
            viewer_path: None,
            viewer_tex: None,
            viewer_size: (0, 0),
            viewer_zoom: None,
            viewer_pan: Vec2::ZERO,
            viewer_loading: false,
            viewer_archive: None,
            archive_step_pending: false,
            archive_loaded_path: None,
            archive_info: None,
            archive_dir: String::new(),
            archive_loading: false,
            archive_error: None,
            archive_caret: None,
            marquee: None,
            last_click: None,
        }
    }

    pub fn refresh_places(&mut self) {
        self.places = aperture_core::places::places_for_with(
            &self.system,
            &self.settings.place_usage,
            &self.place_dirs,
        );
        self.places
            .retain(|p| p.always_visible() || self.visible_places.contains(&p.id));
    }

    pub(super) fn probe_places(&self) {
        for probe in &self.place_probes {
            let _ = probe.try_send(());
        }
    }

    // -- derived state -------------------------------------------------

    pub fn active_tab(&self) -> &Tab {
        &self.tabs[self.active_tab]
    }

    pub fn is_browser_active(&self) -> bool {
        matches!(self.active_tab().kind, TabKind::Browser)
    }

    pub fn has_viewers(&self) -> bool {
        self.tabs.len() > 1
    }

    pub fn can_go_back(&self) -> bool {
        !self.back_stack.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward_stack.is_empty()
    }

    pub fn can_go_up(&self) -> bool {
        self.listing.path.parent().is_some()
    }

    pub fn is_trash(&self) -> bool {
        aperture_core::places::is_trash_files_dir(&self.listing.path)
    }

    pub fn visible_count(&self) -> usize {
        self.visible.len()
    }

    pub fn entry_at_visible(&self, vi: usize) -> Option<usize> {
        self.visible.get(vi).copied()
    }

    pub fn path_at_visible(&self, vi: usize) -> Option<PathBuf> {
        self.entry_at_visible(vi).map(|ei| self.listing.path_at(ei))
    }

    pub fn kind_at_visible(&self, vi: usize) -> Option<FileKind> {
        self.entry_at_visible(vi)
            .map(|ei| self.listing.entries[ei].kind)
    }

    pub fn is_selected_visible(&self, vi: usize) -> bool {
        self.path_at_visible(vi)
            .is_some_and(|p| self.selection.paths.contains(&p))
    }

    pub fn is_text_editing(&self) -> bool {
        self.path_editing || self.edit.is_some() || self.dialog.is_some()
    }

    pub(super) fn listing_options(&self) -> ListingOptions {
        ListingOptions {
            show_hidden: self.settings.show_hidden,
            hide_desktop: !self.system.has_desktop,
            desktop_dir: self.system.desktop_dir.clone(),
            sort: self.settings.sort_key,
            ascending: self.settings.sort_ascending,
        }
    }

    // -- navigation -----------------------------------------------------

    /// Expand `~` and `./`/`../` lexically (no filesystem access).
    pub fn expand_path(&self, text: &str) -> PathBuf {
        let text = text.trim();
        let expanded = if let Some(rest) = text.strip_prefix("~/") {
            self.system.home_dir.join(rest)
        } else if text == "~" {
            self.system.home_dir.clone()
        } else if let Some(rest) = text.strip_prefix("./") {
            self.listing.path.join(rest)
        } else if let Some(rest) = text.strip_prefix("../") {
            self.listing
                .path
                .parent()
                .map(|p| p.join(rest))
                .unwrap_or_else(|| PathBuf::from(text))
        } else if text.starts_with('/') {
            PathBuf::from(text)
        } else {
            self.listing.path.join(text)
        };
        normalized(expanded)
    }
}
