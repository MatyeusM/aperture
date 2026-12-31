//! Toasts, dialogs, popup menus, inline edits, drag/opening and
//! hover-preview state, split from the parent `state` module;
//! re-exported there.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use aperture_core::sort::SortKey;
use eframe::egui::Pos2;

#[derive(Debug, Clone)]
pub struct Toast {
    pub message: String,
    pub error: bool,
    pub expires: Instant,
}

/// One running background operation, shown as a persistent chip
/// above the status bar until its completion event retires it.
/// `job` (paste transfers) carries live progress atomics and the
/// cancel flag; `cancellable` gates the chip's cancel button
/// until finalization. `dest` (paste ops) makes
/// the chip clickable through to the destination folder.
pub struct ActiveOp {
    pub id: u64,
    pub label: String,
    pub dest: Option<PathBuf>,
    pub job: Option<std::sync::Arc<aperture_core::ops::Job>>,
    pub cancellable: bool,
    pub origin: PathBuf,
    pub cut_version: Option<u64>,
}

impl ActiveOp {
    /// 0.0..=1.0 determinate progress, or -1.0 when unknown
    /// (indeterminate sweep in the chip).
    pub fn progress(&self) -> f64 {
        self.job.as_ref().map_or(-1.0, |job| job.progress())
    }
}

/// Image-stepping context for a viewer opened from an archive:
/// the archive-internal image entries of that folder, in listing
/// order. Left/Right in the viewer extracts the neighbouring
/// entry instead of stepping the browser listing (whose path
/// never matches the extracted cache files).
pub struct ViewerArchive {
    pub archive: PathBuf,
    pub images: Vec<String>,
    pub index: usize,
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
    OpenRow(PathBuf),
    ExtractHere(PathBuf),
    CopySelection(bool),
    TrashSelection,
    RestoreSelection,
    DeletePermanentSelection,
    RenameRow(PathBuf),
    CreateArchiveRow(PathBuf),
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
/// an ffmpeg subprocess until `cancel` is set. A `pinned` preview
/// was requested instantly with Space: it ignores hover dwell and
/// follows the caret cell until toggled off, Escaped, or the caret
/// moves to another item.
pub struct HoverPreview {
    pub path: PathBuf,
    pub rect: eframe::egui::Rect,
    pub texture: Option<eframe::egui::TextureHandle>,
    pub size: (u32, u32),
    pub loading: bool,
    pub pinned: bool,
    pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

/// Which control can toggle the menu or transfer it with a primary click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuOrigin {
    Context,
    Folder(PathBuf),
    Sort,
    More,
    Theme,
}

/// A popup menu anchored at a screen position.
#[derive(Debug, Clone)]
pub struct Popup {
    pub origin: MenuOrigin,
    pub pos: Pos2,
    pub items: Vec<MenuEntry>,
}
