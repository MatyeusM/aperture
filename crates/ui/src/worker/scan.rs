//! Streaming directory scans: batches as the OS returns them, then
//! one sorted final listing, generation-tagged.

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use aperture_core::ListingEntry;
use aperture_core::listing::{DirectoryListing, DirectoryScanner, ListingOptions};

use super::ScanEvent;

pub fn spawn_scan(
    tx: Sender<ScanEvent>,
    generation: u64,
    path: PathBuf,
    options: ListingOptions,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    allow_file: bool,
    stream: bool,
) {
    std::thread::spawn(move || {
        if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        if allow_file
            && let Ok(metadata) = std::fs::metadata(&path)
            && !metadata.is_dir()
        {
            let event = match aperture_core::entry::FileEntry::from_path(&path) {
                Some(entry) => ScanEvent::File {
                    generation,
                    path,
                    kind: entry.kind,
                },
                None => ScanEvent::Error {
                    generation,
                    message: format!("Could not open {}", path.display()),
                },
            };
            let _ = tx.send(event);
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
        while !cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            let batch = scanner.next_batch(256);
            let done = batch.done;
            let aperture_core::listing::ListingBatch {
                entries: batch_entries,
                names: batch_names,
                hidden_count,
                total_size,
                fingerprint,
                errors,
                ..
            } = batch;
            // Accumulate for the final sorted listing.
            let base = names.len() as u32;
            for entry in &batch_entries {
                let mut copied = *entry;
                copied.name_start += base;
                entries.push(copied);
            }
            names.extend_from_slice(&batch_names);
            if stream
                && tx
                    .send(ScanEvent::Batch {
                        generation,
                        entries: batch_entries,
                        names: batch_names,
                        hidden_count,
                        total_size,
                        done,
                    })
                    .is_err()
            {
                return;
            }
            if done && !cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                aperture_core::sort::sort_entries(
                    &mut entries,
                    &names,
                    options.sort,
                    options.ascending,
                );
                let _ = tx.send(ScanEvent::Final {
                    generation,
                    errors,
                    listing: DirectoryListing {
                        path: path.clone(),
                        entries,
                        names,
                        hidden_count,
                        total_size,
                        fingerprint,
                    },
                });

                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restored_file_is_never_an_open_request() {
        let file = tempfile::NamedTempFile::new().unwrap();
        for explicit in [false, true] {
            let (tx, rx) = std::sync::mpsc::channel();
            spawn_scan(
                tx,
                8,
                file.path().into(),
                Default::default(),
                Default::default(),
                explicit,
                true,
            );
            match rx.recv().unwrap() {
                ScanEvent::File { generation: 8, .. } => assert!(explicit),
                ScanEvent::Error { generation: 8, .. } => assert!(!explicit),
                other => panic!("{other:?}"),
            }
        }
    }
    #[test]
    fn abandoned_scans_do_not_stream_or_sort() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        spawn_scan(
            tx,
            1,
            dir.path().into(),
            Default::default(),
            std::sync::Arc::new(true.into()),
            true,
            true,
        );
        assert!(rx.recv().is_err());
    }
}
