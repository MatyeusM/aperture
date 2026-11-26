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

impl AppController {
    pub(crate) fn apply_batch(
        mut self: Pin<&mut Self>,
        entries: Vec<FileEntry>,
        hidden: usize,
        total: u64,
        done: bool,
        sort: SortKey,
        ascending: bool,
    ) {
        let filtered = !self.filter.is_empty();
        let generation = self.generation.load(Ordering::SeqCst);

        // Streamed batches may arrive before the old directory is cleared.
        // Remove its rows once, right before the first new batch is inserted,
        // so the content area never flashes empty.
        if !done && !filtered && self.cleared_generation != generation {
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
            }
            if old > 0 {
                unsafe {
                    self.as_mut().end_remove_rows();
                }
            }
        }

        if done || filtered {
            self.as_mut().rust_mut().cleared_generation = generation;
            let before = self.visible.len() as i32;
            unsafe {
                if before > 0 {
                    self.as_mut()
                        .begin_remove_rows(&QModelIndex::default(), 0, before - 1);
                }
            }
            {
                let mut rust = self.as_mut().rust_mut();
                rust.entries.clear();
                rust.entries.extend(entries);
                rust.hidden_count = hidden as i32;
                if done {
                    sort_entries(&mut rust.entries, sort, ascending);
                }
                rust.rebuild_visible();
            }
            unsafe {
                if before > 0 {
                    self.as_mut().end_remove_rows();
                }
            }
            let count = self.visible.len() as i32;
            if count > 0 {
                unsafe {
                    self.as_mut()
                        .begin_insert_rows(&QModelIndex::default(), 0, count - 1);
                    self.as_mut().end_insert_rows();
                }
            }
            let summary = self.summary_text();
            self.as_mut().set_hidden_count(hidden as i32);
            self.as_mut().set_visible_count(count);
            self.as_mut().set_summary(QString::from(&summary));
            self.as_mut().set_loading(!done);
            let _ = total;
            return;
        }

        let count = entries.len() as i32;
        if count == 0 {
            self.as_mut().set_hidden_count(hidden as i32);
            return;
        }
        let start = self.visible.len() as i32;
        let end = start + count - 1;
        unsafe {
            self.as_mut()
                .begin_insert_rows(&QModelIndex::default(), start, end);
        }
        {
            let mut rust = self.as_mut().rust_mut();
            rust.entries.extend(entries);
            rust.hidden_count = hidden as i32;
            rust.rebuild_visible();
        }
        unsafe {
            self.as_mut().end_insert_rows();
        }
        let visible = self.visible.len() as i32;
        self.as_mut().set_hidden_count(hidden as i32);
        self.as_mut().set_visible_count(visible);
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
        ] {
            roles.insert(role, QByteArray::from(name));
        }
        roles
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.visible.len() as i32
    }
}
