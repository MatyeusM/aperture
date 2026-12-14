//! Pure-Rust engine for Aperture.
//!
//! This crate must stay free of Qt and cxx-qt dependencies. It is the place for
//! filesystem, archive, image, system-detection, and settings logic that can be
//! tested without a display server.

pub use aperture_archive as archive;
pub mod desktop;
pub mod devices;
pub mod entry;
pub mod error;
pub mod image;
pub mod image_convert;
pub mod listing;
pub mod ops;
pub mod places;
pub mod settings;
pub mod sort;
pub mod system;
pub mod theme;
pub mod watch;

pub use desktop::DesktopEntry;
pub use devices::Device;
pub use entry::{FileEntry, FileKind, ListingEntry};
pub use error::{ArchiveError, FsError};
pub use listing::{
    DirectoryListing, DirectoryScanner, ListingBatch, ListingFingerprint, ListingOptions,
    fingerprint_of, read_directory,
};
pub use places::{Place, XdgDirs, places_for, places_for_usage};
pub use settings::{Settings, ThemeMode, ViewMode};
pub use sort::{SortKey, entry_ordering, sort_entries};
pub use system::SystemInfo;
pub use theme::{Color, Metrics, Motion, Palette, PaletteColors, PaletteMode, Theme, ThemeError};
