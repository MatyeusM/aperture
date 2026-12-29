use std::path::{Path, PathBuf};

use crate::entry::{FileEntry, ListingEntry};
use crate::sort::SortKey;

mod directory;
mod refresh;
mod scanner;
pub use refresh::{FileUpdate, retain_counts, update_file};

pub use directory::{
    DirectoryListing, MAX_RECENT_LISTING_BYTES, RecentListings, estimated_entries_bytes,
    item_count_bounded, listing_key, read_directory, recent_listings,
};
pub use scanner::DirectoryScanner;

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

pub fn fingerprint_of(entries: &[ListingEntry], arena: &[u8], parent: &Path) -> ListingFingerprint {
    let mut fingerprint = ListingFingerprint::default();
    for entry in entries {
        fingerprint.add_hash(entry.rendered_hash(parent, arena));
    }
    fingerprint
}

/// One streamed chunk from [`DirectoryScanner`].
#[derive(Debug, Clone, Default)]
pub struct ListingBatch {
    pub entries: Vec<ListingEntry>,
    /// Name arena for this batch: entry name ranges index into it.
    pub names: Vec<u8>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};

    use crate::error::FsError;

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
        assert_eq!(listing.name_at(0), "folder");
        assert_eq!(listing.name_at(1), "a.txt");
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
        assert!(listing.entries[0].hidden());
    }

    #[test]
    fn unchanged_listings_compare_equal() {
        let dir = tempfile::tempdir().unwrap();
        File::create(dir.path().join("a.txt")).unwrap();
        File::create(dir.path().join("b.txt")).unwrap();
        let first = read_directory(dir.path(), &ListingOptions::default()).unwrap();
        let second = read_directory(dir.path(), &ListingOptions::default()).unwrap();
        assert_eq!(first.fingerprint, second.fingerprint);

        std::fs::write(dir.path().join("c.txt"), b"new").unwrap();
        let third = read_directory(dir.path(), &ListingOptions::default()).unwrap();
        assert_ne!(first.fingerprint, third.fingerprint);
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
        assert_eq!(first.fingerprint, second.fingerprint);

        // Crossing into "2.9 KiB" is visible and must reload.
        fs::write(&log, vec![0u8; 3000]).unwrap();
        let third = read_directory(dir.path(), &ListingOptions::default()).unwrap();
        assert_ne!(second.fingerprint, third.fingerprint);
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
            names.extend(
                batch
                    .entries
                    .iter()
                    .map(|entry| entry.name(&batch.names).into_owned()),
            );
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
