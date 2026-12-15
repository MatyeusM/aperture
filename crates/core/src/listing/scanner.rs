//! Streaming directory scanner: yields [`ListingBatch`]es in OS
//! arrival order. See the parent module for the concurrency contract.

use std::fs;
use std::path::{Path, PathBuf};

use crate::entry::{FileEntry, ListingEntry};
use crate::error::FsError;

use super::{ListingBatch, ListingFingerprint, ListingOptions};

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
        let mut names: Vec<u8> = Vec::new();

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
                    None => self.is_home && &*entry.name() == "Desktop",
                };
                if hide {
                    continue;
                }
            }

            if !entry.is_dir {
                self.total_size = self.total_size.saturating_add(entry.size);
            }
            self.fingerprint.add(&entry);
            entries.push(ListingEntry::from_file_entry(&entry, &mut names));
        }

        ListingBatch {
            entries,
            names,
            fingerprint: self.fingerprint,
            hidden_count: self.hidden_count,
            total_size: self.total_size,
            done: self.done,
            errors: self.skipped_errors,
        }
    }
}
