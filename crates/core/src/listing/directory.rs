//! Whole-directory results: [`DirectoryListing`], the bounded
//! recent-listings cache, `read_directory`, and cheap child counts.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::entry::ListingEntry;
use crate::error::FsError;
use crate::sort::sort_entries;

use super::{DirectoryScanner, ListingBatch, ListingFingerprint, ListingOptions};

/// The result of scanning a directory.
#[derive(Debug, Clone, Default)]
pub struct DirectoryListing {
    pub path: PathBuf,
    pub entries: Vec<ListingEntry>,
    /// Name arena for `entries` (raw filename bytes, concatenated).
    pub names: Vec<u8>,
    pub hidden_count: usize,
    pub total_size: u64,
    /// Rendered-content fingerprint; see [`ListingFingerprint`].
    pub fingerprint: ListingFingerprint,
}

impl DirectoryListing {
    pub fn folder_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.is_dir()).count()
    }

    pub fn name_at(&self, index: usize) -> std::borrow::Cow<'_, str> {
        self.entries[index].name(&self.names)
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

    pub fn file_count(&self) -> usize {
        self.entries.len() - self.folder_count()
    }

    pub fn summary(&self) -> String {
        let folders = self.folder_count();
        let files = self.file_count();
        match (folders, files) {
            (0, 0) => "Empty folder".into(),
            (0, 1) => "1 file".into(),
            (0, files) => format!("{files} files"),
            (1, 0) => "1 folder".into(),
            (folders, 0) => format!("{folders} folders"),
            (1, 1) => "1 folder · 1 file".into(),
            (1, files) => format!("1 folder · {files} files"),
            (folders, 1) => format!("{folders} folders · 1 file"),
            (folders, files) => format!("{folders} folders · {files} files"),
        }
    }
}

/// Recent listings shared by every browser controller in the process. There
/// is only one files tab per window, so a small bounded cache is enough to
/// make back/forward and revisits instant without holding old folders
/// forever. The bound is in bytes as well as listings: 64 huge directories
/// would otherwise dwarf the rest of the process's memory.
pub struct RecentListings {
    entries: HashMap<String, DirectoryListing>,
    order: VecDeque<String>,
    sizes: HashMap<String, usize>,
    bytes: usize,
}

/// Byte budget for the whole recent-listings cache (and therefore for
/// any single cached listing).
pub const MAX_RECENT_LISTING_BYTES: usize = 64 * 1024 * 1024;

/// Approximate heap cost of a set of entries. Used to bound the cache
/// before paying for a clone.
pub fn estimated_entries_bytes(entries: &[ListingEntry], arena_len: usize) -> usize {
    std::mem::size_of_val(entries).saturating_add(arena_len)
}

impl RecentListings {
    const MAX_LISTINGS: usize = 64;
    const MAX_LISTING_BYTES: usize = MAX_RECENT_LISTING_BYTES;

    pub fn get(&self, key: &str) -> Option<&DirectoryListing> {
        self.entries.get(key)
    }

    fn listing_bytes(listing: &DirectoryListing) -> usize {
        // Approximate heap cost; only used for cache eviction.
        estimated_entries_bytes(&listing.entries, listing.names.len())
    }

    pub fn insert(&mut self, key: String, listing: DirectoryListing) {
        let bytes = Self::listing_bytes(&listing);
        if bytes > Self::MAX_LISTING_BYTES {
            return; // a single listing larger than the whole budget
        }
        if let Some(old) = self.sizes.remove(&key) {
            self.bytes = self.bytes.saturating_sub(old);
        }
        self.order.retain(|item| item != &key);
        self.order.push_back(key.clone());
        self.sizes.insert(key.clone(), bytes);
        self.bytes += bytes;
        self.entries.insert(key, listing);

        while self.order.len() > Self::MAX_LISTINGS || self.bytes > Self::MAX_LISTING_BYTES {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
            if let Some(size) = self.sizes.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(size);
            }
        }
    }
}

static RECENT_LISTINGS: OnceLock<Mutex<RecentListings>> = OnceLock::new();

pub fn recent_listings() -> &'static Mutex<RecentListings> {
    RECENT_LISTINGS.get_or_init(|| {
        Mutex::new(RecentListings {
            entries: HashMap::new(),
            order: VecDeque::new(),
            sizes: HashMap::new(),
            bytes: 0,
        })
    })
}

pub fn listing_key(path: &Path, options: &ListingOptions) -> String {
    // Debug of Path escapes invalid UTF-8 bytes distinctly; display()
    // would collapse names differing only in invalid sequences.
    format!(
        "{:?}\n{}\n{}\n{}\n{}",
        path, options.show_hidden, options.hide_desktop, options.sort as i32, options.ascending
    )
}

/// Count a folder's visible children with `read_dir` only — no per-child
/// `stat`, so even huge folders are cheap. Returns -1 for unreadable or
/// cancelled folders and -2 when the fast-pass limit is exceeded.
pub fn item_count_bounded(
    path: &Path,
    show_hidden: bool,
    stop: &dyn Fn() -> bool,
    limit: usize,
) -> i32 {
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(_) => return -1,
    };
    let mut count = 0;
    let mut scanned = 0;
    for entry in entries {
        if stop() {
            return -1;
        }
        // An unreadable entry makes the count a lower bound, not a fact.
        let Ok(entry) = entry else {
            return -1;
        };
        // Hidden entries count toward the work budget too, so a huge
        // dotfile directory still hits the limit instead of scanning on.
        scanned += 1;
        if limit > 0 && scanned > limit {
            return -2;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') && !show_hidden {
            continue;
        }
        count += 1;
    }
    count
}

/// Read and sort one directory in one call.
///
/// This is a convenience wrapper around [`DirectoryScanner`] for tests and
/// non-UI callers. The UI should use the scanner so it can stream batches and
/// stay responsive on slow volumes.
pub fn read_directory(path: &Path, options: &ListingOptions) -> Result<DirectoryListing, FsError> {
    let mut scanner = DirectoryScanner::open(path, options)?;
    let (entries, names, hidden_count, total_size, fingerprint) = {
        let mut entries = Vec::new();
        let mut names: Vec<u8> = Vec::new();
        loop {
            let ListingBatch {
                entries: batch,
                names: batch_names,
                fingerprint,
                hidden_count,
                total_size,
                done,
                errors: _,
            } = scanner.next_batch(512);
            let base = names.len() as u32;
            for mut entry in batch {
                entry.name_start += base;
                entries.push(entry);
            }
            names.extend(batch_names);
            if done {
                break (entries, names, hidden_count, total_size, fingerprint);
            }
        }
    };

    let mut entries = entries;
    sort_entries(&mut entries, &names, options.sort, options.ascending);

    Ok(DirectoryListing {
        path: path.to_path_buf(),
        entries,
        names,
        hidden_count,
        total_size,
        fingerprint,
    })
}
