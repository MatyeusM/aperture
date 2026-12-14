//! Model roles and batch application for the browser listing.

use core::pin::Pin;
use std::sync::atomic::Ordering;

use std::path::PathBuf;

use aperture_core::entry::{FileEntry, FileKind, ListingEntry, format_modified, human_size};
use aperture_core::listing::ListingFingerprint;
use aperture_core::sort::{SortKey, entry_ordering, sort_entries};
use cxx_qt::CxxQtType;
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QVariant};

use crate::app::qobject::{AppController, QVector_i32};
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
const ROLE_DESCRIPTION: i32 = 0x010B;
const ROLE_HIDDEN: i32 = 0x010C;
const ROLE_IS_IMAGE: i32 = 0x010D;
const ROLE_IS_ARCHIVE: i32 = 0x010E;
const ROLE_IS_DESKTOP: i32 = 0x0110;
pub(crate) const ROLE_ITEM_COUNT: i32 = 0x0111;

/// Cumulative scanner counters carried with each streamed batch.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct BatchCounts {
    pub hidden: usize,
    pub total: u64,
    pub errors: usize,
    pub fingerprint: ListingFingerprint,
    /// The entries already arrive in final sorted order (worker-sorted
    /// first flush, or a cached snapshot stored sorted), so the closing
    /// sort on this thread can be skipped.
    pub presorted: bool,
}

impl AppController {
    pub(crate) fn apply_batch(
        mut self: Pin<&mut Self>,
        mut entries: Vec<ListingEntry>,
        names_chunk: Vec<u8>,
        counts: BatchCounts,
        done: bool,
        sort: SortKey,
        ascending: bool,
    ) {
        let BatchCounts {
            hidden,
            total,
            errors,
            fingerprint,
            presorted,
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
                rust.names.clear();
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
                let base = rust.names.len() as u32;
                for entry in &mut entries {
                    entry.name_start += base;
                }
                rust.names.extend(names_chunk);
                rust.entries.extend(entries);
                rust.hidden_count = hidden as i32;
                rust.listing_fingerprint = fingerprint;
                rust.listing_total_size = total;
                if !presorted {
                    let names = std::mem::take(&mut rust.names);
                    sort_entries(&mut rust.entries, &names, sort, ascending);
                    rust.names = names;
                }
                rust.rebuild_visible();
                // Estimate before cloning: a listing over the cache byte
                // budget would be rejected on insert, so don't pay for
                // the clone (on this thread) in the first place.
                if aperture_core::listing::estimated_entries_bytes(&rust.entries, rust.names.len())
                    <= aperture_core::listing::MAX_RECENT_LISTING_BYTES
                {
                    let key = aperture_core::listing::listing_key(&rust.current, &rust.options);
                    let listing = aperture_core::listing::DirectoryListing {
                        path: rust.current.clone(),
                        entries: rust.entries.clone(),
                        names: rust.names.clone(),
                        hidden_count: hidden,
                        total_size: total,
                        fingerprint,
                    };
                    if let Ok(mut cache) = aperture_core::listing::recent_listings().lock() {
                        cache.insert(key, listing);
                    }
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
                        needle.is_empty()
                            || entry.name(&names_chunk).to_lowercase().contains(&needle)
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
                let base = rust.names.len() as u32;
                for entry in &mut entries {
                    entry.name_start += base;
                }
                rust.names.extend(names_chunk);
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
            self.as_mut().recount_folders();
            // Watcher events arrived while this listing was streaming (or
            // a launch was in flight): run one catch-up pass now.
            if self.watcher_deferred {
                self.as_mut().rust_mut().watcher_deferred = false;
                self.as_mut().quiet_reload();
            }
        }
    }
}

/// One watched name's final state, resolved on a worker: the entry as a
/// fresh scan would produce it, or `None` when the name no longer exists
/// (or is filtered out by the listing options, see `count_as_hidden`).
pub(crate) struct WatchChange {
    pub path: PathBuf,
    pub entry: Option<FileEntry>,
    pub count_as_hidden: bool,
}

fn emit_row_changed(object: &mut Pin<&mut AppController>, row: usize) {
    let mut roles = QVector_i32::default();
    for role in [
        ROLE_NAME,
        ROLE_PATH,
        ROLE_IS_DIR,
        ROLE_IS_SYMLINK,
        ROLE_SIZE,
        ROLE_SIZE_LABEL,
        ROLE_MODIFIED,
        ROLE_KIND,
        ROLE_KIND_LABEL,
        ROLE_ICON_NAME,
        ROLE_DESCRIPTION,
        ROLE_HIDDEN,
        ROLE_IS_IMAGE,
        ROLE_IS_ARCHIVE,
        ROLE_IS_DESKTOP,
        ROLE_ITEM_COUNT,
    ] {
        roles.append(role);
    }
    let index = unsafe {
        object
            .as_ref()
            .model_index(row as i32, 0, &QModelIndex::default())
    };
    unsafe {
        object.as_mut().data_changed(&index, &index, &roles);
    }
}

impl AppController {
    /// Apply watcher-resolved name changes to the live model with
    /// structural signals (insert/remove at the sorted position,
    /// dataChanged in place), keeping the listing fingerprint and total
    /// size in step so later full comparisons stay valid. Entries are
    /// matched by name (all are direct children of the current folder);
    /// replacements/moves reuse the existing arena name range.
    pub(crate) fn apply_watch_changes(mut self: Pin<&mut Self>, changes: Vec<WatchChange>) {
        use std::cmp::Ordering;

        let sort = self.options.sort;
        let ascending = self.options.ascending;
        let needle = self.filter.to_lowercase();
        let parent = self.current.clone();
        let mut changed_any = false;
        let mut inserted_dir = false;
        let mut hidden_delta: i32 = 0;

        for change in changes {
            let path = change.path;
            let target_name: Vec<u8> = {
                #[cfg(unix)]
                {
                    use std::os::unix::ffi::OsStrExt;
                    path.file_name()
                        .map(|name| name.as_bytes().to_vec())
                        .unwrap_or_default()
                }
                #[cfg(not(unix))]
                {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned().into_bytes())
                        .unwrap_or_default()
                }
            };
            // (storage position, name range, rendered hash, is_dir, size,
            // item_count, visible row) of the stored entry, if any.
            let existing = {
                let pinned = self.as_ref();
                let rust = pinned.rust();
                rust.entries
                    .iter()
                    .position(|entry| entry.name_bytes(&rust.names) == target_name.as_slice())
                    .map(|pos| {
                        let old = &rust.entries[pos];
                        (
                            pos,
                            (old.name_start, old.name_len),
                            old.rendered_hash(&parent, &rust.names),
                            old.is_dir(),
                            old.size,
                            old.item_count(),
                            rust.visible.iter().position(|&index| index == pos),
                        )
                    })
            };

            match (existing, change.entry) {
                (None, None) => {
                    if change.count_as_hidden {
                        hidden_delta += 1;
                    }
                }
                (Some((pos, _, old_hash, old_is_dir, old_size, _, old_row)), None) => {
                    if let Some(row) = old_row {
                        unsafe {
                            self.as_mut().begin_remove_rows(
                                &QModelIndex::default(),
                                row as i32,
                                row as i32,
                            );
                        }
                    }
                    {
                        let mut rust = self.as_mut().rust_mut();
                        rust.entries.remove(pos);
                        rust.listing_fingerprint.remove_hash(old_hash);
                        if !old_is_dir {
                            rust.listing_total_size =
                                rust.listing_total_size.saturating_sub(old_size);
                        }
                        if let Some(row) = old_row {
                            rust.visible.remove(row);
                        }
                        for index in rust.visible.iter_mut() {
                            if *index > pos {
                                *index -= 1;
                            }
                        }
                        rust.selection_paths.remove(&path);
                    }
                    if old_row.is_some() {
                        unsafe {
                            self.as_mut().end_remove_rows();
                        }
                    }
                    changed_any = true;
                }
                (None, Some(new_entry)) => {
                    let new_hash = new_entry.rendered_hash();
                    let new_is_dir = new_entry.is_dir;
                    let new_size = new_entry.size;
                    let new_passes =
                        needle.is_empty() || new_entry.name().to_lowercase().contains(&needle);
                    let insert_pos = {
                        let mut scratch: Vec<u8> = Vec::new();
                        let candidate = ListingEntry::from_file_entry(&new_entry, &mut scratch);
                        let pinned = self.as_ref();
                        let rust = pinned.rust();
                        rust.entries
                            .iter()
                            .take_while(|entry| {
                                entry_ordering(
                                    entry,
                                    &rust.names,
                                    &candidate,
                                    &scratch,
                                    sort,
                                    ascending,
                                ) != Ordering::Greater
                            })
                            .count()
                    };
                    let new_row = if new_passes {
                        let pinned = self.as_ref();
                        let rust = pinned.rust();
                        rust.visible.partition_point(|&index| index < insert_pos)
                    } else {
                        0
                    };
                    if new_passes {
                        unsafe {
                            self.as_mut().begin_insert_rows(
                                &QModelIndex::default(),
                                new_row as i32,
                                new_row as i32,
                            );
                        }
                    }
                    {
                        let mut rust = self.as_mut().rust_mut();
                        if new_passes {
                            for index in rust.visible[new_row..].iter_mut() {
                                *index += 1;
                            }
                            rust.visible.insert(new_row, insert_pos);
                        }
                        let candidate = ListingEntry::from_file_entry(&new_entry, &mut rust.names);
                        rust.entries.insert(insert_pos, candidate);
                        rust.listing_fingerprint.add_hash(new_hash);
                        if !new_is_dir {
                            rust.listing_total_size =
                                rust.listing_total_size.saturating_add(new_size);
                        }
                    }
                    if new_passes {
                        unsafe {
                            self.as_mut().end_insert_rows();
                        }
                    }
                    inserted_dir |= new_is_dir;
                    changed_any = true;
                }
                (
                    Some((pos, old_range, old_hash, old_is_dir, old_size, old_count, old_row)),
                    Some(new_entry),
                ) => {
                    let new_hash = new_entry.rendered_hash();
                    if new_hash == old_hash {
                        continue; // rendered identical (log appends etc.)
                    }
                    let new_is_dir = new_entry.is_dir;
                    let new_size = new_entry.size;
                    // Candidate sharing the old name range (same path),
                    // for ordering comparisons against the main arena.
                    let mut candidate = ListingEntry::from_file_entry_reusing(
                        &new_entry,
                        &mut Vec::new(),
                        Some(old_range),
                    );
                    candidate.set_item_count(old_count);
                    // Position among the remaining entries, if the old
                    // one were removed.
                    let target = {
                        let pinned = self.as_ref();
                        let rust = pinned.rust();
                        rust.entries
                            .iter()
                            .enumerate()
                            .filter(|(index, _)| *index != pos)
                            .take_while(|(_, entry)| {
                                entry_ordering(
                                    entry,
                                    &rust.names,
                                    &candidate,
                                    &rust.names,
                                    sort,
                                    ascending,
                                ) != Ordering::Greater
                            })
                            .count()
                    };
                    if target == pos {
                        // Same sorted position: replace in place.
                        {
                            let mut rust = self.as_mut().rust_mut();
                            rust.listing_fingerprint.remove_hash(old_hash);
                            rust.listing_fingerprint.add_hash(new_hash);
                            if !old_is_dir {
                                rust.listing_total_size =
                                    rust.listing_total_size.saturating_sub(old_size);
                            }
                            if !new_is_dir {
                                rust.listing_total_size =
                                    rust.listing_total_size.saturating_add(new_size);
                            }
                            rust.entries[pos] = candidate;
                        }
                        if let Some(row) = old_row {
                            emit_row_changed(&mut self, row);
                        }
                    } else {
                        // Move: remove, then insert at the target slot.
                        if let Some(row) = old_row {
                            unsafe {
                                self.as_mut().begin_remove_rows(
                                    &QModelIndex::default(),
                                    row as i32,
                                    row as i32,
                                );
                            }
                        }
                        {
                            let mut rust = self.as_mut().rust_mut();
                            rust.entries.remove(pos);
                            rust.listing_fingerprint.remove_hash(old_hash);
                            if !old_is_dir {
                                rust.listing_total_size =
                                    rust.listing_total_size.saturating_sub(old_size);
                            }
                            if let Some(row) = old_row {
                                rust.visible.remove(row);
                            }
                            for index in rust.visible.iter_mut() {
                                if *index > pos {
                                    *index -= 1;
                                }
                            }
                        }
                        if old_row.is_some() {
                            unsafe {
                                self.as_mut().end_remove_rows();
                            }
                        }

                        let new_passes =
                            needle.is_empty() || new_entry.name().to_lowercase().contains(&needle);
                        let new_row = if new_passes {
                            let pinned = self.as_ref();
                            let rust = pinned.rust();
                            rust.visible.partition_point(|&index| index < target)
                        } else {
                            0
                        };
                        if new_passes {
                            unsafe {
                                self.as_mut().begin_insert_rows(
                                    &QModelIndex::default(),
                                    new_row as i32,
                                    new_row as i32,
                                );
                            }
                        }
                        {
                            let mut rust = self.as_mut().rust_mut();
                            if new_passes {
                                for index in rust.visible[new_row..].iter_mut() {
                                    *index += 1;
                                }
                                rust.visible.insert(new_row, target);
                            }
                            rust.entries.insert(target, candidate);
                            rust.listing_fingerprint.add_hash(new_hash);
                            if !new_is_dir {
                                rust.listing_total_size =
                                    rust.listing_total_size.saturating_add(new_size);
                            }
                        }
                        if new_passes {
                            unsafe {
                                self.as_mut().end_insert_rows();
                            }
                        }
                    }
                    changed_any = true;
                }
            }
        }

        if hidden_delta > 0 {
            self.as_mut().rust_mut().hidden_count += hidden_delta;
        }
        if changed_any || hidden_delta > 0 {
            let count = self.visible.len() as i32;
            let hidden_count = self.hidden_count;
            let summary = self.summary_text();
            self.as_mut().set_visible_count(count);
            if hidden_delta > 0 {
                self.as_mut().set_hidden_count(hidden_count);
            }
            self.as_mut().set_summary(QString::from(&summary));
            let revision = self.data_revision.wrapping_add(1);
            self.as_mut().set_data_revision(revision);
            if inserted_dir {
                self.as_mut().recount_folders();
            }
        }
    }
}

impl AppController {
    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(entry) = self.entry_at(index.row()) else {
            return QVariant::default();
        };
        match role {
            ROLE_NAME => variant::text(&entry.name(&self.names)),
            ROLE_PATH => variant::text(&self.entry_path(entry).to_string_lossy()),
            ROLE_IS_DIR => variant::flag(entry.is_dir()),
            ROLE_IS_SYMLINK => variant::flag(entry.is_symlink()),
            ROLE_SIZE => variant::number(entry.size as i64),
            ROLE_SIZE_LABEL => {
                if entry.is_dir() {
                    variant::text("")
                } else {
                    variant::text(&human_size(entry.size))
                }
            }
            ROLE_MODIFIED => variant::text(&format_modified(entry.modified())),
            ROLE_KIND => variant::text(entry.kind.label()),
            ROLE_KIND_LABEL => variant::text(entry.description()),
            ROLE_ICON_NAME => variant::text(entry.icon()),
            ROLE_DESCRIPTION => variant::text(entry.description()),
            ROLE_HIDDEN => variant::flag(entry.hidden()),
            ROLE_IS_IMAGE => variant::flag(entry.kind == FileKind::Image),
            ROLE_IS_ARCHIVE => variant::flag(entry.kind == FileKind::Archive),
            ROLE_IS_DESKTOP => variant::flag(entry.kind == FileKind::Desktop),
            ROLE_ITEM_COUNT => match entry.item_count() {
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
            (ROLE_DESCRIPTION, "description"),
            (ROLE_HIDDEN, "hidden"),
            (ROLE_IS_IMAGE, "isImage"),
            (ROLE_IS_ARCHIVE, "isArchive"),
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
