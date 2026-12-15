//! Compact arena-backed listing record (no per-entry allocation).

use std::path::Path;
use std::time::{Duration, SystemTime};

use super::{FileEntry, FileKind, name_bytes_of, rendered_hash_parts};

/// Compact listing record: no heap allocations of its own. The name
/// lives in a per-listing arena (`Vec<u8>` of concatenated raw filename
/// bytes); the parent path lives once on the listing. Fixed 40-byte
/// layout regardless of name/path lengths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListingEntry {
    pub name_start: u32,
    pub name_len: u32,
    pub size: u64,
    /// Modified time as (epoch seconds, nanos); valid iff flags contain
    /// `FLAG_HAS_MODIFIED`.
    pub modified_secs: i64,
    pub modified_nanos: u32,
    pub kind: FileKind,
    pub flags: u8,
    /// `ITEM_COUNT_UNKNOWN` when the background count pass has not run.
    pub item_count: i32,
}

pub const FLAG_IS_DIR: u8 = 1;
pub const FLAG_IS_SYMLINK: u8 = 2;
pub const FLAG_HIDDEN: u8 = 4;
pub const FLAG_HAS_MODIFIED: u8 = 8;

impl ListingEntry {
    pub const ITEM_COUNT_UNKNOWN: i32 = i32::MIN;

    /// Compact `entry`, appending its raw name bytes to `arena`.
    pub fn from_file_entry(entry: &FileEntry, arena: &mut Vec<u8>) -> Self {
        Self::from_file_entry_reusing(entry, arena, None)
    }

    /// Like [`Self::from_file_entry`], but reuses an existing arena
    /// range instead of appending (for watcher updates of a file whose
    /// name did not change, so the arena does not grow with duplicates).
    pub fn from_file_entry_reusing(
        entry: &FileEntry,
        arena: &mut Vec<u8>,
        reuse: Option<(u32, u32)>,
    ) -> Self {
        let (name_start, name_len) = match reuse {
            Some((start, len)) => (start, len),
            None => {
                let start = arena.len() as u32;
                let bytes = name_bytes_of(&entry.path);
                arena.extend_from_slice(&bytes);
                (start, bytes.len() as u32)
            }
        };
        let (modified_secs, modified_nanos, has_modified) = match entry.modified {
            Some(time) => match time.duration_since(SystemTime::UNIX_EPOCH) {
                Ok(duration) => (
                    duration.as_secs().min(i64::MAX as u64) as i64,
                    duration.subsec_nanos(),
                    true,
                ),
                Err(error) => {
                    let duration = error.duration();
                    if duration.subsec_nanos() == 0 {
                        (-(duration.as_secs() as i64), 0, true)
                    } else {
                        (
                            -(duration.as_secs() as i64) - 1,
                            1_000_000_000 - duration.subsec_nanos(),
                            true,
                        )
                    }
                }
            },
            None => (0, 0, false),
        };
        let mut flags = 0u8;
        if entry.is_dir {
            flags |= FLAG_IS_DIR;
        }
        if entry.is_symlink {
            flags |= FLAG_IS_SYMLINK;
        }
        if entry.hidden {
            flags |= FLAG_HIDDEN;
        }
        if has_modified {
            flags |= FLAG_HAS_MODIFIED;
        }
        Self {
            name_start,
            name_len,
            size: entry.size,
            modified_secs,
            modified_nanos,
            kind: entry.kind,
            flags,
            item_count: entry.item_count.unwrap_or(Self::ITEM_COUNT_UNKNOWN),
        }
    }

    pub fn name_bytes<'a>(&self, arena: &'a [u8]) -> &'a [u8] {
        let start = self.name_start as usize;
        &arena[start..start + self.name_len as usize]
    }

    /// Display name (lossy) from the arena bytes.
    pub fn name<'a>(&self, arena: &'a [u8]) -> std::borrow::Cow<'a, str> {
        String::from_utf8_lossy(self.name_bytes(arena))
    }

    pub fn is_dir(&self) -> bool {
        self.flags & FLAG_IS_DIR != 0
    }

    pub fn is_symlink(&self) -> bool {
        self.flags & FLAG_IS_SYMLINK != 0
    }

    pub fn hidden(&self) -> bool {
        self.flags & FLAG_HIDDEN != 0
    }

    pub fn modified(&self) -> Option<SystemTime> {
        if self.flags & FLAG_HAS_MODIFIED == 0 {
            return None;
        }
        let base = if self.modified_secs >= 0 {
            SystemTime::UNIX_EPOCH.checked_add(Duration::new(self.modified_secs as u64, 0))?
        } else {
            SystemTime::UNIX_EPOCH
                .checked_sub(Duration::new(self.modified_secs.unsigned_abs(), 0))?
        };
        base.checked_add(Duration::new(0, self.modified_nanos))
    }

    pub fn item_count(&self) -> Option<i32> {
        if self.item_count == Self::ITEM_COUNT_UNKNOWN {
            None
        } else {
            Some(self.item_count)
        }
    }

    pub fn set_item_count(&mut self, count: Option<i32>) {
        self.item_count = count.unwrap_or(Self::ITEM_COUNT_UNKNOWN);
    }

    pub fn icon(&self) -> &'static str {
        self.kind.icon()
    }

    pub fn description(&self) -> &'static str {
        self.kind.label()
    }

    pub fn rendered_hash(&self, parent: &Path, arena: &[u8]) -> u64 {
        rendered_hash_parts(
            parent,
            self.name_bytes(arena),
            self.is_dir(),
            self.is_symlink(),
            self.size,
            self.modified(),
            self.kind,
            self.hidden(),
        )
    }
}
