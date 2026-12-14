//! Applying archive worker results on the Qt thread.

use core::pin::Pin;

use aperture_core::archive::{ArchiveInfo, ArchiveListing};
use aperture_core::error::ArchiveError;
use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;

use crate::archive_model::{archive_display, qobject::ArchiveModel};

impl ArchiveModel {
    pub(crate) fn handle_list(mut self: Pin<&mut Self>, result: Result<ArchiveInfo, ArchiveError>) {
        match result {
            Ok(info) => self.as_mut().apply_info(info),
            Err(error @ (ArchiveError::PasswordRequired | ArchiveError::WrongPassword)) => {
                self.as_mut().set_loading(false);
                self.as_mut().set_needs_password(true);
                self.as_mut().set_error(QString::from(error.to_string()));
            }
            Err(error) => {
                self.as_mut().set_loading(false);
                self.as_mut().set_error(QString::from(error.to_string()));
            }
        }
    }

    pub(crate) fn apply_info(mut self: Pin<&mut Self>, info: ArchiveInfo) {
        let listing = info.browse("");
        let archive = info.path.display().to_string();
        let display = archive_display(&archive, "");
        let format = info.format_label.clone();
        let summary = info.summary();
        let unsafe_count = info.unsafe_entries().len() as i32;
        let count = listing.entries.len() as i32;

        unsafe {
            self.as_mut().begin_reset_model();
        }
        {
            let mut rust = self.as_mut().rust_mut();
            rust.info = Some(info);
            rust.listing = listing;
        }
        unsafe {
            self.as_mut().end_reset_model();
        }
        self.as_mut().set_archive_path(QString::from(&archive));
        self.as_mut().set_archive_name(QString::from(
            std::path::Path::new(&archive)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| archive.clone()),
        ));
        self.as_mut().set_current_path(QString::default());
        self.as_mut().set_display_path(QString::from(&display));
        self.as_mut().set_format_label(QString::from(format));
        self.as_mut().set_summary(QString::from(&summary));
        self.as_mut().set_unsafe_count(unsafe_count);
        self.as_mut().set_loading(false);
        self.as_mut().set_error(QString::default());
        self.as_mut().set_needs_password(false);
        self.as_mut().set_can_go_up(false);
        self.as_mut().set_count(count);
    }

    pub(crate) fn apply_listing(mut self: Pin<&mut Self>, listing: ArchiveListing) {
        let current = listing.path.clone();
        let archive = self.archive_path.to_string();
        let display = archive_display(&archive, &current);
        let summary = listing.summary();
        let can_go_up = !current.is_empty();
        let count = listing.entries.len() as i32;

        unsafe {
            self.as_mut().begin_reset_model();
        }
        self.as_mut().rust_mut().listing = listing;
        unsafe {
            self.as_mut().end_reset_model();
        }
        self.as_mut().set_current_path(QString::from(&current));
        self.as_mut().set_display_path(QString::from(&display));
        self.as_mut().set_summary(QString::from(&summary));
        self.as_mut().set_can_go_up(can_go_up);
        self.as_mut().set_count(count);
    }
}
