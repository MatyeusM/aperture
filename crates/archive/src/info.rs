//! Archive listing types: [`ArchiveInfo`] (whole archive) and
//! [`ArchiveListing`] (one folder level, synthesized folders included).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{ArchiveEntry, ArchiveFormat, normalize_archive_path, split_archive_path};

/// A complete archive listing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveInfo {
    pub path: PathBuf,
    pub format: ArchiveFormat,
    pub format_label: String,
    pub entries: Vec<ArchiveEntry>,
    pub total_size: u64,
    pub file_count: usize,
    pub folder_count: usize,
    pub encrypted: bool,
    pub unsafe_entries: usize,
}

impl ArchiveInfo {
    pub fn new(path: &Path, format: ArchiveFormat, entries: Vec<ArchiveEntry>) -> Self {
        let mut entries: Vec<ArchiveEntry> = entries
            .into_iter()
            .filter(|entry| !(entry.safe && entry.path == "/"))
            .collect();

        // Lowercase keys are computed once per entry, not twice per
        // comparison; indices are sorted so entries are not moved around.
        let lower: Vec<String> = entries
            .iter()
            .map(|entry| entry.path.to_lowercase())
            .collect();
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_by(|&a, &b| {
            natord::compare(&lower[a], &lower[b])
                .then_with(|| entries[a].path.cmp(&entries[b].path))
        });
        let mut taken: Vec<Option<ArchiveEntry>> = entries.drain(..).map(Some).collect();
        entries.extend(
            order
                .iter()
                .map(|&index| taken[index].take().expect("permutation")),
        );

        let total_size = entries
            .iter()
            .filter(|entry| !entry.is_dir)
            .fold(0u64, |total, entry| total.saturating_add(entry.size));
        let folder_count = entries.iter().filter(|entry| entry.is_dir).count();
        let file_count = entries.len() - folder_count;
        let encrypted = entries.iter().any(|entry| entry.encrypted);
        let unsafe_entries = entries.iter().filter(|entry| !entry.safe).count();

        Self {
            path: path.to_path_buf(),
            format,
            format_label: format.label().to_string(),
            entries,
            total_size,
            file_count,
            folder_count,
            encrypted,
            unsafe_entries,
        }
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.folder_count > 0 {
            parts.push(format!("{} folders", self.folder_count));
        }
        parts.push(format!("{} files", self.file_count));
        if self.encrypted {
            parts.push("encrypted".into());
        }
        parts.join(" · ")
    }

    /// One folder level inside the archive, as shown by the browser.
    ///
    /// Archives often omit explicit folder entries, so missing folders are
    /// synthesized from the paths of their children. Unsafe entries are never
    /// included; the UI surfaces them through [`ArchiveInfo::unsafe_entries`].
    pub fn browse(&self, path: &str) -> ArchiveListing {
        let current = normalize_archive_path(path);
        let current_parts = split_archive_path(&current);
        let mut folders: HashMap<String, ArchiveEntry> = HashMap::new();
        let mut files: HashMap<String, ArchiveEntry> = HashMap::new();

        for entry in &self.entries {
            if !entry.safe {
                continue;
            }
            let parts = split_archive_path(&entry.path);
            if parts.len() <= current_parts.len() {
                continue;
            }
            if parts[..current_parts.len()] != current_parts[..] {
                continue;
            }

            let rest = &parts[current_parts.len()..];
            let child_path = parts[..=current_parts.len()].join("/");
            let child_name = parts[current_parts.len()].to_string();

            if rest.len() > 1 || entry.is_dir {
                files.remove(&child_path);
                let folder = folders.entry(child_path.clone()).or_insert_with(|| {
                    let mut folder = ArchiveEntry::from_raw(&child_path);
                    folder.name = child_name;
                    folder.is_dir = true;
                    folder
                });
                if rest.len() == 1 && entry.is_dir {
                    folder.modified = entry.modified;
                    folder.mode = entry.mode;
                    folder.encrypted = entry.encrypted;
                    folder.is_symlink = entry.is_symlink;
                    folder.size = entry.size;
                    folder.compressed_size = entry.compressed_size;
                }
            } else if !folders.contains_key(&child_path) {
                let mut child = entry.clone();
                child.name = child_name;
                child.path = child_path.clone();
                files.insert(child_path, child);
            }
        }

        let mut entries: Vec<ArchiveEntry> =
            folders.into_values().chain(files.into_values()).collect();
        entries.sort_by(|a, b| {
            b.is_dir.cmp(&a.is_dir).then_with(|| {
                natord::compare(&a.name.to_lowercase(), &b.name.to_lowercase())
                    .then_with(|| a.name.cmp(&b.name))
            })
        });

        let folder_count = entries.iter().filter(|entry| entry.is_dir).count();
        let file_count = entries.len() - folder_count;
        let total_size = entries
            .iter()
            .filter(|entry| !entry.is_dir)
            .fold(0u64, |total, entry| total.saturating_add(entry.size));
        let hidden_count = entries
            .iter()
            .filter(|entry| entry.name.starts_with('.'))
            .count();

        ArchiveListing {
            path: current,
            entries,
            total_size,
            file_count,
            folder_count,
            hidden_count,
        }
    }

    pub fn unsafe_entries(&self) -> Vec<&ArchiveEntry> {
        self.entries.iter().filter(|entry| !entry.safe).collect()
    }
}

/// One folder level inside an archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchiveListing {
    /// Current folder inside the archive; empty at the root.
    pub path: String,
    pub entries: Vec<ArchiveEntry>,
    pub total_size: u64,
    pub file_count: usize,
    pub folder_count: usize,
    pub hidden_count: usize,
}

impl ArchiveListing {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Parent folder, or `None` at the archive root.
    pub fn parent(&self) -> Option<String> {
        if self.path.is_empty() {
            return None;
        }
        Some(
            self.path
                .rsplit_once('/')
                .map(|(parent, _)| parent.to_string())
                .unwrap_or_default(),
        )
    }

    pub fn summary(&self) -> String {
        match (self.folder_count, self.file_count) {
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
