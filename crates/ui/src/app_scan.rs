//! Worker-side directory scanning and generation cancellation.

use core::pin::Pin;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use aperture_core::ListingEntry;
use aperture_core::listing::DirectoryScanner;
use aperture_core::sort::sort_entries;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

use crate::app::qobject::AppController;
use crate::runtime;
use crate::shared::{display_path, update_settings};

impl AppController {
    pub fn start(self: Pin<&mut Self>) {
        let path = self.current.clone();
        self.start_load(path, false);
    }

    pub fn cancel_load(mut self: Pin<&mut Self>) {
        let old = self.visible.len() as i32;
        if old > 0 {
            unsafe {
                self.as_mut()
                    .begin_remove_rows(&cxx_qt_lib::QModelIndex::default(), 0, old - 1);
            }
        }
        {
            let mut rust = self.as_mut().rust_mut();
            rust.generation.fetch_add(1, Ordering::SeqCst);
            rust.watcher = None;
            // Do not leave the previous directory's rows displayed under
            // the new path: path/breadcrumbs and rows must agree.
            rust.entries.clear();
            rust.visible.clear();
            rust.selection_paths.clear();
        }
        if old > 0 {
            unsafe {
                self.as_mut().end_remove_rows();
            }
        }
        self.as_mut().set_visible_count(0);
        self.as_mut().set_loading(false);
        self.as_mut()
            .set_summary(QString::from("Loading cancelled"));
    }

    pub(crate) fn start_load(mut self: Pin<&mut Self>, path: PathBuf, push_history: bool) {
        let thread = self.as_ref().qt_thread();
        let generation = self.generation.clone();

        let (token, options, can_back, can_forward, can_up, filter_cleared) = {
            let mut rust = self.as_mut().rust_mut();
            let changed = rust.current != path;
            if push_history && changed {
                let current = rust.current.clone();
                rust.back.push(current);
                rust.forward.clear();
            }
            rust.current = path.clone();
            // A filter typed in the location editor belongs to the folder
            // it was typed in. Keeping it across navigation hid items in
            // the new folder with no visible indication (the old filter
            // field showed its text; the editor does not when closed).
            let filter_cleared = changed && !rust.filter.is_empty();
            if filter_cleared {
                rust.filter.clear();
            }
            let token = rust.generation.fetch_add(1, Ordering::SeqCst) + 1;
            let options = rust.options.clone();
            let can_back = !rust.back.is_empty();
            let can_forward = !rust.forward.is_empty();
            let can_up = path.parent().is_some();
            (
                token,
                options,
                can_back,
                can_forward,
                can_up,
                filter_cleared,
            )
        };
        if filter_cleared {
            self.as_mut().set_filter_text(QString::default());
        }

        // Watch only the current directory. Watcher registration is a
        // filesystem syscall on the navigated path (it can stall on a
        // dead mount), so it must not run on the Qt thread before the
        // loading state below is even published: create it on a worker,
        // retry briefly while this navigation is still current (the
        // folder may be created externally moments later), and install
        // it only if no newer navigation superseded this one.
        {
            let watch_thread = thread.clone();
            let watch_generation = generation.clone();
            let watch_path = path.clone();
            std::thread::spawn(move || {
                let mut watcher = None;
                for _attempt in 0..80 {
                    if watch_generation.load(Ordering::SeqCst) != token {
                        return;
                    }
                    let callback_thread = watch_thread.clone();
                    let callback_generation = watch_generation.clone();
                    match aperture_core::watch::FolderWatcher::start(&watch_path, move |batch| {
                        let worker = callback_thread.clone();
                        let watched = callback_generation.clone();
                        let _ = worker.queue(move |mut object| {
                            if watched.load(Ordering::SeqCst) != token {
                                return;
                            }
                            object.as_mut().apply_watch_batch(batch);
                        });
                    }) {
                        Ok(started) => {
                            watcher = Some(started);
                            break;
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(25)),
                    }
                }
                if let Some(started) = watcher {
                    let _ = watch_thread.queue(move |mut object| {
                        if watch_generation.load(Ordering::SeqCst) != token {
                            return; // superseded; dropping stops it
                        }
                        object.as_mut().rust_mut().watcher = Some(started);
                    });
                }
            });
        }

        // Keep the current rows until the first batch of the new directory
        // arrives. `apply_batch` removes them in one go, so the view does not
        // flash empty when navigation starts.

        let home = runtime::system().home_dir.clone();
        self.as_mut()
            .set_path(QString::from(path.to_string_lossy().as_ref()));
        self.as_mut()
            .set_display_path(QString::from(display_path(&path, &home)));
        self.as_mut().set_loading(true);
        self.as_mut().set_error(QString::default());
        self.as_mut().set_summary(QString::default());
        self.as_mut().set_hidden_count(0);
        self.as_mut().set_visible_count(0);
        self.as_mut().set_can_go_back(can_back);
        self.as_mut().set_can_go_forward(can_forward);
        self.as_mut().set_can_go_up(can_up);
        self.as_mut()
            .set_is_trash(aperture_core::places::is_trash_files_dir(&path));
        update_settings(|settings| settings.last_path = Some(path.clone()));

        // Folio-style snapshot: show the remembered listing immediately, then
        // revalidate it in the background. A re-read that finds the same
        // contents leaves the model untouched, so navigation never blinks.
        let key = aperture_core::listing::listing_key(&path, &options);
        let cached = aperture_core::listing::recent_listings()
            .lock()
            .ok()
            .and_then(|cache| cache.get(&key).cloned());
        if let Some(listing) = &cached {
            self.as_mut().apply_batch(
                listing.entries.clone(),
                listing.names.clone(),
                crate::app_model::BatchCounts {
                    hidden: listing.hidden_count,
                    total: listing.total_size,
                    errors: 0,
                    fingerprint: listing.fingerprint,
                    presorted: true,
                },
                true,
                options.sort,
                options.ascending,
            );
            self.as_mut().rust_mut().cache_applied = true;
            self.as_mut().set_loading(true);
        }

        let sort = options.sort;
        let ascending = options.ascending;
        // Only the fingerprint crosses into the worker: the revalidation
        // compares cumulative batch fingerprints, so neither the cached
        // entries nor a second clone of every scanned entry is needed.
        let cached_fingerprint = cached.as_ref().map(|listing| listing.fingerprint);
        let panic_thread = thread.clone();
        let panic_generation = generation.clone();
        std::thread::spawn(move || {
            // Contain any worker panic so it cannot strand the loading
            // state forever without its queued completion.
            let scan_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut scanner = match DirectoryScanner::open(&path, &options) {
                    Ok(scanner) => scanner,
                    Err(error) => {
                        let message = error.to_string();
                        let _ = thread.queue(move |mut object| {
                            if generation.load(Ordering::SeqCst) != token {
                                return;
                            }
                            object.as_mut().set_loading(false);
                            object.as_mut().set_error(QString::from(&message));
                        });
                        return;
                    }
                };

                let started = Instant::now();
                let mut pending_entries: Vec<ListingEntry> = Vec::new();
                let mut pending_names: Vec<u8> = Vec::new();
                let mut flushed = false;

                loop {
                    if generation.load(Ordering::SeqCst) != token {
                        return;
                    }
                    let batch = scanner.next_batch(128);
                    let fingerprint = batch.fingerprint;

                    if !flushed {
                        let base = pending_names.len() as u32;
                        for mut entry in batch.entries {
                            entry.name_start += base;
                            pending_entries.push(entry);
                        }
                        pending_names.extend(batch.names);
                        // Buffer until the scan completes so typical local
                        // folders (e.g. /bin, a few thousand entries in
                        // ~10 ms) paint once, already sorted, instead of
                        // flashing arrival order and re-sorting at the end
                        // (folders visibly jumping to the top). Slow scans
                        // still flush after 120 ms and stream from there;
                        // the entry cap is only a memory safety bound.
                        let ready = batch.done
                            || pending_entries.len() >= 100_000
                            || started.elapsed() >= Duration::from_millis(120);
                        if !ready {
                            continue;
                        }
                        if batch.done {
                            sort_entries(&mut pending_entries, &pending_names, sort, ascending);
                        }
                        let entries = std::mem::take(&mut pending_entries);
                        let names = std::mem::take(&mut pending_names);
                        let hidden = batch.hidden_count;
                        let total = batch.total_size;
                        let errors = batch.errors;
                        let done = batch.done;
                        if done && cached_fingerprint == Some(fingerprint) {
                            let worker = thread.clone();
                            let stale = generation.clone();
                            let _ = worker.queue(move |mut object| {
                                if stale.load(Ordering::SeqCst) != token {
                                    return;
                                }
                                object.as_mut().set_hidden_count(hidden as i32);
                                object.as_mut().set_loading(false);
                            });
                            return;
                        }
                        let worker = thread.clone();
                        let stale = generation.clone();
                        if worker
                            .queue(move |mut object| {
                                if stale.load(Ordering::SeqCst) != token {
                                    return;
                                }
                                object.as_mut().apply_batch(
                                    entries,
                                    names,
                                    crate::app_model::BatchCounts {
                                        hidden,
                                        total,
                                        errors,
                                        fingerprint,
                                        presorted: done,
                                    },
                                    done,
                                    sort,
                                    ascending,
                                );
                            })
                            .is_err()
                        {
                            return;
                        }
                        flushed = true;
                        if done {
                            return;
                        }
                    } else {
                        // No fingerprint skip here: fresh batches have
                        // already replaced the cached snapshot, so the
                        // final batch (and the closing sort) must apply
                        // even when the contents turn out identical.
                        let entries = batch.entries;
                        let names = batch.names;
                        let hidden = batch.hidden_count;
                        let total = batch.total_size;
                        let errors = batch.errors;
                        let done = batch.done;
                        let worker = thread.clone();
                        let stale = generation.clone();
                        if worker
                            .queue(move |mut object| {
                                if stale.load(Ordering::SeqCst) != token {
                                    return;
                                }
                                object.as_mut().apply_batch(
                                    entries,
                                    names,
                                    crate::app_model::BatchCounts {
                                        hidden,
                                        total,
                                        errors,
                                        fingerprint,
                                        presorted: false,
                                    },
                                    done,
                                    sort,
                                    ascending,
                                );
                            })
                            .is_err()
                        {
                            return;
                        }
                        if done {
                            return;
                        }
                    }
                }
            }));
            if scan_result.is_err() && panic_generation.load(Ordering::SeqCst) == token {
                let _ = panic_thread.queue(move |mut object| {
                    object.as_mut().set_loading(false);
                    object
                        .as_mut()
                        .set_error(QString::from("The folder could not be read"));
                });
            }
        });
    }
}
