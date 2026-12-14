//! Extraction actions for an archive tab.

use core::pin::Pin;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Instant;

use cxx_qt::Threading;

use crate::archive_model::qobject::ArchiveModel;

impl ArchiveModel {
    pub fn note_message(
        mut self: Pin<&mut Self>,
        message: cxx_qt_lib::QString,
        kind: cxx_qt_lib::QString,
    ) {
        self.as_mut()
            .note_extract(message.to_string(), &kind.to_string());
    }

    pub fn open_entry(mut self: Pin<&mut Self>, path: cxx_qt_lib::QString) {
        let entry_path = path.to_string();
        if entry_path.is_empty() {
            return;
        }
        let entry = self
            .listing
            .entries
            .iter()
            .find(|entry| entry.path == entry_path)
            .cloned();
        let Some(entry) = entry else {
            self.as_mut()
                .note_extract(format!("Entry not found: {entry_path}"), "error");
            return;
        };
        if entry.is_dir {
            self.as_mut().enter(path);
            return;
        }
        if !entry.safe {
            self.as_mut()
                .note_extract("Unsafe path inside archive".into(), "error");
            return;
        }

        let extension = std::path::Path::new(&entry.path)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_archive = aperture_core::archive::is_archive(std::path::Path::new(&entry.path));
        let is_image = aperture_core::entry::is_image_extension(&extension);

        let archive = PathBuf::from(self.archive_path.to_string());
        let password = self.password.clone();
        let generation = self.generation.clone();
        let token = generation.load(Ordering::SeqCst);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let started = Instant::now();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::archive_client::extract_temporary(&archive, &entry_path, password.as_deref())
            }))
            .unwrap_or_else(|_| {
                Err(aperture_core::error::ArchiveError::Corrupt(
                    "extraction failed unexpectedly".into(),
                ))
            });
            let note = match &result {
                Ok(extracted) => format!("Extracted {}", extracted.display()),
                Err(error) => format!("Extract failed: {error}"),
            };
            crate::shared::notify_if_long(started, &note);
            let _ = thread.queue(move |mut object| {
                if generation.load(Ordering::SeqCst) != token {
                    return; // user moved to another archive meanwhile
                }
                match result {
                    Ok(extracted) => {
                        let path = cxx_qt_lib::QString::from(extracted.to_string_lossy().as_ref());
                        if is_archive {
                            object.as_mut().request_open_archive(path);
                        } else if is_image {
                            object.as_mut().request_open_image(path);
                        } else {
                            object.as_mut().request_open_file(path);
                        }
                    }
                    Err(error) => object.as_mut().note_extract(error.to_string(), "error"),
                }
            });
        });
    }

    pub fn extract_entries_to(
        self: Pin<&mut Self>,
        archive: cxx_qt_lib::QString,
        entries: &cxx_qt_lib::QStringList,
        destination: cxx_qt_lib::QString,
    ) {
        let archive = PathBuf::from(archive.to_string());
        let destination = PathBuf::from(destination.to_string());
        let entries: Vec<String> = entries.iter().map(|entry| entry.to_string()).collect();
        if archive.as_os_str().is_empty()
            || destination.as_os_str().is_empty()
            || entries.is_empty()
        {
            return;
        }
        let password = self.password.clone();
        let generation = self.generation.clone();
        let token = generation.load(Ordering::SeqCst);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let started = Instant::now();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::archive_client::extract_entries_to(
                    &archive,
                    &entries,
                    &destination,
                    password.as_deref(),
                )
            }))
            .unwrap_or_else(|_| {
                Err(aperture_core::error::ArchiveError::Corrupt(
                    "extraction failed unexpectedly".into(),
                ))
            });
            let note = match &result {
                Ok(paths) => format!(
                    "Extracted {} item(s) to {}",
                    paths.len(),
                    destination.display()
                ),
                Err(error) => format!("Extract failed: {error}"),
            };
            crate::shared::notify_if_long(started, &note);
            let _ = thread.queue(move |mut object| {
                if generation.load(Ordering::SeqCst) != token {
                    return;
                }
                match result {
                    Ok(paths) => object.as_mut().note_extract(
                        format!(
                            "Extracted {} item(s) to {}",
                            paths.len(),
                            destination.display()
                        ),
                        "info",
                    ),
                    Err(error) => object.as_mut().note_extract(error.to_string(), "error"),
                }
            });
        });
    }

    pub fn extract_all(self: Pin<&mut Self>) {
        let path = PathBuf::from(self.archive_path.to_string());
        self.extract_archive(path, false);
    }

    /// Extract a browser row beside the archive (see
    /// `archive::extraction_destination_from_entries` for the single-root rule).
    pub fn extract_here(self: Pin<&mut Self>, path: cxx_qt_lib::QString) {
        self.extract_archive(PathBuf::from(path.to_string()), true);
    }

    fn extract_archive(mut self: Pin<&mut Self>, path: PathBuf, browser_feedback: bool) {
        if path.as_os_str().is_empty() || self.extracting {
            return; // single-flight: UI state alone is not a guard
        }
        let password = self.password.clone();
        let generation = self.generation.clone();
        let token = generation.load(Ordering::SeqCst);
        self.as_mut().set_extracting(true);
        self.as_mut().set_message(cxx_qt_lib::QString::default());
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let started = Instant::now();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let destination = match crate::archive_client::list(&path, password.as_deref()) {
                    Ok(info) => aperture_core::archive::extraction_destination_from_entries(
                        &path,
                        &info.entries,
                    ),
                    Err(_) => aperture_core::ops::default_extract_dir(&path),
                };
                crate::archive_client::extract(&path, &destination, password.as_deref())
                    .map(|report| (destination, report))
            }))
            .unwrap_or_else(|_| {
                Err(aperture_core::error::ArchiveError::Corrupt(
                    "extraction failed unexpectedly".into(),
                ))
            });
            let note = match &result {
                Ok((destination, report)) => {
                    format!("{} → {}", report.summary(), destination.display())
                }
                Err(error) => format!("Extract failed: {error}"),
            };
            crate::shared::notify_if_long(started, &note);
            let _ = thread.queue(move |mut object| {
                if generation.load(Ordering::SeqCst) != token {
                    return; // stale: extraction state belongs to current archive
                }
                match result {
                    Ok((destination, report)) => {
                        object.as_mut().set_extracting(false);
                        let message = format!("{} → {}", report.summary(), destination.display());
                        object.as_mut().note_extract(message.clone(), "info");
                        if browser_feedback {
                            object.as_mut().extract_here_finished(
                                cxx_qt_lib::QString::from(message.clone()),
                                cxx_qt_lib::QString::from("info"),
                            );
                        }
                    }
                    Err(error) => {
                        object.as_mut().set_extracting(false);
                        object.as_mut().note_extract(error.to_string(), "error");
                        if browser_feedback {
                            object.as_mut().extract_here_finished(
                                cxx_qt_lib::QString::from(error.to_string()),
                                cxx_qt_lib::QString::from("error"),
                            );
                        }
                    }
                }
            });
        });
    }
}
