//! Streaming directory scans: batches as the OS returns them, then
//! one sorted final listing, generation-tagged.

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use aperture_core::ListingEntry;
use aperture_core::listing::{DirectoryListing, DirectoryScanner, ListingOptions};

use super::ScanEvent;

pub fn spawn_scan(tx: Sender<ScanEvent>, generation: u64, path: PathBuf, options: ListingOptions) {
    std::thread::spawn(move || {
        if let Ok(metadata) = std::fs::metadata(&path)
            && !metadata.is_dir()
        {
            let _ = tx.send(ScanEvent::File { generation, path });
            return;
        }
        let mut scanner = match DirectoryScanner::open(&path, &options) {
            Ok(scanner) => scanner,
            Err(error) => {
                let _ = tx.send(ScanEvent::Error {
                    generation,
                    message: error.to_string(),
                });
                return;
            }
        };
        let mut entries: Vec<ListingEntry> = Vec::new();
        let mut names: Vec<u8> = Vec::new();
        loop {
            let batch = scanner.next_batch(256);
            let done = batch.done;
            let BatchClone {
                entries: batch_entries,
                names: batch_names,
                hidden_count,
                total_size,
                fingerprint,
                errors,
            } = BatchClone::from(batch);
            // Accumulate for the final sorted listing.
            let base = names.len() as u32;
            for entry in &batch_entries {
                let mut copied = *entry;
                copied.name_start += base;
                entries.push(copied);
            }
            names.extend_from_slice(&batch_names);
            send_batch(
                &tx,
                ScanEvent::Batch {
                    generation,
                    entries: batch_entries,
                    names: batch_names,
                    hidden_count,
                    total_size,
                    done,
                },
            );
            if done {
                aperture_core::sort::sort_entries(
                    &mut entries,
                    &names,
                    options.sort,
                    options.ascending,
                );
                let _ = tx.send(ScanEvent::Final {
                    generation,
                    listing: DirectoryListing {
                        path: path.clone(),
                        entries,
                        names,
                        hidden_count,
                        total_size,
                        fingerprint,
                    },
                });
                let _ = errors;
                return;
            }
        }
    });
}

fn send_batch(tx: &Sender<ScanEvent>, event: ScanEvent) {
    let _ = tx.send(event);
}

/// Local copy of a batch's fields so the accumulator and the UI each
/// get their own `names` arena without cloning twice.
struct BatchClone {
    entries: Vec<ListingEntry>,
    names: Vec<u8>,
    hidden_count: usize,
    total_size: u64,
    fingerprint: aperture_core::listing::ListingFingerprint,
    errors: usize,
}

impl From<aperture_core::listing::ListingBatch> for BatchClone {
    fn from(batch: aperture_core::listing::ListingBatch) -> Self {
        Self {
            entries: batch.entries,
            names: batch.names,
            hidden_count: batch.hidden_count,
            total_size: batch.total_size,
            fingerprint: batch.fingerprint,
            errors: batch.errors,
        }
    }
}
