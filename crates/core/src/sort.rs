use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::entry::ListingEntry;

/// The columns the browser can sort by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SortKey {
    #[default]
    Name,
    Size,
    Modified,
    Kind,
}

impl SortKey {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Size => "size",
            Self::Modified => "modified",
            Self::Kind => "kind",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "size" => Self::Size,
            "modified" => Self::Modified,
            "kind" => Self::Kind,
            _ => Self::Name,
        }
    }
}

/// Sort a directory listing.
///
/// Folders always come first, regardless of direction. That is the behavior
/// people expect from a file manager and it keeps navigation predictable when
/// toggling ascending/descending.
pub fn sort_entries(entries: &mut Vec<ListingEntry>, arena: &[u8], key: SortKey, ascending: bool) {
    if entries.len() < 2 {
        return;
    }

    // Decorate once: lowercasing both names inside every comparison
    // allocates two Strings per comparison (O(n log n) allocations) —
    // easily the dominant cost of sorting a large directory. Sorting
    // indices also avoids moving whole entries per swap.
    let lower: Vec<String> = entries
        .iter()
        .map(|entry| entry.name(arena).to_lowercase())
        .collect();
    let mut order: Vec<usize> = (0..entries.len()).collect();
    order.sort_by(|&a, &b| {
        let (left, right) = (&entries[a], &entries[b]);
        let folder_order = right.is_dir().cmp(&left.is_dir());
        if folder_order != Ordering::Equal {
            return folder_order;
        }

        let primary = match key {
            SortKey::Name => {
                compare_names(&lower[a], &left.name(arena), &lower[b], &right.name(arena))
            }
            SortKey::Size => left.size.cmp(&right.size),
            SortKey::Modified => left.modified().cmp(&right.modified()),
            // Name tie-break stays outside the reversal below, so descending
            // sorts order equal groups by ascending name for every key.
            SortKey::Kind => left.kind.label().cmp(right.kind.label()),
        };

        let primary = if ascending {
            primary
        } else {
            primary.reverse()
        };
        if primary == Ordering::Equal {
            compare_names(&lower[a], &left.name(arena), &lower[b], &right.name(arena))
        } else {
            primary
        }
    });

    // Apply the permutation in place.
    let mut taken: Vec<Option<ListingEntry>> = entries.drain(..).map(Some).collect();
    entries.extend(
        order
            .iter()
            .map(|&index| taken[index].take().expect("permutation")),
    );
}

fn compare_names(lower_a: &str, a: &str, lower_b: &str, b: &str) -> Ordering {
    natord::compare(lower_a, lower_b).then_with(|| natord::compare(a, b))
}

/// Ordering of two entries under a sort key — the same comparison
/// [`sort_entries`] applies, for callers positioning a single new entry
/// in an already-sorted listing.
pub fn entry_ordering(
    a: &ListingEntry,
    arena_a: &[u8],
    b: &ListingEntry,
    arena_b: &[u8],
    key: SortKey,
    ascending: bool,
) -> Ordering {
    let folder_order = b.is_dir().cmp(&a.is_dir());
    if folder_order != Ordering::Equal {
        return folder_order;
    }
    let primary = match key {
        SortKey::Name => compare_names(
            a.name(arena_a).to_lowercase().as_str(),
            &a.name(arena_a),
            b.name(arena_b).to_lowercase().as_str(),
            &b.name(arena_b),
        ),
        SortKey::Size => a.size.cmp(&b.size),
        SortKey::Modified => a.modified().cmp(&b.modified()),
        SortKey::Kind => a.kind.label().cmp(b.kind.label()),
    };
    let primary = if ascending {
        primary
    } else {
        primary.reverse()
    };
    if primary == Ordering::Equal {
        compare_names(
            a.name(arena_a).to_lowercase().as_str(),
            &a.name(arena_a),
            b.name(arena_b).to_lowercase().as_str(),
            &b.name(arena_b),
        )
    } else {
        primary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{FileEntry, FileKind};
    use std::path::PathBuf;
    use std::time::SystemTime;

    fn listing(specs: &[(&str, bool, u64)]) -> (Vec<ListingEntry>, Vec<u8>) {
        let mut arena = Vec::new();
        let mut entries = Vec::new();
        for (name, is_dir, size) in specs {
            let file_entry = FileEntry {
                path: PathBuf::from(name),
                is_dir: *is_dir,
                is_symlink: false,
                size: *size,
                modified: Some(SystemTime::UNIX_EPOCH),
                kind: if *is_dir {
                    FileKind::Folder
                } else {
                    FileKind::Other
                },
                hidden: false,
                item_count: None,
            };
            entries.push(ListingEntry::from_file_entry(&file_entry, &mut arena));
        }
        (entries, arena)
    }

    fn names(entries: &[ListingEntry], arena: &[u8]) -> Vec<String> {
        entries.iter().map(|e| e.name(arena).into_owned()).collect()
    }

    #[test]
    fn folders_stay_first_in_both_directions() {
        let (mut entries, arena) = listing(&[
            ("z.txt", false, 1),
            ("a", true, 0),
            ("b.txt", false, 2),
            ("b", true, 0),
        ]);
        sort_entries(&mut entries, &arena, SortKey::Name, true);
        assert_eq!(names(&entries, &arena), ["a", "b", "b.txt", "z.txt"]);
        sort_entries(&mut entries, &arena, SortKey::Name, false);
        assert_eq!(names(&entries, &arena), ["b", "a", "z.txt", "b.txt"]);
    }

    #[test]
    fn names_sort_naturally() {
        let (mut entries, arena) = listing(&[
            ("file10.txt", false, 1),
            ("file2.txt", false, 1),
            ("File1.txt", false, 1),
        ]);
        sort_entries(&mut entries, &arena, SortKey::Name, true);
        assert_eq!(
            names(&entries, &arena),
            ["File1.txt", "file2.txt", "file10.txt"]
        );
    }

    #[test]
    fn size_sort_keeps_folders_first() {
        let (mut entries, arena) = listing(&[
            ("big.bin", false, 100),
            ("small.bin", false, 1),
            ("folder", true, 0),
        ]);
        sort_entries(&mut entries, &arena, SortKey::Size, false);
        assert_eq!(names(&entries, &arena), ["folder", "big.bin", "small.bin"]);
    }
}
