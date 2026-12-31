//! UI state that is not widgets: tabs, the current listing, scroll
//! and selection models, popups and dialogs. Pure data + small pure
//! helpers; all painting lives in `views/`, all I/O in `worker.rs`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use aperture_core::entry::{FLAG_IS_DIR, ListingEntry};

mod menus;
mod scroll;

pub use menus::{
    ActiveOp, ConfirmAction, Dialog, DragState, EditKind, HoverPreview, InlineEdit, MenuAction,
    MenuEntry, MenuOrigin, OpeningState, Popup, TextDialogKind, Toast, ViewerArchive,
};
pub use scroll::{Scroll, Selection};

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
    pub counts_include_hidden: bool,
    pub skipped: usize,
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
