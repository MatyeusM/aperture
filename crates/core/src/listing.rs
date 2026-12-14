use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::entry::{FileEntry, format_modified, human_size};
use crate::error::FsError;
use crate::sort::{SortKey, sort_entries};

/// Options for one directory scan.
#[derive(Debug, Clone)]
pub struct ListingOptions {
    pub show_hidden: bool,
    /// Hide `~/Desktop` when the session has no desktop.
    pub hide_desktop: bool,
    /// The configured XDG Desktop folder, when known. Hiding compares
    /// against this exact path; `None` falls back to the literal `Desktop`
    /// folder inside the home directory.
    pub desktop_dir: Option<PathBuf>,
    pub sort: SortKey,
    pub ascending: bool,
}

impl Default for ListingOptions {
    fn default() -> Self {
        Self {
            show_hidden: false,
            hide_desktop: false,
            desktop_dir: None,
            sort: SortKey::Name,
            ascending: true,
        }
    }
}

/// Order-independent fingerprint of exactly what a listing renders.
/// Accumulated per entry on the scanning worker, so change detection
/// (cached-snapshot validation, watcher reloads) compares two of these
/// instead of cloning whole listings across threads just to diff them.
/// The combination is commutative, which is what makes streaming
/// accumulation possible before the final sort.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListingFingerprint {
    sum: u64,
    xor: u64,
    count: u64,
}

impl ListingFingerprint {
    pub fn add(&mut self, entry: &FileEntry) {
        self.add_hash(entry.rendered_hash());
    }

    pub fn add_hash(&mut self, hash: u64) {
        self.sum = self.sum.wrapping_add(hash);
        self.xor ^= hash.rotate_left(23);
        self.count += 1;
    }

    pub fn remove(&mut self, entry: &FileEntry) {
        self.remove_hash(entry.rendered_hash());
    }

    pub fn remove_hash(&mut self, hash: u64) {
        self.sum = self.sum.wrapping_sub(hash);
        self.xor ^= hash.rotate_left(23);
        self.count = self.count.saturating_sub(1);
    }
}

pub fn fingerprint_of(entries: &[FileEntry]) -> ListingFingerprint {
    let mut fingerprint = ListingFingerprint::default();
    for entry in entries {
        fingerprint.add(entry);
    }
    fingerprint
}

/// One streamed chunk from [`DirectoryScanner`].
#[derive(Debug, Clone, Default)]
pub struct ListingBatch {
    pub entries: Vec<FileEntry>,
    /// Cumulative fingerprint over every entry yielded so far.
    pub fingerprint: ListingFingerprint,
    /// Cumulative hidden-entry count, including hidden entries that were
    /// filtered out of `entries`.
    pub hidden_count: usize,
    /// Cumulative size of visible files in this scan.
    pub total_size: u64,
    /// True when the underlying directory iterator is exhausted.
    pub done: bool,
    /// Cumulative count of entries that could not be read or classified
    /// during this scan. Non-zero means the listing may be incomplete.
    pub errors: usize,
}

/// A directory scan that yields entries as the OS returns them.
///
/// Opening a folder on an unready drive can block for seconds inside the
/// kernel. This type is therefore meant to be created and driven on a worker
/// thread. The UI can show a loading state immediately, stream batches, and
/// abandon the scan when the user navigates elsewhere; the worker checks its
/// generation between batches and drops stale results.
///
/// The scanner deliberately does not sort. A caller that wants a stable final
/// order should accumulate entries and call [`sort_entries`] when `done` is
/// true. Streaming in arrival order keeps the first bytes on screen quickly.
pub struct DirectoryScanner {
    path: PathBuf,
    read_dir: fs::ReadDir,
    options: ListingOptions,
    is_home: bool,
    hidden_count: usize,
    total_size: u64,
    fingerprint: ListingFingerprint,
    done: bool,
    skipped_errors: usize,
    /// (device, inode) of the directory at open time, so a directory
    /// replaced at the same path mid-scan stops instead of emitting
    /// entries from the old inode under the new path's name.
    dir_identity: Option<(u64, u64)>,
}

#[cfg(unix)]
fn dir_identity_of(metadata: &fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn dir_identity_of(_metadata: &fs::Metadata) -> Option<(u64, u64)> {
    None
}

impl DirectoryScanner {
    /// Validate the path and open the directory iterator.
    ///
    /// Both the metadata check and `read_dir` can block on a sleeping or
    /// unready volume. Never call this from the Qt thread.
    pub fn open(path: &Path, options: &ListingOptions) -> Result<Self, FsError> {
        let metadata = fs::metadata(path).map_err(|error| FsError::io(path, error))?;
        if !metadata.is_dir() {
            return Err(FsError::NotADirectory(path.to_path_buf()));
        }

        let home = dirs::home_dir();
        let is_home = home.as_deref() == Some(path);
        let read_dir = fs::read_dir(path).map_err(|error| FsError::io(path, error))?;

        Ok(Self {
            path: path.to_path_buf(),
            read_dir,
            options: options.clone(),
            is_home,
            hidden_count: 0,
            total_size: 0,
            fingerprint: ListingFingerprint::default(),
            done: false,
            skipped_errors: 0,
            dir_identity: dir_identity_of(&metadata),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Read up to `limit` entries. A zero limit is treated as one so a caller
    /// can never spin without making progress.
    ///
    /// Entry-level failures are skipped. If the directory iterator is
    /// exhausted, `done` is true and the batch may still contain entries.
    pub fn next_batch(&mut self, limit: usize) -> ListingBatch {
        let limit = limit.max(1);
        let mut entries = Vec::new();

        // Bound total iterator work per call, not just returned entries:
        // a directory of a million hidden files must still stream (and
        // check for cancellation) between batches.
        let max_scanned = limit.saturating_mul(16).max(limit);
        let mut scanned = 0usize;

        if !self.done
            && let Some(identity) = self.dir_identity
            && let Ok(current) = fs::metadata(&self.path)
            && dir_identity_of(&current) != Some(identity)
        {
            // The directory at this path was replaced mid-scan. Stop
            // rather than label old-inode entries with new-inode paths.
            self.done = true;
        }

        while entries.len() < limit && scanned < max_scanned && !self.done {
            let Some(item) = self.read_dir.next() else {
                self.done = true;
                break;
            };
            scanned += 1;
            let Ok(item) = item else {
                self.skipped_errors += 1;
                continue;
            };
            let Some(entry) = FileEntry::from_dir_entry(&item) else {
                self.skipped_errors += 1;
                continue;
            };

            if entry.hidden {
                self.hidden_count += 1;
                if !self.options.show_hidden {
                    continue;
                }
            }

            if self.options.hide_desktop {
                let hide = match &self.options.desktop_dir {
                    Some(desktop) => &entry.path == desktop,
                    None => self.is_home && entry.name == "Desktop",
                };
                if hide {
                    continue;
                }
            }

            if !entry.is_dir {
                self.total_size = self.total_size.saturating_add(entry.size);
            }
            self.fingerprint.add(&entry);
            entries.push(entry);
        }

        ListingBatch {
            entries,
            fingerprint: self.fingerprint,
            hidden_count: self.hidden_count,
            total_size: self.total_size,
            done: self.done,
            errors: self.skipped_errors,
        }
    }
}

/// The result of scanning a directory.
#[derive(Debug, Clone, Default)]
pub struct DirectoryListing {
    pub path: PathBuf,
    pub entries: Vec<FileEntry>,
    pub hidden_count: usize,
    pub total_size: u64,
    /// Rendered-content fingerprint; see [`ListingFingerprint`].
    pub fingerprint: ListingFingerprint,
}

impl DirectoryListing {
    pub fn folder_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.is_dir).count()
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
pub fn estimated_entries_bytes(entries: &[FileEntry]) -> usize {
    let fixed = std::mem::size_of_val(entries);
    let strings: usize = entries
        .iter()
        .map(|entry| {
            entry.name.capacity() + entry.path.as_os_str().len() + entry.extension.capacity()
        })
        .sum();
    fixed.saturating_add(strings)
}

impl RecentListings {
    const MAX_LISTINGS: usize = 64;
    const MAX_LISTING_BYTES: usize = MAX_RECENT_LISTING_BYTES;

    pub fn get(&self, key: &str) -> Option<&DirectoryListing> {
        self.entries.get(key)
    }

    fn listing_bytes(listing: &DirectoryListing) -> usize {
        // Approximate heap cost; only used for cache eviction.
        estimated_entries_bytes(&listing.entries)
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

/// Whether two listings would render identically. Used to avoid a
/// model reset when a re-read finds nothing *visible* changed: a log
/// file growing within the same displayed size ("1.7 KiB" → "1.7 KiB")
/// or written within the same displayed minute must not churn the
/// whole listing (counts resetting, folder counts blanking out).
/// Reordering still counts as a change, since zip comparison then
/// mismatches on path. `item_count` is deliberately not compared:
/// fresh re-reads always have `None` while displayed entries carry
/// counts from the background pass, so comparing would report every
/// folder listing as changed forever; counts refresh on the next
/// real reload.
pub fn same_listing(a: &[FileEntry], b: &[FileEntry]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).all(|(left, right)| {
        left.path == right.path
            && left.name == right.name
            && left.is_dir == right.is_dir
            && human_size(left.size) == human_size(right.size)
            && format_modified(left.modified) == format_modified(right.modified)
            && left.kind == right.kind
            && left.icon == right.icon
            && left.description == right.description
            && left.hidden == right.hidden
            && left.is_symlink == right.is_symlink
    })
}

/// Read and sort one directory in one call.
///
/// This is a convenience wrapper around [`DirectoryScanner`] for tests and
/// non-UI callers. The UI should use the scanner so it can stream batches and
/// stay responsive on slow volumes.
pub fn read_directory(path: &Path, options: &ListingOptions) -> Result<DirectoryListing, FsError> {
    let mut scanner = DirectoryScanner::open(path, options)?;
    let (entries, hidden_count, total_size, fingerprint) = {
        let mut entries = Vec::new();
        loop {
            let ListingBatch {
                entries: batch,
                fingerprint,
                hidden_count,
                total_size,
                done,
                errors: _,
            } = scanner.next_batch(512);
            entries.extend(batch);
            if done {
                break (entries, hidden_count, total_size, fingerprint);
            }
        }
    };

    let mut entries = entries;
    sort_entries(&mut entries, options.sort, options.ascending);

    Ok(DirectoryListing {
        path: path.to_path_buf(),
        entries,
        hidden_count,
        total_size,
        fingerprint,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    #[test]
    fn reads_files_and_hides_dotfiles() {
        let dir = tempfile::tempdir().unwrap();
        File::create(dir.path().join("b.txt")).unwrap();
        File::create(dir.path().join("a.txt")).unwrap();
        File::create(dir.path().join(".hidden")).unwrap();
        fs::create_dir(dir.path().join("folder")).unwrap();

        let listing = read_directory(dir.path(), &ListingOptions::default()).unwrap();
        assert_eq!(listing.hidden_count, 1);
        assert_eq!(listing.entries.len(), 3);
        assert_eq!(listing.folder_count(), 1);
        assert_eq!(listing.file_count(), 2);
        assert_eq!(listing.entries[0].name, "folder");
        assert_eq!(listing.entries[1].name, "a.txt");
    }

    #[test]
    fn hidden_files_can_be_shown() {
        let dir = tempfile::tempdir().unwrap();
        File::create(dir.path().join(".hidden")).unwrap();

        let listing = read_directory(
            dir.path(),
            &ListingOptions {
                show_hidden: true,
                ..ListingOptions::default()
            },
        )
        .unwrap();
        assert_eq!(listing.entries.len(), 1);
        assert!(listing.entries[0].hidden);
    }

    #[test]
    fn unchanged_listings_compare_equal() {
        let dir = tempfile::tempdir().unwrap();
        File::create(dir.path().join("a.txt")).unwrap();
        File::create(dir.path().join("b.txt")).unwrap();
        let first = read_directory(dir.path(), &ListingOptions::default()).unwrap();
        let second = read_directory(dir.path(), &ListingOptions::default()).unwrap();
        assert!(same_listing(&first.entries, &second.entries));

        std::fs::write(dir.path().join("c.txt"), b"new").unwrap();
        let third = read_directory(dir.path(), &ListingOptions::default()).unwrap();
        assert!(!same_listing(&first.entries, &third.entries));
    }

    #[test]
    fn size_growth_within_same_rendered_size_is_not_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("log.txt");
        fs::write(&log, vec![0u8; 1700]).unwrap();
        let first = read_directory(dir.path(), &ListingOptions::default()).unwrap();

        // 1700 -> 1710 bytes still renders "1.7 KiB": no visible change,
        // so a watcher-triggered re-read must not reset the listing.
        fs::write(&log, vec![0u8; 1710]).unwrap();
        let second = read_directory(dir.path(), &ListingOptions::default()).unwrap();
        assert!(same_listing(&first.entries, &second.entries));

        // Crossing into "2.9 KiB" is visible and must reload.
        fs::write(&log, vec![0u8; 3000]).unwrap();
        let third = read_directory(dir.path(), &ListingOptions::default()).unwrap();
        assert!(!same_listing(&second.entries, &third.entries));
    }

    #[test]
    fn non_directory_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file.txt");
        File::create(&file).unwrap();
        assert!(matches!(
            read_directory(&file, &ListingOptions::default()),
            Err(FsError::NotADirectory(_))
        ));
    }

    #[test]
    fn scanner_streams_entries_in_batches() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..5 {
            fs::write(dir.path().join(format!("file{index}.txt")), b"hello").unwrap();
        }
        fs::write(dir.path().join(".hidden"), b"hidden").unwrap();

        let mut scanner = DirectoryScanner::open(dir.path(), &ListingOptions::default()).unwrap();
        assert!(!scanner.is_done());
        assert_eq!(scanner.path(), dir.path());

        let mut names = Vec::new();
        let mut batch_count = 0;
        loop {
            let batch = scanner.next_batch(2);
            batch_count += 1;
            assert!(batch.entries.len() <= 2);
            names.extend(batch.entries.into_iter().map(|entry| entry.name));
            if batch.done {
                assert_eq!(batch.hidden_count, 1);
                assert_eq!(batch.total_size, 25);
                break;
            }
        }

        names.sort();
        assert_eq!(
            names,
            [
                "file0.txt",
                "file1.txt",
                "file2.txt",
                "file3.txt",
                "file4.txt"
            ]
        );
        assert!(batch_count >= 3);
        assert!(scanner.is_done());

        let empty = scanner.next_batch(10);
        assert!(empty.entries.is_empty());
        assert!(empty.done);
    }

    #[test]
    fn scanner_counts_hidden_entries_when_they_are_visible() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(".hidden"), b"abc").unwrap();

        let mut scanner = DirectoryScanner::open(
            dir.path(),
            &ListingOptions {
                show_hidden: true,
                ..ListingOptions::default()
            },
        )
        .unwrap();
        let batch = scanner.next_batch(10);
        assert!(batch.done);
        assert_eq!(batch.hidden_count, 1);
        assert_eq!(batch.total_size, 3);
        assert_eq!(batch.entries.len(), 1);
    }
}
