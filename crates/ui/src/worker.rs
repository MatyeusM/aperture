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

mod media;
mod scan;
mod tasks;

pub use media::{
    spawn_archive_copy, spawn_archive_load, spawn_archive_load_pw, spawn_image_load,
    spawn_preview_image, spawn_preview_video,
};
pub use scan::spawn_scan;
pub use tasks::{
    spawn_archive_open, spawn_classify, spawn_devices, spawn_folder_watcher, spawn_op,
    spawn_open_watcher, spawn_place_probe, spawn_recount, spawn_transfer, spawn_trash_empty,
};

/// Sentinel `OpDone` error for a user-cancelled transfer (kept
/// out of band so it never collides with a real core message).
pub(crate) const OP_CANCELLED: &str = "\u{1}cancelled";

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
    },
    Error {
        generation: u64,
        message: String,
    },
    /// The navigation target is a file, not a folder: the UI should
    /// open it instead of showing a listing error.
    File {
        generation: u64,
        path: PathBuf,
    },
}

#[derive(Debug)]
pub enum TaskEvent {
    Devices(Vec<Device>),
    PlaceVisibility(String, bool),
    TrashEmpty(bool),
    WatchChanged,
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
    /// Classification of a path to open (from `FileEntry::from_path`
    /// on a worker): kind flags without touching the UI thread.
    Classified {
        path: PathBuf,
        is_dir: bool,
        is_image: bool,
        is_archive: bool,
        is_executable: bool,
        is_desktop: bool,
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
    /// A filesystem operation finished. `refresh` reloads the current
    /// folder quietly (the watcher would also catch most changes, but
    /// an explicit reload keeps the UI honest on slow volumes).
    /// `id` retires exactly that operation's status chip.
    OpDone {
        id: u64,
        label: String,
        result: Result<String, String>,
        refresh: bool,
    },
}
