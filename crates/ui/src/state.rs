//! UI state that is not widgets: tabs, the current listing, scroll
//! and selection models, popups and dialogs. Pure data + small pure
//! helpers; all painting lives in `views/`, all I/O in `worker.rs`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use aperture_core::entry::{FLAG_IS_DIR, ListingEntry};
use aperture_core::sort::SortKey;
use eframe::egui::Pos2;

use crate::anim::Animated;

#[derive(Debug, Clone, PartialEq)]
pub enum TabKind {
    Browser,
    Image(PathBuf),
    Archive(PathBuf),
}

#[derive(Debug, Clone)]
pub struct Tab {
    pub kind: TabKind,
}

impl Tab {
    pub fn browser() -> Self {
        Self {
            kind: TabKind::Browser,
        }
    }

    pub fn title(&self) -> String {
        match &self.kind {
            TabKind::Browser => "Files".to_owned(),
            TabKind::Image(path) | TabKind::Archive(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
        }
    }

    pub fn subtitle(&self) -> &'static str {
        match &self.kind {
            TabKind::Browser => "browser",
            TabKind::Image(_) => "image",
            TabKind::Archive(_) => "archive",
        }
    }

    pub fn icon(&self) -> &'static str {
        match &self.kind {
            TabKind::Browser => "folder",
            TabKind::Image(_) => "file-image",
            TabKind::Archive(_) => "zip-box",
        }
    }

    pub fn closable(&self) -> bool {
        !matches!(self.kind, TabKind::Browser)
    }

    pub fn path(&self) -> Option<&Path> {
        match &self.kind {
            TabKind::Browser => None,
            TabKind::Image(path) | TabKind::Archive(path) => Some(path),
        }
    }
}

/// The directory listing being shown, in compact arena form (the
/// core's `ListingEntry` records + name arena, exactly as scanned).
#[derive(Default)]
pub struct Listing {
    pub path: PathBuf,
    pub entries: Vec<ListingEntry>,
    pub names: Vec<u8>,
    pub hidden_count: usize,
    pub total_size: u64,
    pub loading: bool,
    /// A scan has completed at least once (empty-state gating).
    pub loaded: bool,
    pub error: Option<String>,
    pub load_started: Option<Instant>,
    /// Batches for the active generation append to `entries`; quiet
    /// reloads set this false and only the `Final` replaces.
    pub streaming: bool,
}

impl Listing {
    pub fn name_at(&self, index: usize) -> String {
        self.entries[index].name(&self.names).into_owned()
    }

    pub fn path_at(&self, index: usize) -> PathBuf {
        let entry = &self.entries[index];
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            self.path
                .join(std::ffi::OsStr::from_bytes(entry.name_bytes(&self.names)))
        }
        #[cfg(not(unix))]
        {
            self.path.join(&*entry.name(&self.names))
        }
    }

    pub fn is_dir_at(&self, index: usize) -> bool {
        self.entries[index].flags & FLAG_IS_DIR != 0
    }

    pub fn summary(&self) -> String {
        // Mirrors the bridge's summary_text: counts, then total size.
        let folders = self.entries.iter().filter(|e| e.is_dir()).count();
        let files = self.entries.len() - folders;
        if folders == 0 && files == 0 {
            return "Empty folder".into();
        }
        let mut parts = Vec::new();
        match folders {
            0 => {}
            1 => parts.push("1 folder".to_string()),
            count => parts.push(format!("{count} folders")),
        }
        match files {
            0 => {}
            1 => parts.push("1 file".to_string()),
            count => parts.push(format!("{count} files")),
        }
        if self.total_size > 0 {
            parts.push(aperture_core::entry::human_size(self.total_size));
        }
        parts.join(" · ")
    }

    pub fn waiting_for_drive(&self) -> bool {
        self.loading
            && self
                .load_started
                .is_some_and(|start| start.elapsed() > Duration::from_millis(400))
    }

    pub fn show_loading_bar(&self) -> bool {
        self.loading
            && self
                .load_started
                .is_some_and(|start| start.elapsed() > Duration::from_millis(150))
    }
}

/// Human-readable size with a thin space (U+2009) between number
/// and unit — the half-space the Qt device labels already use,
/// applied to every size this UI renders.
pub fn format_size(bytes: u64) -> String {
    aperture_core::entry::human_size(bytes).replace(' ', "\u{2009}")
}

/// Windowed snap-scroll state. The scroll position is an animated
/// pixel offset chasing a target row; only rows intersecting the
/// viewport at the animated offset are ever drawn.
#[derive(Debug)]
pub struct Scroll {
    pub px: Animated,
    pub target_row: i32,
    /// Fractional wheel remainder (high-resolution wheels/touchpads
    /// emit many small deltas; whole rows are emitted per notch).
    pub wheel_accum: f32,
}

impl Scroll {
    pub fn new() -> Self {
        Self {
            px: Animated::new(0.0, Duration::from_millis(110)),
            target_row: 0,
            wheel_accum: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.px.snap(0.0);
        self.target_row = 0;
        self.wheel_accum = 0.0;
    }

    pub fn max_px(&self, content_rows: usize, row_h: f32, view_h: f32) -> f32 {
        (content_rows as f32 * row_h - view_h).max(0.0)
    }

    /// Retarget by whole rows (wheel notches, keys that only scroll).
    pub fn scroll_rows(&mut self, rows: i32, row_h: f32, max_px: f32, duration: Duration) {
        let base_row = (self.px.target() / row_h.max(1.0)).round() as i32;
        let next = (base_row + rows).clamp(0, (max_px / row_h.max(1.0)).ceil() as i32);
        self.target_row = next;
        self.px
            .set_target((next as f32 * row_h).clamp(0.0, max_px), duration);
    }

    /// Jump (no animation) so `row` is inside the viewport.
    pub fn ensure_visible(&mut self, row: usize, row_h: f32, view_h: f32, max_px: f32) {
        let top = self.px.value();
        let row_top = row as f32 * row_h;
        let row_bottom = row_top + row_h;
        if row_top < top {
            self.px.snap(row_top.clamp(0.0, max_px));
        } else if row_bottom > top + view_h {
            self.px.snap((row_bottom - view_h).clamp(0.0, max_px));
        }
        self.target_row = (self.px.value() / row_h.max(1.0)).round() as i32;
    }

    pub fn snap_to_row(&mut self, row: usize, row_h: f32, max_px: f32) {
        self.px.snap((row as f32 * row_h).clamp(0.0, max_px));
        self.target_row = row as i32;
    }
}

impl Default for Scroll {
    fn default() -> Self {
        Self::new()
    }
}

/// Selection model: paths (stable across reloads/sorts), the keyboard
/// caret and the shift-anchor, both as *visible* indices.
#[derive(Debug, Default)]
pub struct Selection {
    pub paths: HashSet<PathBuf>,
    pub caret: Option<usize>,
    pub anchor: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub message: String,
    pub error: bool,
    pub expires: Instant,
}

impl Toast {
    pub fn show(message: impl Into<String>, error: bool) -> Self {
        let message = message.into();
        let ttl = if error { 10_000 } else { 3_400 };
        Self {
            message,
            error,
            expires: Instant::now() + Duration::from_millis(ttl),
        }
    }
}

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    DeletePermanent(Vec<PathBuf>),
    EmptyTrash,
}

#[derive(Debug, Clone)]
pub enum Dialog {
    Confirm {
        title: String,
        message: String,
        confirm_label: String,
        danger: bool,
        action: ConfirmAction,
    },
    /// Inline editors handle rename/new in the views; dialogs cover
    /// the cases QML routes through `TextInputDialog`.
    TextInput {
        title: String,
        label: String,
        initial: String,
        kind: TextDialogKind,
    },
    Properties {
        path: PathBuf,
    },
    Shortcuts,
}

#[derive(Debug, Clone)]
pub enum TextDialogKind {
    Rename(PathBuf),
    NewFolder,
    NewFile,
    ArchivePassword(PathBuf),
}

/// One popup-menu entry; `action` is executed after the click.
#[derive(Debug, Clone)]
pub struct MenuEntry {
    pub label: String,
    pub enabled: bool,
    pub checked: bool,
    pub action: MenuAction,
}

impl MenuEntry {
    pub fn new(label: impl Into<String>, action: MenuAction) -> Self {
        Self {
            label: label.into(),
            enabled: true,
            checked: false,
            action,
        }
    }
    pub fn item(label: impl Into<String>, action: MenuAction) -> Self {
        Self::new(label, action)
    }
    pub fn checkable(label: impl Into<String>, checked: bool, action: MenuAction) -> Self {
        Self {
            label: label.into(),
            enabled: true,
            checked,
            action,
        }
    }
    pub fn separator() -> Self {
        Self {
            label: String::new(),
            enabled: false,
            checked: false,
            action: MenuAction::None,
        }
    }
    pub fn is_separator(&self) -> bool {
        self.label.is_empty()
    }
}

#[derive(Debug, Clone)]
pub enum MenuAction {
    None,
    Navigate(PathBuf),
    CopyPath(PathBuf),
    OpenTerminal(PathBuf),
    OpenNewWindow(PathBuf),
    SortBy(SortKey),
    ToggleSortOrder,
    SetTheme(aperture_core::settings::ThemeMode),
    SetIconSize(u32),
    ToggleHidden,
    ToggleSidebar,
    OpenRow(usize),
    ExtractHere(PathBuf),
    CopySelection(bool),
    TrashSelection,
    RestoreSelection,
    DeletePermanentSelection,
    RenameRow(usize),
    CreateArchiveRow(usize),
    CreateArchiveSelection,
    NewFolder,
    NewFile,
    ShowProperties(PathBuf),
    ShowShortcuts,
    RestoreAllTrash,
    EmptyTrash,
    Paste,
    SelectAll,
    ClearSelection,
}

/// Inline text editing in the list/grid (rename, new folder/file).
#[derive(Debug, Clone)]
pub enum EditKind {
    Rename(PathBuf),
    NewFolder,
    NewFile,
}

#[derive(Debug, Clone)]
pub struct InlineEdit {
    pub kind: EditKind,
    pub text: String,
    /// egui TextEdit id to focus on the next frame.
    pub focus_requested: bool,
}

/// An in-progress drag of the current selection (list/grid views).
/// `current` follows the pointer; `copy` was Ctrl at drag start.
#[derive(Debug, Clone)]
pub struct DragState {
    pub paths: Vec<PathBuf>,
    pub current: eframe::egui::Pos2,
    pub copy: bool,
    pub label: String,
    pub icon: String,
}

/// A launch whose window has not appeared yet: drives the busy
/// cursor and guards against re-activating the same path.
#[derive(Debug, Clone)]
pub struct OpeningState {
    pub path: PathBuf,
    pub started: Instant,
}

/// Large hover preview for an image/video entry (shown after a
/// 2 s dwell, beside the cell). Video previews stream frames from
/// an ffmpeg subprocess until `cancel` is set.
pub struct HoverPreview {
    pub path: PathBuf,
    pub rect: eframe::egui::Rect,
    pub texture: Option<eframe::egui::TextureHandle>,
    pub size: (u32, u32),
    pub loading: bool,
    pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

/// A popup menu anchored at a screen position.
#[derive(Debug, Clone)]
pub struct Popup {
    pub pos: Pos2,
    pub items: Vec<MenuEntry>,
}
