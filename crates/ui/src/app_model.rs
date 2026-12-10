//! Model roles and batch application for the browser listing.

use core::pin::Pin;
use std::sync::atomic::Ordering;

use aperture_core::entry::{FileEntry, FileKind, format_modified, human_size};
use aperture_core::sort::{SortKey, sort_entries};
use cxx_qt::CxxQtType;
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QVariant};

use crate::app::qobject::AppController;
use crate::shared::file_uri;
use crate::variant;

const ROLE_NAME: i32 = 0x0100;
const ROLE_PATH: i32 = 0x0101;
const ROLE_IS_DIR: i32 = 0x0102;
const ROLE_IS_SYMLINK: i32 = 0x0103;
const ROLE_SIZE: i32 = 0x0104;
const ROLE_SIZE_LABEL: i32 = 0x0105;
const ROLE_MODIFIED: i32 = 0x0106;
const ROLE_KIND: i32 = 0x0107;
const ROLE_KIND_LABEL: i32 = 0x0108;
const ROLE_ICON_NAME: i32 = 0x0109;
const ROLE_CUSTOM_ICON: i32 = 0x010A;
const ROLE_DESCRIPTION: i32 = 0x010B;
const ROLE_HIDDEN: i32 = 0x010C;
const ROLE_IS_IMAGE: i32 = 0x010D;
const ROLE_IS_ARCHIVE: i32 = 0x010E;
const ROLE_EXTENSION: i32 = 0x010F;
const ROLE_IS_DESKTOP: i32 = 0x0110;
pub(crate) const ROLE_ITEM_COUNT: i32 = 0x0111;

/// Cumulative scanner counters carried with each streamed batch.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct BatchCounts {
    pub hidden: usize,
    pub total: u64,
    pub errors: usize,
}

impl AppController {
    pub(crate) fn apply_batch(
        mut self: Pin<&mut Self>,
        entries: Vec<FileEntry>,
        counts: BatchCounts,
        done: bool,
        sort: SortKey,
        ascending: bool,
    ) {
        let BatchCounts {
            hidden,
            total,
            errors,
        } = counts;
        let generation = self.generation.load(Ordering::SeqCst);

        // The first batch of a new generation replaces the old directory.
        // A cached snapshot also has to be replaced by the first streamed
        // batch, otherwise its rows would be appended twice.
        let clear = self.cleared_generation != generation || self.cache_applied;
        if clear {
            let old = self.visible.len() as i32;
            if old > 0 {
                unsafe {
                    self.as_mut()
                        .begin_remove_rows(&QModelIndex::default(), 0, old - 1);
                }
            }
            {
                let mut rust = self.as_mut().rust_mut();
                rust.entries.clear();
                rust.visible.clear();
                rust.cleared_generation = generation;
                rust.cache_applied = false;
            }
            if old > 0 {
                unsafe {
                    self.as_mut().end_remove_rows();
                }
            }
        }

        if done {
            // Sorting reorders every row, so reset once instead of emitting
            // thousands of move signals for a large directory.
            unsafe {
                self.as_mut().begin_reset_model();
            }
            {
                let mut rust = self.as_mut().rust_mut();
                rust.entries.extend(entries);
                rust.hidden_count = hidden as i32;
                sort_entries(&mut rust.entries, sort, ascending);
                rust.rebuild_visible();
                let key = aperture_core::listing::listing_key(&rust.current, &rust.options);
                let listing = aperture_core::listing::DirectoryListing {
                    path: rust.current.clone(),
                    entries: rust.entries.clone(),
                    hidden_count: hidden,
                    total_size: total,
                };
                if let Ok(mut cache) = aperture_core::listing::recent_listings().lock() {
                    cache.insert(key, listing);
                }
            }
            unsafe {
                self.as_mut().end_reset_model();
            }
        } else {
            let before = self.visible.len() as i32;
            // Qt's contract: beginInsertRows precedes the data change.
            // Count how many of the incoming entries pass the filter
            // first, signal, then mutate (append-only, so the visible
            // indices appended afterwards match the signaled range).
            let (start, added) = {
                let needle = self.filter.to_lowercase();
                let added = entries
                    .iter()
                    .filter(|entry| {
                        needle.is_empty() || entry.name.to_lowercase().contains(&needle)
                    })
                    .count() as i32;
                (self.entries.len(), added)
            };
            if added > 0 {
                unsafe {
                    self.as_mut().begin_insert_rows(
                        &QModelIndex::default(),
                        before,
                        before + added - 1,
                    );
                }
            }
            {
                let mut rust = self.as_mut().rust_mut();
                rust.entries.extend(entries);
                rust.hidden_count = hidden as i32;
                rust.append_visible(start);
            }
            if added > 0 {
                unsafe {
                    self.as_mut().end_insert_rows();
                }
            }
        }

        let count = self.visible.len() as i32;
        // Entries that failed to read are counted by the scanner; surface
        // incompleteness in the summary instead of letting the folder
        // silently look merely smaller than it is.
        let summary = if done && errors > 0 {
            format!("{} · some items could not be read", self.summary_text())
        } else {
            self.summary_text()
        };
        self.as_mut().set_hidden_count(hidden as i32);
        self.as_mut().set_visible_count(count);
        self.as_mut().set_summary(QString::from(&summary));
        self.as_mut().set_loading(!done);
        let revision = self.data_revision.wrapping_add(1);
        self.as_mut().set_data_revision(revision);

        if done {
            self.recount_folders();
        }
    }
}

impl AppController {
    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(entry) = self.entry_at(index.row()) else {
            return QVariant::default();
        };
        match role {
            ROLE_NAME => variant::text(&entry.name),
            ROLE_PATH => variant::text(&entry.path.to_string_lossy()),
            ROLE_IS_DIR => variant::flag(entry.is_dir),
            ROLE_IS_SYMLINK => variant::flag(entry.is_symlink),
            ROLE_SIZE => variant::number(entry.size as i64),
            ROLE_SIZE_LABEL => {
                if entry.is_dir {
                    variant::text("")
                } else {
                    variant::text(&human_size(entry.size))
                }
            }
            ROLE_MODIFIED => variant::text(&format_modified(entry.modified)),
            ROLE_KIND => variant::text(entry.kind.label()),
            ROLE_KIND_LABEL => variant::text(entry.description),
            ROLE_ICON_NAME => variant::text(entry.icon),
            ROLE_CUSTOM_ICON => {
                if let Some(path) = &entry.custom_icon {
                    variant::text(&file_uri(path))
                } else {
                    variant::text("")
                }
            }
            ROLE_DESCRIPTION => variant::text(entry.description),
            ROLE_HIDDEN => variant::flag(entry.hidden),
            ROLE_IS_IMAGE => variant::flag(entry.kind == FileKind::Image),
            ROLE_IS_ARCHIVE => variant::flag(entry.kind == FileKind::Archive),
            ROLE_EXTENSION => variant::text(&entry.extension),
            ROLE_IS_DESKTOP => variant::flag(entry.kind == FileKind::Desktop),
            ROLE_ITEM_COUNT => match entry.item_count {
                Some(count) => variant::number(count as i64),
                None => QVariant::default(),
            },
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut roles = QHash::<QHashPair_i32_QByteArray>::default();
        for (role, name) in [
            (ROLE_NAME, "name"),
            (ROLE_PATH, "path"),
            (ROLE_IS_DIR, "isDir"),
            (ROLE_IS_SYMLINK, "isSymlink"),
            (ROLE_SIZE, "size"),
            (ROLE_SIZE_LABEL, "sizeLabel"),
            (ROLE_MODIFIED, "modified"),
            (ROLE_KIND, "kind"),
            (ROLE_KIND_LABEL, "kindLabel"),
            (ROLE_ICON_NAME, "iconName"),
            (ROLE_CUSTOM_ICON, "customIcon"),
            (ROLE_DESCRIPTION, "description"),
            (ROLE_HIDDEN, "hidden"),
            (ROLE_IS_IMAGE, "isImage"),
            (ROLE_IS_ARCHIVE, "isArchive"),
            (ROLE_EXTENSION, "extension"),
            (ROLE_IS_DESKTOP, "isDesktop"),
            (ROLE_ITEM_COUNT, "itemCount"),
        ] {
            roles.insert(role, QByteArray::from(name));
        }
        roles
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.visible.len() as i32
    }
}
