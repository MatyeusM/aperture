//! The egui application: state, worker plumbing, navigation and
//! keyboard routing. Painting lives in `views/`; this file owns the
//! model and turns worker events into state changes.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use aperture_core::archive::ArchiveInfo;
use aperture_core::devices::Device;
use aperture_core::entry::FileKind;
use aperture_core::listing::ListingOptions;
use aperture_core::places::Place;
use aperture_core::settings::{Settings, ThemeMode, ViewMode};
use aperture_core::system::SystemInfo;
use aperture_core::theme::Theme as CoreTheme;
use aperture_core::watch::FolderWatcher;
use eframe::egui::{self, Context, Rect, TextureHandle, Ui, Vec2};

use crate::anim::{Animated, AnimatedRect, HoverFades};
use crate::icons::IconCache;
use crate::state::{
    ConfirmAction, Dialog, EditKind, InlineEdit, Listing, MenuAction, Popup, Scroll, Selection,
    Tab, TabKind, Toast,
};
use crate::theme::Tokens;
use crate::worker::{self, ScanEvent, TaskEvent};

/// Last browser viewport geometry, captured during paint so keyboard
/// movement and view-mode switching can do page/anchor maths without
/// painting first.
#[derive(Debug, Clone, Copy)]
pub struct ViewParams {
    pub rect: Rect,
    pub list_row_h: f32,
    pub grid_row_h: f32,
    pub grid_cols: usize,
}

pub struct ApertureApp {
    pub tokens: Tokens,
    pub core_theme: CoreTheme,
    pub settings: Settings,
    pub system: SystemInfo,
    pub system_dark: bool,
    pub places: Vec<Place>,
    pub devices: Vec<Device>,
    pub trash_empty: bool,

    pub listing: Listing,
    pub visible: Vec<usize>,
    pub filter: String,
    pub back_stack: Vec<PathBuf>,
    pub forward_stack: Vec<PathBuf>,

    pub tabs: Vec<Tab>,
    pub active_tab: usize,

    pub selection: Selection,
    pub drag: Option<crate::state::DragState>,
    pub opening: Option<crate::state::OpeningState>,
    /// An OS file drag hovers over the window (drop highlight).
    pub drop_hover: bool,
    /// Currently hovered entry (path, since, cell rect) for previews.
    pub hover_entry: Option<(PathBuf, Instant, Rect)>,
    pub preview: Option<crate::state::HoverPreview>,
    pub scroll: Scroll,
    pub view_params: Option<ViewParams>,
    /// Screen rect of the caret row/cell from the last paint (context
    /// menu anchoring for keyboard invocation).
    pub caret_rect: Option<Rect>,

    pub window_title: String,
    pub scan_tx_keep: std::sync::mpsc::Sender<ScanEvent>,
    pub scan_rx: Receiver<ScanEvent>,
    pub task_rx: Receiver<TaskEvent>,
    pub task_tx: std::sync::mpsc::Sender<TaskEvent>,
    pub generation: u64,
    pub watcher: Option<FolderWatcher>,

    pub path_editing: bool,
    pub path_focus_pending: bool,
    pub path_text: String,
    pub edit: Option<InlineEdit>,
    pub popup: Option<Popup>,
    pub dialog: Option<Dialog>,
    pub dialog_text: String,
    pub toast: Option<Toast>,
    pub op_pending: Option<String>,

    pub clipboard: Vec<PathBuf>,
    pub clipboard_cut: bool,

    pub icons: IconCache,
    pub hovers: HoverFades,
    pub sidebar_px: Animated,
    pub tab_rects: Vec<Rect>,
    pub bulge: Option<AnimatedRect>,

    // Image viewer tab.
    pub viewer_path: Option<PathBuf>,
    pub viewer_tex: Option<TextureHandle>,
    pub viewer_size: (u32, u32),
    pub viewer_zoom: Option<f32>,
    pub viewer_pan: Vec2,
    pub viewer_loading: bool,

    // Archive tab.
    pub archive_loaded_path: Option<PathBuf>,
    pub archive_info: Option<ArchiveInfo>,
    pub archive_dir: String,
    pub archive_loading: bool,
    pub archive_error: Option<String>,
    pub archive_caret: Option<usize>,

    /// Grid rubber-band in content coordinates (relative to the grid
    /// view's top-left, unscrolled).
    pub marquee: Option<Marquee>,
    pub last_click: Option<(usize, Instant)>,
}

#[derive(Debug, Clone)]
pub struct Marquee {
    pub start: egui::Pos2,
    pub current: egui::Pos2,
    pub ctrl: bool,
    pub base: HashSet<PathBuf>,
}

impl ApertureApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_path: Option<PathBuf>) -> Self {
        let ctx = &cc.egui_ctx;
        crate::fonts::install(ctx);

        let system = aperture_core::system::detect();
        let settings = Settings::load(&system);
        let core_theme = CoreTheme::load()
            .ok()
            .flatten()
            .unwrap_or_else(CoreTheme::builtin);
        let system_dark = system_dark(ctx);
        let dark = resolve_dark(settings.theme, system_dark, &core_theme);
        let tokens = Tokens::from_core(&core_theme, dark, settings.animations);
        tokens.apply(ctx);

        let (scan_tx, scan_rx) = channel();
        let (task_tx, task_rx) = channel::<TaskEvent>();

        let places = aperture_core::places::places_for_usage(&system, &settings.place_usage);
        worker::spawn_devices(task_tx.clone());
        worker::spawn_trash_empty(task_tx.clone());

        let sidebar_px = Animated::new(
            if settings.sidebar_visible {
                tokens.sidebar_width
            } else {
                0.0
            },
            tokens.duration(tokens.slow_ms),
        );

        let mut app = Self {
            tokens,
            core_theme,
            settings,
            system,
            system_dark,
            places,
            devices: Vec::new(),
            trash_empty: true,
            listing: Listing::default(),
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
            scroll: Scroll::new(),
            view_params: None,
            caret_rect: None,
            window_title: String::new(),
            scan_tx_keep: scan_tx,
            scan_rx,
            task_rx,
            task_tx,
            generation: 0,
            watcher: None,
            path_editing: false,
            path_focus_pending: false,
            path_text: String::new(),
            edit: None,
            popup: None,
            dialog: None,
            dialog_text: String::new(),
            toast: None,
            op_pending: None,
            clipboard: Vec::new(),
            clipboard_cut: false,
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
            archive_loaded_path: None,
            archive_info: None,
            archive_dir: String::new(),
            archive_loading: false,
            archive_error: None,
            archive_caret: None,
            marquee: None,
            last_click: None,
        };
        let initial = initial_path.unwrap_or_else(|| app.settings.restore_path(&app.system));
        app.start_scan(initial, true);
        app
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

    fn listing_options(&self) -> ListingOptions {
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

    pub fn navigate(&mut self, path: PathBuf) {
        let path = normalized(path);
        if !self.listing.path.as_os_str().is_empty() && path != self.listing.path {
            self.back_stack.push(self.listing.path.clone());
            self.forward_stack.clear();
        }
        self.settings.last_path = Some(path.clone());
        self.persist_settings();
        self.start_scan(path, true);
    }

    pub fn go_back(&mut self) {
        if let Some(path) = self.back_stack.pop() {
            if !self.listing.path.as_os_str().is_empty() {
                self.forward_stack.push(self.listing.path.clone());
            }
            self.start_scan(path, true);
        }
    }

    pub fn go_forward(&mut self) {
        if let Some(path) = self.forward_stack.pop() {
            if !self.listing.path.as_os_str().is_empty() {
                self.back_stack.push(self.listing.path.clone());
            }
            self.start_scan(path, true);
        }
    }

    pub fn go_up(&mut self) {
        if let Some(parent) = self.listing.path.parent() {
            self.navigate(parent.to_path_buf());
        }
    }

    /// Start a scan for `path`. `fresh` clears the listing at once
    /// (navigation); quiet reloads keep showing the old listing until
    /// the sorted final arrives.
    fn start_scan(&mut self, path: PathBuf, fresh: bool) {
        self.generation += 1;
        let generation = self.generation;
        self.filter.clear();
        self.path_editing = false;
        self.edit = None;
        self.popup = None;
        self.hover_entry = None;
        self.close_preview();
        if fresh {
            self.listing = Listing {
                path: path.clone(),
                loading: true,
                streaming: true,
                load_started: Some(Instant::now()),
                ..Listing::default()
            };
            self.visible.clear();
            self.selection = Selection::default();
            self.scroll.reset();
        } else {
            self.listing.loading = true;
            self.listing.streaming = false;
            self.listing.load_started = Some(Instant::now());
            self.listing.error = None;
        }
        self.restart_watcher(&path);
        worker::spawn_scan(
            self.scan_tx_keep.clone(),
            generation,
            path,
            self.listing_options(),
        );
    }

    pub fn reload_quiet(&mut self) {
        if self.listing.path.as_os_str().is_empty() {
            return;
        }
        let path = self.listing.path.clone();
        self.start_scan(path, false);
    }

    fn restart_watcher(&mut self, path: &Path) {
        self.watcher = None;
        let tx = self.task_tx.clone();
        self.watcher = FolderWatcher::start(path, move |_batch| {
            let _ = tx.send(TaskEvent::WatchChanged);
        })
        .ok();
    }

    pub fn set_filter(&mut self, filter: &str) {
        if self.filter == filter {
            return;
        }
        self.filter = filter.to_owned();
        self.rebuild_visible();
        if let Some(caret) = self.selection.caret
            && caret >= self.visible.len()
        {
            self.selection.caret = if self.visible.is_empty() {
                None
            } else {
                Some(self.visible.len() - 1)
            };
        }
    }

    pub fn rebuild_visible(&mut self) {
        self.visible = compute_visible(&self.listing, &self.filter);
    }

    fn append_visible_from(&mut self, start: usize) {
        if self.filter.is_empty() {
            self.visible.extend(start..self.listing.entries.len());
        } else {
            let needle = self.filter.to_lowercase();
            for index in start..self.listing.entries.len() {
                if self.listing.name_at(index).to_lowercase().contains(&needle) {
                    self.visible.push(index);
                }
            }
        }
    }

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

    // -- opening ---------------------------------------------------------

    pub fn open_row(&mut self, vi: usize) {
        let Some(path) = self.path_at_visible(vi) else {
            return;
        };
        self.open_classified(path, self.kind_at_visible(vi).unwrap_or(FileKind::Other));
    }

    /// Mark `path` as opening: busy cursor until its window appears
    /// (worker watcher) or a timeout clears it. Re-activating the
    /// same path while opening is ignored, so a double-click during
    /// a slow launch (Chromium PDF hand-off) can't double-launch.
    pub fn begin_opening(&mut self, path: PathBuf) {
        if self
            .opening
            .as_ref()
            .is_some_and(|opening| opening.path == path)
        {
            return;
        }
        self.opening = Some(crate::state::OpeningState {
            path: path.clone(),
            started: Instant::now(),
        });
        worker::spawn_open_watcher(self.task_tx.clone(), path);
    }

    pub fn open_classified(&mut self, path: PathBuf, kind: FileKind) {
        match kind {
            FileKind::Folder => self.navigate(path),
            FileKind::Image => self.open_image_tab(path),
            FileKind::Archive => self.open_archive_tab(path),
            FileKind::Desktop | FileKind::Executable => {
                if self
                    .opening
                    .as_ref()
                    .is_some_and(|opening| opening.path == path)
                {
                    return;
                }
                self.spawn_launch(path.clone(), kind);
            }
            _ => {
                if self
                    .opening
                    .as_ref()
                    .is_some_and(|opening| opening.path == path)
                {
                    return;
                }
                self.spawn_external(path);
            }
        }
    }

    fn spawn_launch(&mut self, path: PathBuf, kind: FileKind) {
        self.begin_opening(path.clone());
        let tx = self.task_tx.clone();
        self.op_pending = Some("Opening…".into());
        worker::spawn_op(tx, "", false, move || {
            let result = if kind == FileKind::Desktop {
                aperture_core::ops::open_external(&path)
            } else {
                aperture_core::ops::launch_executable(&path)
            };
            result.map(|_| String::new()).map_err(|e| e.to_string())
        });
    }

    fn spawn_external(&mut self, path: PathBuf) {
        self.begin_opening(path.clone());
        let tx = self.task_tx.clone();
        worker::spawn_op(tx, "", false, move || {
            aperture_core::ops::open_external(&path)
                .map(|_| String::new())
                .map_err(|e| e.to_string())
        });
    }

    fn close_preview(&mut self) {
        if let Some(preview) = &self.preview
            && let Some(cancel) = &preview.cancel
        {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.preview = None;
    }

    /// Hover-preview lifecycle, driven from the list/grid paint
    /// loops with the currently hovered entry: after a 2 s dwell on
    /// an image/video, show the preview beside its cell (Qt's
    /// placement: beside the cell when there is room, above/below
    /// otherwise, never over the cursor at rest).
    pub fn update_hover_preview(
        &mut self,
        window: Rect,
        hovered: Option<(PathBuf, Rect, FileKind)>,
    ) {
        let Some((path, cell, kind)) = hovered else {
            self.hover_entry = None;
            self.close_preview();
            return;
        };
        let same = self
            .hover_entry
            .as_ref()
            .is_some_and(|(hovered_path, _, _)| *hovered_path == path);
        if same {
            if let Some((_, _, rect)) = &mut self.hover_entry {
                *rect = cell;
            }
        } else {
            self.hover_entry = Some((path.clone(), Instant::now(), cell));
            if self
                .preview
                .as_ref()
                .is_some_and(|preview| preview.path != path)
            {
                self.close_preview();
            }
        }
        if !matches!(kind, FileKind::Image | FileKind::Video) {
            self.close_preview();
            return;
        }
        let ready = self
            .hover_entry
            .as_ref()
            .is_some_and(|(_, since, _)| since.elapsed() >= std::time::Duration::from_secs(2));
        let current = self
            .preview
            .as_ref()
            .is_some_and(|preview| preview.path == path);
        if ready && !current {
            self.start_preview(path, kind, window, cell);
        } else if current && let Some(preview) = &mut self.preview {
            preview.rect = preview_placement(window, cell);
        }
    }

    fn start_preview(&mut self, path: PathBuf, kind: FileKind, window: Rect, cell: Rect) {
        self.close_preview();
        let rect = preview_placement(window, cell);
        match kind {
            FileKind::Image => {
                self.preview = Some(crate::state::HoverPreview {
                    path: path.clone(),
                    rect,
                    texture: None,
                    size: (0, 0),
                    loading: true,
                    cancel: None,
                });
                worker::spawn_preview_image(self.task_tx.clone(), path);
            }
            FileKind::Video => {
                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                self.preview = Some(crate::state::HoverPreview {
                    path: path.clone(),
                    rect,
                    texture: None,
                    size: (0, 0),
                    loading: true,
                    cancel: Some(cancel.clone()),
                });
                worker::spawn_preview_video(self.task_tx.clone(), path, cancel);
            }
            _ => {}
        }
    }

    pub fn open_image_tab(&mut self, path: PathBuf) {
        if let Some(pos) = self
            .tabs
            .iter()
            .position(|tab| matches!(&tab.kind, TabKind::Image(p) if p == &path))
        {
            self.active_tab = pos;
            return;
        }
        self.tabs.push(Tab {
            kind: TabKind::Image(path.clone()),
        });
        self.active_tab = self.tabs.len() - 1;
        self.load_viewer_image(path);
    }

    pub fn open_archive_tab(&mut self, path: PathBuf) {
        if let Some(pos) = self
            .tabs
            .iter()
            .position(|tab| matches!(&tab.kind, TabKind::Archive(p) if p == &path))
        {
            self.active_tab = pos;
            return;
        }
        self.tabs.push(Tab {
            kind: TabKind::Archive(path.clone()),
        });
        self.active_tab = self.tabs.len() - 1;
        self.archive_dir = String::new();
        self.archive_caret = None;
        self.archive_loading = true;
        self.archive_error = None;
        self.archive_info = None;
        worker::spawn_archive_load(self.task_tx.clone(), path);
    }

    pub fn load_viewer_image(&mut self, path: PathBuf) {
        self.viewer_path = Some(path.clone());
        self.viewer_tex = None;
        self.viewer_size = (0, 0);
        self.viewer_zoom = None;
        self.viewer_pan = Vec2::ZERO;
        self.viewer_loading = true;
        worker::spawn_image_load(self.task_tx.clone(), path);
    }

    pub fn activate_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.active_tab = index;
            match &self.tabs[index].kind {
                TabKind::Image(path) => {
                    if self.viewer_path.as_deref() != Some(path.as_path()) {
                        self.load_viewer_image(path.clone());
                    }
                }
                TabKind::Archive(path) => {
                    if self.archive_loaded_path.as_deref() != Some(path.as_path())
                        && !self.archive_loading
                    {
                        self.archive_loading = true;
                        worker::spawn_archive_load(self.task_tx.clone(), path.clone());
                    }
                }
                TabKind::Browser => {}
            }
        }
    }

    pub fn close_tab(&mut self, index: usize) {
        if index == 0 || index >= self.tabs.len() {
            return; // the browser tab is not closable
        }
        self.tabs.remove(index);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if self.active_tab > index {
            self.active_tab -= 1;
        }
    }

    pub fn cycle_tab(&mut self, forward: bool) {
        if self.tabs.len() < 2 {
            return;
        }
        let next = if forward {
            (self.active_tab + 1) % self.tabs.len()
        } else if self.active_tab == 0 {
            self.tabs.len() - 1
        } else {
            self.active_tab - 1
        };
        self.activate_tab(next);
    }

    // -- selection ----------------------------------------------------

    /// Click selection. `ctrl` toggles, `shift` extends from the
    /// anchor (QML defers the ctrl-toggle to release so ctrl-drag
    /// still drags; drag-out is a known spike gap, so we toggle on
    /// press).
    pub fn click_select(&mut self, vi: usize, ctrl: bool, shift: bool) {
        let Some(path) = self.path_at_visible(vi) else {
            return;
        };
        self.selection.caret = Some(vi);
        if shift {
            let anchor = self.selection.anchor.unwrap_or(vi);
            self.selection.paths.clear();
            let (lo, hi) = (anchor.min(vi), anchor.max(vi));
            for i in lo..=hi {
                if let Some(p) = self.path_at_visible(i) {
                    self.selection.paths.insert(p);
                }
            }
        } else if ctrl {
            if !self.selection.paths.remove(&path) {
                self.selection.paths.insert(path);
            }
            self.selection.anchor = Some(vi);
        } else {
            self.selection.paths.clear();
            self.selection.paths.insert(path);
            self.selection.anchor = Some(vi);
        }
    }

    pub fn select_single(&mut self, vi: usize) {
        self.selection.caret = Some(vi);
        self.selection.anchor = Some(vi);
        self.selection.paths.clear();
        if let Some(path) = self.path_at_visible(vi) {
            self.selection.paths.insert(path);
        }
    }

    pub fn select_all(&mut self) {
        self.selection.paths.clear();
        for vi in 0..self.visible.len() {
            if let Some(p) = self.path_at_visible(vi) {
                self.selection.paths.insert(p);
            }
        }
        if self.visible.is_empty() {
            self.selection.caret = None;
        } else {
            self.selection.caret = Some(0);
        }
    }

    pub fn clear_selection(&mut self) {
        self.selection.paths.clear();
        self.selection.caret = None;
    }

    /// Selected paths that are still visible in this listing
    /// (mirrors QML's `visiblePaths()` guard).
    pub fn visible_selected_paths(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for vi in 0..self.visible.len() {
            if let Some(path) = self.path_at_visible(vi)
                && self.selection.paths.contains(&path)
            {
                out.push(path);
            }
        }
        out
    }

    pub fn caret_or_first(&self) -> Option<usize> {
        if self.visible.is_empty() {
            return None;
        }
        match self.selection.caret {
            Some(caret) if caret < self.visible.len() => Some(caret),
            _ => Some(0),
        }
    }

    pub fn move_caret(&mut self, delta: i32, extend: bool) {
        let Some(mut caret) = self.caret_or_first() else {
            return;
        };
        let count = self.visible.len() as i32;
        caret = (caret as i32 + delta).clamp(0, count - 1) as usize;
        if extend {
            let anchor = self.selection.anchor.unwrap_or(caret);
            self.selection.caret = Some(caret);
            self.selection.paths.clear();
            let (lo, hi) = (anchor.min(caret), anchor.max(caret));
            for i in lo..=hi {
                if let Some(p) = self.path_at_visible(i) {
                    self.selection.paths.insert(p);
                }
            }
        } else {
            self.select_single(caret);
        }
    }

    // -- clipboard & operations ----------------------------------------

    pub fn copy_selection(&mut self, cut: bool, ctx: &Context) {
        let paths = self.visible_selected_paths();
        if paths.is_empty() {
            return;
        }
        ctx.copy_text(
            paths
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join("\n"),
        );
        self.clipboard = paths;
        self.clipboard_cut = cut;
    }

    pub fn paste(&mut self) {
        if self.clipboard.is_empty() || self.listing.path.as_os_str().is_empty() {
            return;
        }
        let sources = self.clipboard.clone();
        let dest = self.listing.path.clone();
        let cut = self.clipboard_cut;
        let tx = self.task_tx.clone();
        self.op_pending = Some(if cut { "Moving…" } else { "Copying…" }.into());
        worker::spawn_op(tx, if cut { "Moved" } else { "Copied" }, true, move || {
            aperture_core::ops::transfer(&sources, &dest, cut)
                .map(|created| format!("{} item(s) ready", created.len()))
                .map_err(|e| e.to_string())
        });
        if cut {
            self.clipboard.clear();
            self.selection.paths.clear();
        }
    }

    pub fn spawn_op<F>(&mut self, label: &str, refresh: bool, work: F)
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        self.op_pending = Some(label.to_owned());
        worker::spawn_op(self.task_tx.clone(), label, refresh, work);
    }

    pub fn trash_selection(&mut self) {
        let paths = self.visible_selected_paths();
        if paths.is_empty() {
            return;
        }
        self.selection.paths.clear();
        self.spawn_op("Moving to trash…", true, move || {
            aperture_core::ops::trash(&paths)
                .map(|_| "Moved to trash".to_string())
                .map_err(|e| e.to_string())
        });
    }

    pub fn restore_selection(&mut self) {
        let paths = self.visible_selected_paths();
        if paths.is_empty() {
            return;
        }
        self.selection.paths.clear();
        self.spawn_op("Restoring…", true, move || {
            aperture_core::ops::restore_from_trash(&paths)
                .map(|_| "Restored".to_string())
                .map_err(|e| e.to_string())
        });
    }

    pub fn execute_menu_action(&mut self, action: MenuAction, ctx: &Context) {
        match action {
            MenuAction::None => {}
            MenuAction::Navigate(path) => {
                if let Some(place_id) = self
                    .places
                    .iter()
                    .find(|p| p.path == path)
                    .map(|p| p.id.clone())
                {
                    self.settings.record_place_use(&place_id);
                    self.persist_settings();
                    self.refresh_places();
                }
                self.navigate(path);
            }
            MenuAction::CopyPath(path) => {
                ctx.copy_text(path.display().to_string());
                self.toast = Some(Toast::show("Path copied", false));
            }
            MenuAction::OpenTerminal(path) => {
                self.begin_opening(path.clone());
                let tx = self.task_tx.clone();
                worker::spawn_op(tx, "", false, move || {
                    aperture_core::ops::open_terminal(&path)
                        .map(|_| String::new())
                        .map_err(|e| e.to_string())
                });
            }
            MenuAction::OpenNewWindow(path) => {
                self.begin_opening(path.clone());
                let tx = self.task_tx.clone();
                worker::spawn_op(tx, "", false, move || {
                    aperture_core::ops::open_in_new_instance(&path)
                        .map(|_| String::new())
                        .map_err(|e| e.to_string())
                });
            }
            MenuAction::SortBy(key) => {
                let asc = self.settings.sort_ascending;
                self.set_sort(key, asc);
            }
            MenuAction::ToggleSortOrder => {
                let key = self.settings.sort_key;
                let asc = !self.settings.sort_ascending;
                self.set_sort(key, asc);
            }
            MenuAction::SetTheme(mode) => self.set_theme_mode(mode),
            MenuAction::SetIconSize(size) => {
                self.settings.icon_size = size;
                self.persist_settings();
            }
            MenuAction::ToggleHidden => self.toggle_hidden(),
            MenuAction::ToggleSidebar => {
                self.settings.sidebar_visible = !self.settings.sidebar_visible;
                self.persist_settings();
                let target = if self.settings.sidebar_visible {
                    self.tokens.sidebar_width
                } else {
                    0.0
                };
                self.sidebar_px
                    .set_target(target, self.tokens.duration(self.tokens.slow_ms));
            }
            MenuAction::OpenRow(vi) => self.open_row(vi),
            MenuAction::ExtractHere(path) => {
                let tx = self.task_tx.clone();
                self.op_pending = Some("Extracting…".into());
                worker::spawn_op(tx, "Extracted", true, move || {
                    let dest = aperture_core::archive::default_extract_dir(&path);
                    aperture_core::archive::extract(&path, &dest, None)
                        .map(|report| report.summary())
                        .map_err(|e| e.to_string())
                });
                let _ = tx;
            }
            MenuAction::CopySelection(cut) => self.copy_selection(cut, ctx),
            MenuAction::TrashSelection => self.trash_selection(),
            MenuAction::RestoreSelection => self.restore_selection(),
            MenuAction::DeletePermanentSelection => {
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
                        action: ConfirmAction::DeletePermanent(paths),
                    });
                }
            }
            MenuAction::RenameRow(vi) => {
                if let Some(path) = self.path_at_visible(vi) {
                    self.edit = Some(InlineEdit {
                        kind: EditKind::Rename(path.clone()),
                        text: path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        focus_requested: true,
                    });
                }
            }
            MenuAction::CreateArchiveRow(vi) => {
                if let Some(path) = self.path_at_visible(vi) {
                    self.create_archive(vec![path]);
                }
            }
            MenuAction::CreateArchiveSelection => {
                let paths = self.visible_selected_paths();
                if !paths.is_empty() {
                    self.create_archive(paths);
                }
            }
            MenuAction::NewFolder => {
                self.edit = Some(InlineEdit {
                    kind: EditKind::NewFolder,
                    text: String::new(),
                    focus_requested: true,
                });
            }
            MenuAction::NewFile => {
                self.edit = Some(InlineEdit {
                    kind: EditKind::NewFile,
                    text: String::new(),
                    focus_requested: true,
                });
            }
            MenuAction::ShowProperties(path) => {
                self.dialog = Some(Dialog::Properties { path });
            }
            MenuAction::ShowShortcuts => {
                self.dialog = Some(Dialog::Shortcuts);
            }
            MenuAction::RestoreAllTrash => {
                self.spawn_op("Restoring…", true, move || {
                    aperture_core::ops::restore_all_trashed()
                        .map(|_| "Trash restored".to_string())
                        .map_err(|e| e.to_string())
                });
            }
            MenuAction::EmptyTrash => {
                self.dialog = Some(Dialog::Confirm {
                    title: "Empty trash".into(),
                    message: "Empty the trash permanently? This cannot be undone.".into(),
                    confirm_label: "Empty trash".into(),
                    danger: true,
                    action: ConfirmAction::EmptyTrash,
                });
            }
            MenuAction::Paste => self.paste(),
            MenuAction::SelectAll => self.select_all(),
            MenuAction::ClearSelection => self.clear_selection(),
        }
    }

    fn create_archive(&mut self, sources: Vec<PathBuf>) {
        self.spawn_op("Creating archive…", true, move || {
            aperture_core::ops::create_archive(&sources)
                .map(|path| format!("Created {}", path.display()))
                .map_err(|e| e.to_string())
        });
    }

    pub fn refresh_places(&mut self) {
        self.places =
            aperture_core::places::places_for_usage(&self.system, &self.settings.place_usage);
    }

    pub fn commit_edit(&mut self) {
        let Some(edit) = self.edit.take() else {
            return;
        };
        let name = edit.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        match edit.kind {
            EditKind::Rename(path) => {
                self.spawn_op("Renaming…", true, move || {
                    aperture_core::ops::rename(&path, &name)
                        .map(|p| format!("Renamed to {}", p.display()))
                        .map_err(|e| e.to_string())
                });
            }
            EditKind::NewFolder => {
                let parent = self.listing.path.clone();
                self.spawn_op("Creating folder…", true, move || {
                    aperture_core::ops::create_folder(&parent, &name)
                        .map(|p| format!("Created {}", p.display()))
                        .map_err(|e| e.to_string())
                });
            }
            EditKind::NewFile => {
                let parent = self.listing.path.clone();
                self.spawn_op("Creating file…", true, move || {
                    aperture_core::ops::create_file_named(&parent, &name)
                        .map(|p| format!("Created {}", p.display()))
                        .map_err(|e| e.to_string())
                });
            }
        }
    }

    // -- worker event draining -------------------------------------------

    pub fn drain_events(&mut self, ctx: &Context) {
        while let Ok(event) = self.scan_rx.try_recv() {
            match event {
                ScanEvent::Batch {
                    generation,
                    entries,
                    names,
                    hidden_count,
                    total_size,
                    done: _,
                } => {
                    if generation == self.generation && self.listing.streaming {
                        let start = self.listing.entries.len();
                        let base = self.listing.names.len() as u32;
                        for mut entry in entries {
                            entry.name_start += base;
                            self.listing.entries.push(entry);
                        }
                        self.listing.names.extend(names);
                        self.listing.hidden_count = hidden_count;
                        self.listing.total_size = total_size;
                        self.append_visible_from(start);
                    }
                }
                ScanEvent::Final {
                    generation,
                    listing,
                } => {
                    if generation == self.generation {
                        self.listing.path = listing.path;
                        self.listing.entries = listing.entries;
                        self.listing.names = listing.names;
                        self.listing.hidden_count = listing.hidden_count;
                        self.listing.total_size = listing.total_size;
                        self.listing.loading = false;
                        self.listing.streaming = false;
                        self.listing.loaded = true;
                        self.listing.error = None;
                        self.listing.load_started = None;
                        self.rebuild_visible();
                        self.prune_selection();
                        // Bounded folder-count pass + device refresh
                        // on workers (never the UI thread).
                        let folders: Vec<(usize, PathBuf)> = self
                            .listing
                            .entries
                            .iter()
                            .enumerate()
                            .filter(|(_, entry)| entry.is_dir())
                            .map(|(index, _)| (index, self.listing.path_at(index)))
                            .collect();
                        if !folders.is_empty() {
                            worker::spawn_recount(
                                self.task_tx.clone(),
                                generation,
                                folders,
                                self.settings.show_hidden,
                            );
                        }
                        worker::spawn_devices(self.task_tx.clone());
                    }
                }
                ScanEvent::Error {
                    generation,
                    message,
                } => {
                    if generation == self.generation {
                        self.listing.loading = false;
                        self.listing.streaming = false;
                        self.listing.loaded = true;
                        self.listing.load_started = None;
                        self.listing.error = Some(message);
                    }
                }
                ScanEvent::File { generation, path } => {
                    if generation == self.generation {
                        self.listing.loading = false;
                        self.listing.load_started = None;
                        worker::spawn_classify(self.task_tx.clone(), path);
                    }
                }
            }
        }
        while let Ok(event) = self.task_rx.try_recv() {
            match event {
                TaskEvent::ItemCounts { generation, counts } => {
                    if generation == self.generation {
                        for (index, count) in counts {
                            if let Some(entry) = self.listing.entries.get_mut(index) {
                                entry.set_item_count(Some(count));
                            }
                        }
                    }
                }
                TaskEvent::Devices(devices) => self.devices = devices,
                TaskEvent::TrashEmpty(empty) => self.trash_empty = empty,
                TaskEvent::WatchChanged => {
                    if self.is_browser_active() && !self.listing.loading {
                        self.reload_quiet();
                    }
                }
                TaskEvent::Classified {
                    path,
                    is_dir,
                    is_image,
                    is_archive,
                    is_executable,
                    is_desktop,
                } => {
                    let kind = if is_dir {
                        FileKind::Folder
                    } else if is_image {
                        FileKind::Image
                    } else if is_archive {
                        FileKind::Archive
                    } else if is_desktop {
                        FileKind::Desktop
                    } else if is_executable {
                        FileKind::Executable
                    } else {
                        FileKind::Other
                    };
                    self.open_classified(path, kind);
                }
                TaskEvent::ImageLoaded {
                    path,
                    width,
                    height,
                    rgba,
                } => {
                    if self.viewer_path.as_deref() == Some(path.as_path()) {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [width as usize, height as usize],
                            &rgba,
                        );
                        self.viewer_tex =
                            Some(ctx.load_texture("viewer", image, egui::TextureOptions::LINEAR));
                        self.viewer_size = (width, height);
                        self.viewer_loading = false;
                    }
                }
                TaskEvent::WindowOpened { path } => {
                    if self
                        .opening
                        .as_ref()
                        .is_some_and(|opening| opening.path == path)
                    {
                        self.opening = None;
                    }
                }
                TaskEvent::PreviewLoaded {
                    path,
                    width,
                    height,
                    rgba,
                } => {
                    if self.preview.as_ref().is_some_and(|p| p.path == path) {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [width as usize, height as usize],
                            &rgba,
                        );
                        let texture =
                            ctx.load_texture("hover-preview", image, egui::TextureOptions::LINEAR);
                        if let Some(preview) = &mut self.preview {
                            preview.texture = Some(texture);
                            preview.size = (width, height);
                            preview.loading = false;
                        }
                    }
                }
                TaskEvent::PreviewFrame {
                    path,
                    width,
                    height,
                    rgba,
                } => {
                    if self.preview.as_ref().is_some_and(|p| p.path == path) {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [width as usize, height as usize],
                            &rgba,
                        );
                        let existing = self.preview.as_ref().and_then(|preview| {
                            (preview.size == (width, height))
                                .then(|| preview.texture.clone())
                                .flatten()
                        });
                        match existing {
                            Some(mut texture) => texture.set(image, egui::TextureOptions::LINEAR),
                            None => {
                                let texture = ctx.load_texture(
                                    "hover-preview",
                                    image,
                                    egui::TextureOptions::LINEAR,
                                );
                                if let Some(preview) = &mut self.preview {
                                    preview.texture = Some(texture);
                                }
                            }
                        }
                        if let Some(preview) = &mut self.preview {
                            preview.size = (width, height);
                            preview.loading = false;
                        }
                    }
                }
                TaskEvent::ImageInfo { .. } => {}
                TaskEvent::ArchiveLoaded { path, info, error } => {
                    if matches!(&self.active_tab().kind, TabKind::Archive(p) if p == &path) {
                        self.archive_loading = false;
                        self.archive_loaded_path = Some(path);
                        self.archive_info = info;
                        self.archive_error = error;
                    }
                }
                TaskEvent::OpDone {
                    label,
                    result,
                    refresh,
                } => {
                    self.op_pending = None;
                    match result {
                        Ok(msg) => {
                            if !msg.is_empty() {
                                self.toast = Some(Toast::show(msg, false));
                            }
                            if refresh {
                                self.reload_quiet();
                            }
                            if label == "Moving to trash…" || label == "Restoring…" {
                                worker::spawn_trash_empty(self.task_tx.clone());
                            }
                        }
                        Err(msg) => {
                            self.toast = Some(Toast::show(msg, true));
                            if refresh {
                                self.reload_quiet();
                            }
                        }
                    }
                }
            }
        }
        if let Some(toast) = &self.toast
            && Instant::now() >= toast.expires
        {
            self.toast = None;
        }
        // Safety timeout: the watcher also reports after ~4 s, but
        // never leave the busy cursor stuck.
        if self
            .opening
            .as_ref()
            .is_some_and(|opening| opening.started.elapsed() > std::time::Duration::from_secs(5))
        {
            self.opening = None;
        }
    }

    fn prune_selection(&mut self) {
        if self.selection.paths.is_empty() {
            return;
        }
        let existing: HashSet<PathBuf> = (0..self.listing.entries.len())
            .map(|i| self.listing.path_at(i))
            .collect();
        self.selection.paths.retain(|p| existing.contains(p));
        if let Some(caret) = self.selection.caret
            && caret >= self.visible.len()
        {
            self.selection.caret = if self.visible.is_empty() {
                None
            } else {
                Some(self.visible.len() - 1)
            };
        }
    }
}

impl ViewParams {
    pub fn row_h_for(&self, mode: ViewMode) -> f32 {
        match mode {
            ViewMode::List => self.list_row_h,
            ViewMode::Icons => self.grid_row_h,
        }
    }
}

fn compute_visible(listing: &Listing, filter: &str) -> Vec<usize> {
    if filter.is_empty() {
        return (0..listing.entries.len()).collect();
    }
    let needle = filter.to_lowercase();
    listing
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.name(&listing.names).to_lowercase().contains(&needle))
        .map(|(index, _)| index)
        .collect()
}

/// Lexical normalization (`.remove_dir_all`-free): collapse `.`/`..`
/// components without touching the filesystem.
pub fn normalized(path: PathBuf) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        out.push("/");
    }
    out
}

/// `~`-relative display path, matching the breadcrumb text and the
/// Qt window title.
pub fn display_path(path: &Path, home: &Path) -> String {
    if path == home {
        return "~".into();
    }
    if let Ok(rest) = path.strip_prefix(home) {
        return format!("~/{}/", rest.display())
            .trim_end_matches('/')
            .to_string();
    }
    path.display().to_string()
}

/// Hover-preview placement (Qt's `showHoverPreview`): beside the
/// cell when there is room (tall box), above/below otherwise,
/// clamped inside the window.
fn preview_placement(window: Rect, cell: Rect) -> Rect {
    let side_left = cell.center().x > window.center().x;
    let avail_w = if side_left {
        cell.min.x - window.min.x - 12.0
    } else {
        window.max.x - cell.max.x - 12.0
    };
    let beside = avail_w >= 200.0;
    let w = if beside {
        520.0f32.min(avail_w)
    } else {
        480.0f32.min(window.width() - 16.0)
    };
    let h = if beside {
        620.0f32.min(window.height() - 16.0)
    } else {
        360.0f32.min(window.height() - 16.0)
    };
    let (x, y) = if beside {
        (
            if side_left {
                cell.min.x - w - 8.0
            } else {
                cell.max.x + 8.0
            },
            cell.center().y - h / 2.0,
        )
    } else {
        (
            cell.min.x,
            if cell.min.y >= window.min.y + h + 12.0 {
                cell.min.y - h - 4.0
            } else {
                cell.max.y + 4.0
            },
        )
    };
    let x = x.clamp(
        window.min.x + 4.0,
        (window.max.x - w - 4.0).max(window.min.x + 4.0),
    );
    let y = y.clamp(
        window.min.y + 4.0,
        (window.max.y - h - 4.0).max(window.min.y + 4.0),
    );
    Rect::from_min_size(
        eframe::egui::pos2(x, y),
        eframe::egui::vec2(w.max(0.0), h.max(0.0)),
    )
}

pub fn resolve_dark(mode: ThemeMode, system_dark: bool, _theme: &CoreTheme) -> bool {
    // egui knows the system preference, so System follows it; the
    // theme file's default only seeds `system_dark` at startup,
    // before the first frame reports the real preference.
    match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => system_dark,
    }
}

pub fn system_dark(ctx: &Context) -> bool {
    // egui 0.38: `Context::theme()` reflects the OS preference.
    ctx.theme() == egui::Theme::Dark
}

impl eframe::App for ApertureApp {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.system_dark = system_dark(ctx);
        if self.settings.theme == ThemeMode::System {
            let dark = self.system_dark;
            if dark != self.tokens.dark {
                self.tokens = Tokens::from_core(&self.core_theme, dark, self.settings.animations);
                self.tokens.apply(ctx);
            }
        }
        self.drain_events(ctx);
        // Incoming OS file drops (delivered on Xwayland; winit has
        // none on native Wayland): copy into the current folder.
        self.drop_hover = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty()
            && self.is_browser_active()
            && !self.listing.path.as_os_str().is_empty()
        {
            let dest = self.listing.path.clone();
            self.spawn_op("Copying…", true, move || {
                aperture_core::ops::transfer(&dropped, &dest, false)
                    .map(|created| format!("{} item(s) ready", created.len()))
                    .map_err(|e| e.to_string())
            });
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.handle_keyboard(ui.ctx());
        self.paint(ui);
    }
}
