//! Preserve directory counts across scans and patch ordinary file writes
//! without reading the parent again.
use super::{DirectoryListing, FileEntry, ListingEntry};
use crate::sort::{SortKey, entry_ordering};
use std::collections::HashMap;

/// Keep known counts visible until replacement counts arrive. The caller
/// supplies the previous listing only for the same path and hidden policy.
/// Return just the directories whose child counts need checking.
pub fn retain_counts(
    old: &[ListingEntry],
    names: &[u8],
    next: &mut DirectoryListing,
) -> Vec<usize> {
    let counts: HashMap<_, _> = old
        .iter()
        .filter(|e| e.is_dir() && e.item_count().is_some())
        .map(|e| (e.name_bytes(names), e))
        .collect();
    let mut recount = Vec::new();
    for (index, entry) in next.entries.iter_mut().enumerate() {
        if !entry.is_dir() {
            continue;
        }
        if let Some(previous) = counts.get(entry.name_bytes(&next.names))
            && previous.is_symlink() == entry.is_symlink()
        {
            entry.set_item_count(previous.item_count());
            if entry.modified().is_some() && entry.modified() == previous.modified() {
                continue;
            }
        }
        recount.push(index);
    }
    recount
}

#[derive(Debug, PartialEq, Eq)]
pub enum FileUpdate {
    InPlace,
    Reordered,
    Rescan,
}

/// Only previously listed files can be patched. The directory prefix of
/// the sorted list stays fixed, so pending count results keep their indices.
pub fn update_file(
    entries: &mut [ListingEntry],
    names: &mut Vec<u8>,
    total: &mut u64,
    file: &FileEntry,
    key: SortKey,
    ascending: bool,
) -> FileUpdate {
    let Some(name) = file.path.file_name() else {
        return FileUpdate::Rescan;
    };
    if file.is_dir || file.is_symlink {
        return FileUpdate::Rescan;
    }
    let Some(i) = entries
        .iter()
        .position(|e| e.name_bytes(names) == name.as_encoded_bytes())
    else {
        return FileUpdate::Rescan;
    };
    let old = entries[i];
    if old.is_dir() || old.is_symlink() {
        return FileUpdate::Rescan;
    }
    let new =
        ListingEntry::from_file_entry_reusing(file, names, Some((old.name_start, old.name_len)));
    *total = total.saturating_sub(old.size).saturating_add(new.size);
    entries[i] = new;
    let order = |other: &ListingEntry| entry_ordering(other, names, &new, names, key, ascending);
    if i > 0 && order(&entries[i - 1]).is_gt() {
        let start = entries[..i].partition_point(|e| !order(e).is_gt());
        entries[start..=i].rotate_right(1);
    } else if i + 1 < entries.len() && order(&entries[i + 1]).is_lt() {
        let n = entries[i + 1..].partition_point(|e| order(e).is_lt());
        entries[i..=i + n].rotate_left(1);
    } else {
        return FileUpdate::InPlace;
    }
    FileUpdate::Reordered
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listing::{ListingOptions, read_directory};
    use std::fs;

    #[test]
    fn retain_by_name_after_reordering_and_recount_only_changed_folders() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a", "b"] {
            fs::create_dir(dir.path().join(name)).unwrap();
        }
        let mut old = read_directory(dir.path(), &Default::default()).unwrap();
        old.entries[0].set_item_count(Some(0));
        old.entries[1].set_item_count(Some(7));
        fs::create_dir(dir.path().join("c")).unwrap();
        let mut new = read_directory(
            dir.path(),
            &ListingOptions {
                ascending: false,
                ..Default::default()
            },
        )
        .unwrap();
        new.entries[1].modified_secs += 1;
        assert_eq!(retain_counts(&old.entries, &old.names, &mut new), [0, 1]);
        assert_eq!(new.entries[1].item_count(), Some(7));
        assert_eq!(new.entries[2].item_count(), Some(0));
    }

    #[test]
    fn growing_file_keeps_folder_indices_and_matches_full_sort() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("folder")).unwrap();
        fs::write(dir.path().join("fixed"), [1; 5]).unwrap();
        let path = dir.path().join("download");
        fs::write(&path, []).unwrap();
        for sort in [
            SortKey::Size,
            SortKey::Modified,
            SortKey::Kind,
            SortKey::Name,
        ] {
            for ascending in [true, false] {
                let options = ListingOptions {
                    sort,
                    ascending,
                    ..Default::default()
                };
                let mut listing = read_directory(dir.path(), &options).unwrap();
                let names = listing.names.clone();
                listing.entries[0].set_item_count(Some(12));
                for size in [3, 20, 1, 7] {
                    fs::write(&path, vec![0; size]).unwrap();
                    let file = FileEntry::from_child(dir.path(), "download".as_ref()).unwrap();
                    assert_ne!(
                        update_file(
                            &mut listing.entries,
                            &mut listing.names,
                            &mut listing.total_size,
                            &file,
                            sort,
                            ascending
                        ),
                        FileUpdate::Rescan
                    );
                    let fresh = read_directory(dir.path(), &options).unwrap();
                    assert_eq!(listing.total_size, fresh.total_size);
                    assert_eq!(listing.names, names);
                    assert_eq!(listing.entries[0].item_count(), Some(12));
                    for i in 0..3 {
                        assert_eq!(listing.path_at(i), fresh.path_at(i));
                    }
                }
            }
        }
    }
}
