//! The egui application: state, worker plumbing, navigation and
//! keyboard routing. Painting lives in `views/`; this file owns the
//! model and turns worker events into state changes.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Instant;

use aperture_core::archive::ArchiveInfo;
use aperture_core::devices::Device;
use aperture_core::places::Place;
use aperture_core::settings::{Settings, ThemeMode, ViewMode};
use aperture_core::system::SystemInfo;
use aperture_core::theme::Theme as CoreTheme;
use eframe::egui::{self, Context, Rect, TextureHandle, Ui, Vec2};

use crate::anim::{Animated, AnimatedRect, HoverFades};
use crate::icons::IconCache;
use crate::state::{
    ActiveOp, Dialog, InlineEdit, Listing, Scroll, Selection, Tab, Toast, ViewerArchive,
};
use crate::theme::Tokens;
use crate::worker::{ScanEvent, TaskEvent};

mod actions;
mod events;
mod instance;
pub(crate) mod menus;
mod navigation;
mod open;
mod selection;
mod settings;
mod tabs;
#[cfg(test)]
mod tests;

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
    place_dirs: aperture_core::XdgDirs,
    visible_places: HashSet<String>,
    place_probes: Vec<std::sync::mpsc::SyncSender<()>>,
    pub devices: Vec<Device>,
    sidebar_probes: Vec<std::sync::mpsc::SyncSender<()>>,
    pub trash_empty: bool,

    pub listing: Listing,
    reveal: Option<(Vec<PathBuf>, bool)>,
    pub(crate) scroll_to_reveal: bool,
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
    /// Space pressed on the caret item: start a pinned preview as
    /// soon as the paint loop knows the caret cell's rect (the
    /// keyboard handler runs before paint and has no rect).
    pub preview_request: Option<PathBuf>,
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
    scan_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    refresh_pending: bool,
    counts: crate::worker::CountMonitor,
    settings_tx: std::sync::mpsc::Sender<Settings>,
    /// Live folder watcher, installed from a worker into this
    /// slot (creation can block on a sleeping drive; see
    /// `worker::spawn_folder_watcher`). The generation counter
    /// makes stale installs drop instead of going live.
    pub watcher: crate::worker::WatcherSlot,
    pub watcher_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,

    pub path_editing: bool,
    pub path_focus_pending: bool,
    pub path_text: String,
    pub edit: Option<InlineEdit>,
    pub(crate) menus: menus::MenuController,
    pub dialog: Option<Dialog>,
    pub dialog_text: String,
    pub toast: Option<Toast>,
    /// Running background operations (oldest first), each shown
    /// as a persistent chip above the status bar until its
    /// completion event retires it by id.
    pub ops: Vec<ActiveOp>,
    pub next_op_id: u64,

    pub clipboard: Vec<PathBuf>,
    pub clipboard_cut: bool,
    pub(crate) clipboard_version: u64,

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
    /// Stepping context when the current image came from an
    /// archive (Left/Right extracts neighbouring entries).
    pub viewer_archive: Option<ViewerArchive>,
    /// A viewer step extraction is in flight: its completion
    /// replaces the current image tab instead of opening a new one.
    pub archive_step_pending: bool,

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

impl ViewParams {
    pub fn row_h_for(&self, mode: ViewMode) -> f32 {
        match mode {
            ViewMode::List => self.list_row_h,
            ViewMode::Icons => self.grid_row_h,
        }
    }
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
            self.start_transfer(dropped, dest, false, None);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.handle_keyboard(ui.ctx());
        self.paint(ui);
    }
}
