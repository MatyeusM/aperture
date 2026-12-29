//! Background work.
//!
//! Everything that can block — directory scans, file operations,
//! device enumeration, image decode, archive listing — runs on
//! `std::thread` workers and reports back over `mpsc` channels. The
//! UI thread only drains channels and paints; it never calls `fs`.
//!
//! Scan protocol: a worker streams `Batch` chunks as the OS returns
//! them (first paint does not wait for a slow volume), then sends one
//! `Final` with the sorted listing once the scan completes. Every
//! message carries the navigation generation; stale generations are
//! discarded by the UI, so rapid navigation never waits on a stuck
//! scan.

use std::path::PathBuf;

use aperture_core::archive::ArchiveInfo;
use aperture_core::listing::DirectoryListing;
use aperture_core::{Device, ListingEntry};

mod counts;
pub(crate) use counts::{CountMonitor, watch_counts};
mod media;
mod scan;
mod sidebar;
mod tasks;
pub use sidebar::{spawn_place_probe, spawn_sidebar};

pub use media::{
    spawn_archive_copy, spawn_archive_load, spawn_archive_load_pw, spawn_image_load,
    spawn_preview_image, spawn_preview_video,
};
pub use scan::spawn_scan;
pub use tasks::{
    spawn_archive_open, spawn_folder_watcher, spawn_op, spawn_open_watcher, spawn_transfer,
};

#[derive(Debug)]
pub enum Outcome {
    Done(String),
    Failed(String),
    Cancelled(&'static str),
}
impl From<Result<String, String>> for Outcome {
    fn from(result: Result<String, String>) -> Self {
        match result {
            Ok(msg) => Self::Done(msg),
            Err(msg) => Self::Failed(msg),
        }
    }
}

/// Shared slot for the live folder-watcher handle. The watcher is
/// created on a worker (registering it can block for seconds on a
/// sleeping drive) and installed here generation-checked; see
/// `spawn_folder_watcher`.
pub type WatcherSlot =
    std::sync::Arc<std::sync::Mutex<Option<aperture_core::watch::FolderWatcher>>>;

#[derive(Debug)]
pub enum ScanEvent {
    Batch {
        generation: u64,
        entries: Vec<ListingEntry>,
        names: Vec<u8>,
        hidden_count: usize,
        total_size: u64,
        done: bool,
    },
    Final {
        generation: u64,
        listing: DirectoryListing,
        errors: usize,
    },
    Error {
        generation: u64,
        message: String,
    },
    /// The navigation target is a file, not a folder: the UI should
    /// open it instead of showing a listing error.
    File {
        kind: aperture_core::entry::FileKind,
        generation: u64,
        path: PathBuf,
    },
}

#[derive(Debug)]
pub enum TaskEvent {
    Devices(Vec<Device>),
    PlaceVisibility(String, bool),
    TrashEmpty(bool),
    WatchChanged(u64),
    FileWrites(u64, Vec<aperture_core::FileEntry>),
    SettingsError(String),
    ImageLoaded {
        path: PathBuf,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    ImageInfo {
        path: PathBuf,
        width: u32,
        height: u32,
    },
    ArchiveLoaded {
        path: PathBuf,
        info: Option<ArchiveInfo>,
        error: Option<String>,
    },
    /// Folder child counts for the completed listing (entry index →
    /// visible child count), from the bounded background pass.
    ItemCounts {
        generation: u64,
        counts: Vec<(usize, i32)>,
    },
    /// Hover-preview image decoded (downscaled).
    PreviewLoaded {
        path: PathBuf,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    /// One video preview frame (480 px wide, realtime ffmpeg stream).
    PreviewFrame {
        path: PathBuf,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    /// A new top-level window appeared after a launch (or the
    /// watcher timed out): the busy-cursor opening state for `path`
    /// can clear.
    WindowOpened {
        path: PathBuf,
    },
    /// An archive entry was copied out for the clipboard: staged
    /// on-disk paths, ready to paste like any other clipboard.
    ArchiveCopied {
        id: u64,
        paths: Vec<PathBuf>,
    },
    /// Archive copy (extraction/staging) failed.
    ArchiveCopyFailed {
        id: u64,
        error: String,
    },
    /// An archive entry was extracted for opening: `path` is the
    /// cached file, `is_image` decides internal viewer vs external.
    ArchiveOpened {
        id: u64,
        archive: PathBuf,
        entry_path: String,
        path: PathBuf,
        is_image: bool,
    },
    /// Archive entry extraction for opening failed.
    ArchiveOpenFailed {
        id: u64,
        error: String,
    },
    OpDone {
        id: u64,
        outcome: Outcome,
        refresh: bool,
        moved: Vec<PathBuf>,
    },
}
