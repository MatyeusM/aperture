//! Browser navigation, view preferences, and row opening.

use core::pin::Pin;
use std::path::{Path, PathBuf};

use aperture_core::settings::{Settings, ThemeMode, ViewMode};
use aperture_core::watch::FileWatcher;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QModelIndex, QString, QStringList, QVector};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crate::app::qobject::{AppController, QVector_i32};
use crate::runtime;
use crate::shared::{sort_key_from_index, sort_key_index, to_paths, update_settings};

/// Compare paths without touching the filesystem. Collapses redundant
/// separators and `.` components so clicking the current place is a no-op.
fn lexical_path(text: &str) -> PathBuf {
    let absolute = text.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in text.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            value => parts.push(value),
        }
    }
    let mut result = if absolute {
        PathBuf::from("/")
    } else {
        PathBuf::new()
    };
    for part in parts {
        result.push(part);
    }
    result
}

impl AppController {
    pub fn navigate(self: Pin<&mut Self>, path: QString) {
        let text = path.to_string();
        if text.trim().is_empty() {
            return;
        }
        let requested = lexical_path(&text);
        if requested == self.current {
            return;
        }
        self.start_load(requested, true);
    }

    pub fn go_back(mut self: Pin<&mut Self>) {
        let Some(previous) = self.as_mut().rust_mut().back.pop() else {
            return;
        };
        let current = self.current.clone();
        self.as_mut().rust_mut().forward.push(current);
        self.start_load(previous, false);
    }

    pub fn go_forward(mut self: Pin<&mut Self>) {
        let Some(next) = self.as_mut().rust_mut().forward.pop() else {
            return;
        };
        let current = self.current.clone();
        self.as_mut().rust_mut().back.push(current);
        self.start_load(next, false);
    }

    pub fn go_up(self: Pin<&mut Self>) {
        let Some(parent) = self.current.parent().map(Path::to_path_buf) else {
            return;
        };
        if parent == self.current {
            return;
        }
        self.start_load(parent, true);
    }

    pub fn watch_settings(mut self: Pin<&mut Self>) {
        let Some(path) = Settings::path() else {
            return;
        };
        let thread = self.qt_thread();
        let generation = self.as_mut().rust_mut().settings_watch_gen.clone();
        let token = generation.fetch_add(1, Ordering::SeqCst) + 1;

        // Registration happens on a worker (it is a filesystem/watch
        // syscall), with a short retry: on first run the config directory
        // may not exist yet and the asynchronous settings save is what
        // creates it. A failed start must not silently lose watching
        // until restart.
        std::thread::spawn(move || {
            let mut watcher = None;
            for _attempt in 0..80 {
                if generation.load(Ordering::SeqCst) != token {
                    return;
                }
                let callback_thread = thread.clone();
                let callback_path = path.clone();
                let started = FileWatcher::start(path.clone(), move |_batch| {
                    let seen_version = crate::runtime::settings_version();
                    // Malformed or missing files are ignored entirely:
                    // falling back to defaults here would install them as
                    // current settings and the next ordinary save would
                    // overwrite the user's file with defaults.
                    let Some(settings) = Settings::load_from(&callback_path) else {
                        return;
                    };
                    let _ = callback_thread.queue(move |mut object| {
                        if crate::runtime::settings_version() != seen_version {
                            return; // superseded by a newer in-memory change
                        }
                        object.as_mut().apply_external_settings(settings);
                    });
                });
                match started {
                    Ok(started) => {
                        watcher = Some(started);
                        break;
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(25)),
                }
            }
            if let Some(started) = watcher {
                let _ = thread.queue(move |mut object| {
                    if generation.load(Ordering::SeqCst) != token {
                        return;
                    }
                    object.as_mut().rust_mut().settings_watcher = Some(started);
                });
            }
        });
    }

    pub(crate) fn apply_external_settings(mut self: Pin<&mut Self>, settings: Settings) {
        {
            let mut current = runtime::settings()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if *current == settings {
                return;
            }
            *current = settings.clone();
            runtime::bump_settings_version();
        }

        let reload = self.show_hidden != settings.show_hidden
            || self.sort_key != sort_key_index(settings.sort_key)
            || self.sort_ascending != settings.sort_ascending;

        {
            let mut rust = self.as_mut().rust_mut();
            rust.options.show_hidden = settings.show_hidden;
            rust.options.sort = settings.sort_key;
            rust.options.ascending = settings.sort_ascending;
        }
        self.as_mut().set_show_hidden(settings.show_hidden);
        self.as_mut().set_view_mode(match settings.view_mode {
            ViewMode::Icons => 1,
            ViewMode::List => 0,
        });
        self.as_mut()
            .set_sort_key(sort_key_index(settings.sort_key));
        self.as_mut().set_sort_ascending(settings.sort_ascending);
        self.as_mut().set_sidebar_visible(settings.sidebar_visible);
        self.as_mut().set_theme_mode(match settings.theme {
            ThemeMode::Dark => 1,
            ThemeMode::Light => 2,
            ThemeMode::System => 0,
        });

        if reload {
            self.reload();
        }
    }

    pub fn reload(self: Pin<&mut Self>) {
        let path = self.current.clone();
        self.start_load(path, false);
    }

    /// A watcher event: re-list off-thread and only touch the model if the
    /// folder really changed. Writing to a log file then causes no flicker.
    /// While a launch is in flight (`opening`), reloads are deferred
    /// instead: the starting app's temp/log writes would otherwise
    /// retrigger a full rescan (counts reset, then stream back) every
    /// watcher tick. One catch-up reload runs when the last launch
    /// clears (see `spawn_op_with`).
    pub fn quiet_reload(mut self: Pin<&mut Self>) {
        if self.opening {
            self.as_mut().rust_mut().watcher_deferred = true;
            return;
        }
        let path = self.current.clone();
        let options = self.options.clone();
        // Compare fingerprints captured from the completed listing: no
        // clone of the live entries on the Qt thread just to diff them.
        let previous_fingerprint = self.listing_fingerprint;
        let previous_total = self.listing_total_size;
        let generation = self.generation.clone();
        let token = generation.load(Ordering::SeqCst);
        let thread = self.qt_thread();
        crate::workers::quiet_reload_mailbox().submit(move || {
            let listing = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                aperture_core::listing::read_directory(&path, &options)
            }))
            .unwrap_or_else(|_| {
                Err(aperture_core::error::FsError::message(
                    "directory re-read failed unexpectedly",
                ))
            });
            let changed = match listing {
                Ok(listing) => {
                    // The fingerprint covers rendered per-entry values.
                    // The status-bar total is rendered from the sum, so
                    // compare its displayed form too (many small growths
                    // can cross a boundary without any single entry's
                    // displayed size changing).
                    listing.fingerprint != previous_fingerprint
                        || aperture_core::entry::human_size(previous_total)
                            != aperture_core::entry::human_size(listing.total_size)
                }
                Err(_) => true,
            };
            if !changed {
                return;
            }
            let _ = thread.queue(move |mut object| {
                if generation.load(Ordering::SeqCst) != token {
                    return;
                }
                object.as_mut().reload();
            });
        });
    }

    /// Resolve the hover-preview URL for `path`. Non-WebP images are
    /// served directly; WebP conversion (whole-file decode + PNG cache
    /// write) runs on a worker and lands in `preview_url` when done,
    /// dropped if a newer path was requested meanwhile. On conversion
    /// failure the original path is served, letting the QML Image
    /// report-decide between preview and "no preview".
    pub fn request_preview(mut self: Pin<&mut Self>, path: QString) {
        let requested = path.to_string();
        if self.preview_path.to_string() == requested && !self.preview_url.to_string().is_empty() {
            return;
        }
        let path_buf = PathBuf::from(&requested);
        let is_webp = path_buf
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("webp"));
        self.as_mut().set_preview_path(QString::from(&requested));
        if !is_webp {
            self.as_mut()
                .set_preview_url(QString::from(crate::shared::file_uri(&path_buf)));
            return;
        }
        self.as_mut().set_preview_url(QString::default());
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let url = match aperture_core::image_convert::webp_preview(&path_buf) {
                Ok(converted) => crate::shared::file_uri(&converted),
                Err(_) => crate::shared::file_uri(&path_buf),
            };
            let _ = thread.queue(move |mut object| {
                if object.preview_path.to_string() != requested {
                    return; // superseded by a newer hover target
                }
                object.as_mut().set_preview_url(QString::from(&url));
            });
        });
    }

    /// Incremental watcher path: resolve each changed name on a worker
    /// (stat only those entries) and apply the diffs to the model.
    /// Falls back to the fingerprint-compared full reload for overflows,
    /// large bursts, and while a scan is still streaming (the completed
    /// listing applies one catch-up pass via `watcher_deferred`).
    pub fn apply_watch_batch(mut self: Pin<&mut Self>, batch: aperture_core::watch::WatchBatch) {
        if self.opening {
            self.as_mut().rust_mut().watcher_deferred = true;
            return;
        }
        const MAX_INCREMENTAL: usize = 32;
        if batch.overflow || batch.names.len() > MAX_INCREMENTAL {
            self.quiet_reload();
            return;
        }
        if self.loading {
            self.as_mut().rust_mut().watcher_deferred = true;
            return;
        }

        let current = self.current.clone();
        let options = self.options.clone();
        let home = runtime::system().home_dir.clone();
        let generation = self.generation.clone();
        let token = generation.load(Ordering::SeqCst);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let is_home = home == current;
            let mut changes: Vec<crate::app_model::WatchChange> =
                Vec::with_capacity(batch.names.len());
            for name in &batch.names {
                let path = current.join(name);
                let lossy = name.to_string_lossy();
                let count_as_hidden = lossy.starts_with('.') && !options.show_hidden;
                let filtered_out = count_as_hidden
                    || (options.hide_desktop
                        && match &options.desktop_dir {
                            Some(desktop) => &path == desktop,
                            None => is_home && lossy == "Desktop",
                        });
                let entry = if filtered_out {
                    None
                } else {
                    aperture_core::entry::FileEntry::from_child(&current, name)
                };
                changes.push(crate::app_model::WatchChange {
                    path,
                    entry,
                    count_as_hidden,
                });
            }
            let _ = thread.queue(move |mut object| {
                if generation.load(Ordering::SeqCst) != token {
                    return;
                }
                object.as_mut().apply_watch_changes(changes);
            });
        });
    }

    pub fn recount_folders(self: Pin<&mut Self>) {
        let folders: Vec<(PathBuf, usize)> = self
            .visible
            .iter()
            .enumerate()
            .filter(|(_, index)| {
                self.entries
                    .get(**index)
                    .is_some_and(|entry| entry.is_dir() && entry.item_count().is_none())
            })
            .map(|(row, index)| (self.entry_path(&self.entries[*index]), row))
            .collect();
        if folders.is_empty() {
            return;
        }

        let show_hidden = self.options.show_hidden;
        let generation = self.generation.clone();
        let token = generation.load(Ordering::SeqCst);
        let count_generation = self.count_generation.clone();
        let count_token = count_generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.latest_count.store(count_token, Ordering::SeqCst);
        let thread = self.qt_thread();

        crate::workers::recount_mailbox().submit(move || {
            let stop = || {
                generation.load(Ordering::SeqCst) != token
                    || count_generation.load(Ordering::SeqCst) != count_token
            };
            let started = Instant::now();
            let mut batch = Vec::new();
            for (path, row) in folders {
                if stop() {
                    return;
                }
                let count =
                    aperture_core::listing::item_count_bounded(&path, show_hidden, &stop, 1024);
                if count < 0 {
                    continue;
                }
                batch.push((path, row, count));
                if batch.len() >= 32 || started.elapsed() >= Duration::from_millis(40) {
                    let pending = std::mem::take(&mut batch);
                    let worker = thread.clone();
                    let listing_generation = generation.clone();
                    let counts = count_generation.clone();
                    if worker
                        .queue(move |mut object| {
                            if listing_generation.load(Ordering::SeqCst) != token
                                || counts.load(Ordering::SeqCst) != count_token
                            {
                                return;
                            }
                            let mut roles = QVector_i32::default();
                            roles.append(crate::app_model::ROLE_ITEM_COUNT);
                            for (path, row, count) in pending {
                                apply_count(&mut object, &path, row, count, &roles);
                            }
                        })
                        .is_err()
                    {
                        return;
                    }
                }
            }
            if !batch.is_empty() {
                // The final partial batch gets the same generation checks
                // as intermediate batches; without them a stale count can
                // land after navigation/reload (and is then never
                // recomputed, because recount only visits uncounted rows).
                let listing_generation = generation.clone();
                let counts = count_generation.clone();
                let _ = thread.queue(move |mut object| {
                    if listing_generation.load(Ordering::SeqCst) != token
                        || counts.load(Ordering::SeqCst) != count_token
                    {
                        return;
                    }
                    let mut roles = QVector_i32::default();
                    roles.append(crate::app_model::ROLE_ITEM_COUNT);
                    for (path, row, count) in batch {
                        apply_count(&mut object, &path, row, count, &roles);
                    }
                });
            }
        });
    }

    pub fn open_path(
        mut self: Pin<&mut Self>,
        path: QString,
        is_dir: bool,
        is_image: bool,
        is_archive: bool,
        is_executable: bool,
    ) {
        let text = path.to_string();
        if text.is_empty() {
            return;
        }
        if is_dir {
            self.as_mut().navigate(path);
        } else if is_image {
            self.as_mut().request_open_image(path);
        } else if is_archive {
            self.as_mut().request_open_archive(path);
        } else {
            let target = PathBuf::from(text);
            let lock_key = target.clone();
            if is_executable {
                self.as_mut().spawn_open_op(
                    move || aperture_core::ops::launch_executable_pid(&target).map(Some),
                    lock_key,
                );
                return;
            }
            self.as_mut().spawn_open_op(
                move || aperture_core::ops::open_external(&target).map(|()| None),
                lock_key,
            );
        }
    }

    pub fn set_filter(mut self: Pin<&mut Self>, text: QString) {
        self.as_mut().set_filter_text(text);
        let new_visible = {
            let mut rust = self.as_mut().rust_mut();
            rust.filter = rust.filter_text.to_string();
            rust.compute_visible()
        };
        unsafe {
            self.as_mut().begin_reset_model();
        }
        self.as_mut().rust_mut().visible = new_visible;
        unsafe {
            self.as_mut().end_reset_model();
        }
        let count = self.visible.len() as i32;
        self.as_mut().set_visible_count(count);
        let revision = self.data_revision.wrapping_add(1);
        self.as_mut().set_data_revision(revision);
    }

    pub fn toggle_hidden(self: Pin<&mut Self>) {
        let value = !self.show_hidden;
        self.apply_hidden(value);
    }

    pub fn apply_hidden(mut self: Pin<&mut Self>, value: bool) {
        self.as_mut().set_show_hidden(value);
        self.as_mut().rust_mut().options.show_hidden = value;
        update_settings(|settings| settings.show_hidden = value);
        self.as_mut().reload();
    }

    pub fn choose_view_mode(mut self: Pin<&mut Self>, value: i32) {
        let value = if value == 1 { 1 } else { 0 };
        self.as_mut().set_view_mode(value);
        update_settings(|settings| {
            settings.view_mode = if value == 1 {
                ViewMode::Icons
            } else {
                ViewMode::List
            };
        });
    }

    pub fn choose_icon_size(mut self: Pin<&mut Self>, value: i32) {
        let value = match value {
            64 => 64,
            128 => 128,
            _ => 96,
        };
        self.as_mut().set_icon_size(value);
        update_settings(|settings| settings.icon_size = value as u32);
    }

    pub fn set_sort(mut self: Pin<&mut Self>, key: i32, ascending: bool) {
        let sort = sort_key_from_index(key);
        // Publish the clamped index actually used, so the property,
        // options, and persisted settings cannot disagree.
        self.as_mut().set_sort_key(sort_key_index(sort));
        self.as_mut().set_sort_ascending(ascending);
        {
            let mut rust = self.as_mut().rust_mut();
            rust.options.sort = sort;
            rust.options.ascending = ascending;
        }
        update_settings(|settings| {
            settings.sort_key = sort;
            settings.sort_ascending = ascending;
        });
        self.as_mut().reload();
    }

    pub fn choose_theme_mode(mut self: Pin<&mut Self>, value: i32) {
        let value = value.clamp(0, 2);
        self.as_mut().set_theme_mode(value);
        update_settings(|settings| {
            settings.theme = match value {
                1 => ThemeMode::Dark,
                2 => ThemeMode::Light,
                _ => ThemeMode::System,
            };
        });
    }

    pub fn toggle_sidebar(mut self: Pin<&mut Self>) {
        let value = !self.sidebar_visible;
        self.as_mut().set_sidebar_visible(value);
        update_settings(|settings| settings.sidebar_visible = value);
    }

    pub fn set_selection_paths(mut self: Pin<&mut Self>, paths: &QStringList) {
        let paths = to_paths(paths);
        let revision = self.data_revision.wrapping_add(1);
        {
            let mut rust = self.as_mut().rust_mut();
            rust.selection_paths = paths.into_iter().collect();
        }
        self.as_mut().set_data_revision(revision);
    }

    pub fn cell_data(&self, index: i32, field: QString) -> QString {
        let Some(row_index) = self.visible.get(index as usize) else {
            return QString::default();
        };
        let Some(entry) = self.entries.get(*row_index) else {
            return QString::default();
        };
        let value = match field.to_string().as_str() {
            "name" => entry.name(&self.names).into_owned(),
            "path" => self.entry_path(entry).to_string_lossy().into_owned(),
            "isDir" => entry.is_dir().to_string(),
            "isArchive" => (entry.kind == aperture_core::entry::FileKind::Archive).to_string(),
            "isImage" => (entry.kind == aperture_core::entry::FileKind::Image).to_string(),
            "isDesktop" => (entry.kind == aperture_core::entry::FileKind::Desktop).to_string(),
            "isExecutable" => {
                (entry.kind == aperture_core::entry::FileKind::Executable).to_string()
            }
            "selected" => self
                .selection_paths
                .contains(&self.entry_path(entry))
                .to_string(),
            "sizeLabel" => {
                if entry.is_dir() {
                    String::new()
                } else {
                    aperture_core::entry::human_size(entry.size)
                }
            }
            "modified" => aperture_core::entry::format_modified(entry.modified()),
            "kindLabel" => entry.description().to_string(),
            "itemCount" => entry
                .item_count()
                .map(|count| format!("{count} items"))
                .unwrap_or_default(),
            "iconName" => entry.icon().to_string(),
            _ => String::new(),
        };
        QString::from(&value)
    }

    pub fn row_path(&self, row: i32) -> QString {
        self.entry_at(row)
            .map(|entry| QString::from(self.entry_path(entry).to_string_lossy().as_ref()))
            .unwrap_or_default()
    }

    pub fn row_is_dir(&self, row: i32) -> bool {
        self.entry_at(row).is_some_and(|entry| entry.is_dir())
    }

    pub fn row_is_image(&self, row: i32) -> bool {
        self.entry_at(row)
            .is_some_and(|entry| entry.kind == aperture_core::entry::FileKind::Image)
    }

    pub fn row_is_archive(&self, row: i32) -> bool {
        self.entry_at(row)
            .is_some_and(|entry| entry.kind == aperture_core::entry::FileKind::Archive)
    }

    pub fn row_is_executable(&self, row: i32) -> bool {
        self.entry_at(row)
            .is_some_and(|entry| entry.kind == aperture_core::entry::FileKind::Executable)
    }

    pub fn row_is_desktop(&self, row: i32) -> bool {
        self.entry_at(row)
            .is_some_and(|entry| entry.kind == aperture_core::entry::FileKind::Desktop)
    }

    pub fn open_row(mut self: Pin<&mut Self>, row: i32) {
        let Some(entry) = self.entry_at(row).copied() else {
            return;
        };
        let path = QString::from(self.entry_path(&entry).to_string_lossy().as_ref());
        let is_image = entry.kind == aperture_core::entry::FileKind::Image;
        let is_archive = entry.kind == aperture_core::entry::FileKind::Archive;
        let is_executable = entry.kind == aperture_core::entry::FileKind::Executable;
        self.as_mut()
            .open_path(path, entry.is_dir(), is_image, is_archive, is_executable);
    }

    pub fn sort_by(mut self: Pin<&mut Self>, key: i32) {
        let ascending = if key == self.sort_key {
            !self.sort_ascending
        } else {
            true
        };
        self.as_mut().set_sort(key, ascending);
    }
}

fn apply_count(
    object: &mut Pin<&mut AppController>,
    path: &Path,
    row: usize,
    count: i32,
    roles: &QVector<i32>,
) {
    {
        let mut rust = object.as_mut().rust_mut();
        let Some(index) = rust.visible.get(row) else {
            return;
        };
        let index = *index;
        if rust.entry_path(&rust.entries[index]) != path
            || rust.entries[index].item_count() == Some(count)
        {
            return;
        }
        rust.entries[index].set_item_count(Some(count));
    }
    let revision = object.data_revision.wrapping_add(1);
    object.as_mut().set_data_revision(revision);
    let index = unsafe {
        object
            .as_ref()
            .model_index(row as i32, 0, &QModelIndex::default())
    };
    unsafe {
        object.as_mut().data_changed(&index, &index, roles);
    }
}
