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
            let rust = self.as_mut().rust_mut();
            rust.generation.fetch_add(1, Ordering::SeqCst);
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

        unsafe {
            self.as_mut().begin_reset_model();
        }
        {
            let mut rust = self.as_mut().rust_mut();
            rust.entries.clear();
            rust.visible.clear();
            rust.hidden_count = 0;
        }
        unsafe {
            self.as_mut().end_reset_model();
        }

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
        update_settings(|settings| settings.last_path = Some(path.clone()));

        let sort = options.sort;
        let ascending = options.ascending;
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
            let mut flushed = false;

            loop {
                if generation.load(Ordering::SeqCst) != token {
                    return;
                }
                let batch = scanner.next_batch(128);

                if !flushed {
                    pending.extend(batch.entries);
                    let ready = batch.done || started.elapsed() >= Duration::from_millis(120);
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
