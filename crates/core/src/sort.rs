use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::entry::FileEntry;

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
pub fn sort_entries(entries: &mut [FileEntry], key: SortKey, ascending: bool) {
    entries.sort_by(|a, b| {
        let folder_order = b.is_dir.cmp(&a.is_dir);
        if folder_order != Ordering::Equal {
            return folder_order;
        }

        let primary = match key {
            SortKey::Name => compare_names(&a.name, &b.name),
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Modified => a.modified.cmp(&b.modified),
            // Name tie-break stays outside the reversal below, so descending
            // sorts order equal groups by ascending name for every key.
            SortKey::Kind => a.kind.label().cmp(b.kind.label()),
        };

        let primary = if ascending {
            primary
        } else {
            primary.reverse()
        };
        if primary == Ordering::Equal {
            compare_names(&a.name, &b.name)
        } else {
            primary
        }
    });
}

fn compare_names(a: &str, b: &str) -> Ordering {
    natord::compare(&a.to_lowercase(), &b.to_lowercase()).then_with(|| natord::compare(a, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{FileEntry, FileKind};
    use std::path::PathBuf;
    use std::time::SystemTime;

    fn entry(name: &str, is_dir: bool, size: u64) -> FileEntry {
        FileEntry {
            name: name.into(),
            path: PathBuf::from(name),
            is_dir,
            is_symlink: false,
            size,
            modified: Some(SystemTime::UNIX_EPOCH),
            extension: String::new(),
            kind: if is_dir {
                FileKind::Folder
            } else {
                FileKind::Other
            },
            hidden: false,
            icon: "file",
            custom_icon: None,
            description: "file",
            item_count: None,
        }
    }

    #[test]
    fn folders_stay_first_in_both_directions() {
        let mut entries = vec![
            entry("z.txt", false, 1),
            entry("a", true, 0),
            entry("b.txt", false, 2),
            entry("b", true, 0),
        ];
        sort_entries(&mut entries, SortKey::Name, true);
        assert_eq!(
            entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["a", "b", "b.txt", "z.txt"]
        );
        sort_entries(&mut entries, SortKey::Name, false);
        assert_eq!(
            entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["b", "a", "z.txt", "b.txt"]
        );
    }

    #[test]
    fn names_sort_naturally() {
        let mut entries = vec![
            entry("file10.txt", false, 1),
            entry("file2.txt", false, 1),
            entry("File1.txt", false, 1),
        ];
        sort_entries(&mut entries, SortKey::Name, true);
        assert_eq!(
            entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["File1.txt", "file2.txt", "file10.txt"]
        );
    }

    #[test]
    fn size_sort_keeps_folders_first() {
        let mut entries = vec![
            entry("big.bin", false, 100),
            entry("small.bin", false, 1),
            entry("folder", true, 0),
        ];
        sort_entries(&mut entries, SortKey::Size, false);
        assert_eq!(
            entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["folder", "big.bin", "small.bin"]
        );
    }
}
