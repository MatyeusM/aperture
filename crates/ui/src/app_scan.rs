//! Worker-side directory scanning and generation cancellation.

use core::pin::Pin;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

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
        {
            let mut rust = self.as_mut().rust_mut();
            rust.generation.fetch_add(1, Ordering::SeqCst);
            rust.watcher = None;
        }
        self.as_mut().set_loading(false);
        self.as_mut()
            .set_summary(QString::from("Loading cancelled"));
    }

    pub(crate) fn start_load(mut self: Pin<&mut Self>, path: PathBuf, push_history: bool) {
        let thread = self.as_ref().qt_thread();
        let generation = self.generation.clone();

        let (token, options, can_back, can_forward, can_up) = {
            let mut rust = self.as_mut().rust_mut();
            if push_history && rust.current != path {
                let current = rust.current.clone();
                rust.back.push(current);
                rust.forward.clear();
            }
            rust.current = path.clone();
            let token = rust.generation.fetch_add(1, Ordering::SeqCst) + 1;
            let options = rust.options.clone();
            let can_back = !rust.back.is_empty();
            let can_forward = !rust.forward.is_empty();
            let can_up = path.parent().is_some();
            (token, options, can_back, can_forward, can_up)
        };

        // Watch only the current directory. A new navigation replaces the old
        // watcher; stale events are discarded by the generation check.
        let watch_thread = thread.clone();
        let watch_generation = generation.clone();
        let watcher = aperture_core::watch::FolderWatcher::start(&path, move || {
            let worker = watch_thread.clone();
            let watched = watch_generation.clone();
            let _ = worker.queue(move |mut object| {
                if watched.load(Ordering::SeqCst) != token {
                    return;
                }
                object.as_mut().quiet_reload();
            });
        })
        .ok();
        self.as_mut().rust_mut().watcher = watcher;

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
        let cached = {
            let this = self.as_ref();
            let rust = this.rust();
            rust.listing_cache
                .as_ref()
                .filter(|(cached_options, listing)| {
                    listing.path == path
                        && cached_options.show_hidden == options.show_hidden
                        && cached_options.hide_desktop == options.hide_desktop
                        && cached_options.sort == options.sort
                        && cached_options.ascending == options.ascending
                })
                .map(|(_, listing)| listing.clone())
        };
        if let Some(listing) = &cached {
            self.as_mut().apply_batch(
                listing.entries.clone(),
                listing.hidden_count,
                listing.total_size,
                true,
                options.sort,
                options.ascending,
            );
            self.as_mut().set_loading(true);
        }

        let sort = options.sort;
        let ascending = options.ascending;
        let cached_entries = cached.as_ref().map(|listing| listing.entries.clone());
        std::thread::spawn(move || {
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
            let mut pending = Vec::new();
            let mut all_entries = Vec::new();
            let mut flushed = false;

            loop {
                if generation.load(Ordering::SeqCst) != token {
                    return;
                }
                let batch = scanner.next_batch(128);
                all_entries.extend(batch.entries.iter().cloned());

                if !flushed {
                    pending.extend(batch.entries);
                    // Cap the initial buffer so a large, fast directory still
                    // streams in chunks instead of one huge model insertion.
                    let ready = batch.done
                        || pending.len() >= 256
                        || started.elapsed() >= Duration::from_millis(120);
                    if !ready {
                        continue;
                    }
                    if batch.done {
                        sort_entries(&mut pending, sort, ascending);
                    }
                    let entries = std::mem::take(&mut pending);
                    let hidden = batch.hidden_count;
                    let total = batch.total_size;
                    let done = batch.done;
                    if done
                        && cached_entries.as_ref().is_some_and(|cached| {
                            aperture_core::listing::same_listing(cached, &all_entries)
                        })
                    {
                        let worker = thread.clone();
                        let stale = generation.clone();
                        let _ = worker.queue(move |mut object| {
                            if stale.load(Ordering::SeqCst) != token {
                                return;
                            }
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
                            object
                                .as_mut()
                                .apply_batch(entries, hidden, total, done, sort, ascending);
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
                    let entries = batch.entries;
                    let hidden = batch.hidden_count;
                    let total = batch.total_size;
                    let done = batch.done;
                    if done
                        && cached_entries.as_ref().is_some_and(|cached| {
                            aperture_core::listing::same_listing(cached, &all_entries)
                        })
                    {
                        let worker = thread.clone();
                        let stale = generation.clone();
                        let _ = worker.queue(move |mut object| {
                            if stale.load(Ordering::SeqCst) != token {
                                return;
                            }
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
                            object
                                .as_mut()
                                .apply_batch(entries, hidden, total, done, sort, ascending);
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
        });
    }
}
