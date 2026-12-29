//! Count once, then probe only on-screen directories. A directory's
//! mtime changes when children appear or disappear, not on file writes.
use super::TaskEvent;
use crate::state::Listing;
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Sender, SyncSender},
};
use std::time::{Duration, Instant, SystemTime};

struct Folder {
    index: usize,
    path: PathBuf,
    modified: Option<SystemTime>,
}

#[derive(Default)]
pub(crate) struct CountMonitor {
    probes: Vec<SyncSender<Vec<Folder>>>,
    last: Option<Instant>,
}

impl CountMonitor {
    pub(crate) fn due(&self) -> bool {
        !self.probes.is_empty()
            && self
                .last
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
    }

    pub(crate) fn poll(&mut self, listing: &Listing, visible: impl Iterator<Item = usize>) {
        self.last = Some(Instant::now());
        let mut batches: Vec<Vec<_>> = self.probes.iter().map(|_| Vec::new()).collect();
        for index in visible {
            let entry = &listing.entries[index];
            if entry.is_dir() {
                batches[index % self.probes.len()].push(Folder {
                    index,
                    path: listing.path_at(index),
                    modified: entry.modified(),
                });
            }
        }
        for (probe, batch) in self.probes.iter().zip(batches) {
            if !batch.is_empty() {
                let _ = probe.try_send(batch);
            }
        }
    }
}

pub(crate) fn watch_counts(
    tx: Sender<TaskEvent>,
    generation: u64,
    listing: &Listing,
    recount: Vec<usize>,
    show_hidden: bool,
    cancelled: Arc<AtomicBool>,
) -> CountMonitor {
    // Folder indices remain stable until a new full scan. Incremental
    // file writes can only reorder the file suffix.
    let dirs = listing.entries.partition_point(|entry| entry.is_dir());
    // Keep an index on the same worker for both the initial count
    // and later checks so older results cannot overtake newer ones.
    let mut batches: Vec<Vec<_>> = (0..dirs.min(4)).map(|_| Vec::new()).collect();
    let workers = batches.len();
    for index in recount {
        batches[index % workers].push((index, listing.path_at(index)));
    }
    let mut monitor = CountMonitor::default();
    for initial in batches {
        let (send, recv) = mpsc::sync_channel::<Vec<Folder>>(1);
        monitor.probes.push(send);
        let (tx, cancelled) = (tx.clone(), cancelled.clone());
        std::thread::spawn(move || {
            let stop = || cancelled.load(Ordering::Relaxed);
            let count = |path: &std::path::Path| {
                aperture_core::listing::item_count_bounded(path, show_hidden, &stop, 4096)
            };
            let report = |counts| {
                tx.send(TaskEvent::ItemCounts { generation, counts })
                    .is_ok()
            };
            let mut counts = Vec::new();
            for (index, path) in initial {
                if stop() {
                    return;
                }
                let n = count(&path);
                if n != -1 {
                    counts.push((index, n));
                    if counts.len() == 32 && !report(std::mem::take(&mut counts)) {
                        return;
                    }
                }
            }
            if stop() || (!counts.is_empty() && !report(counts)) {
                return;
            }
            // Keep only stamps that diverge from the original scan.
            let mut observed = std::collections::HashMap::new();
            for batch in recv {
                for folder in batch {
                    if stop() {
                        return;
                    }
                    let Ok(modified) = std::fs::metadata(&folder.path).and_then(|m| m.modified())
                    else {
                        continue;
                    };
                    let previous = observed.get(&folder.index).copied().or(folder.modified);
                    if previous == Some(modified) {
                        continue;
                    }
                    let n = count(&folder.path);
                    if n != -1 {
                        observed.insert(folder.index, modified);
                        if !report(vec![(folder.index, n)]) {
                            return;
                        }
                    }
                }
            }
        });
    }
    monitor
}
