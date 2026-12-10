//! Archive tab model: listing, internal folder navigation, and extraction.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qbytearray.h");
        type QByteArray = cxx_qt_lib::QByteArray;

        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;

        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;

        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;

        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
    }

    unsafe extern "C++" {
        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
    }

    #[auto_cxx_name = Camel]
    extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qproperty(QString, archive_path)]
        #[qproperty(QString, archive_name)]
        #[qproperty(QString, current_path)]
        #[qproperty(QString, display_path)]
        #[qproperty(bool, loading)]
        #[qproperty(QString, error)]
        #[qproperty(bool, needs_password)]
        #[qproperty(QString, format_label)]
        #[qproperty(QString, summary)]
        #[qproperty(i32, unsafe_count)]
        #[qproperty(bool, extracting)]
        #[qproperty(bool, can_go_up)]
        #[qproperty(i32, count)]
        #[qproperty(QString, message)]
        #[qproperty(QString, message_kind)]
        type ArchiveModel = super::ArchiveModelRust;

        #[qinvokable]
        fn open(self: Pin<&mut Self>, path: QString);

        #[qinvokable]
        fn enter(self: Pin<&mut Self>, path: QString);

        #[qinvokable]
        fn go_up(self: Pin<&mut Self>);

        #[qinvokable]
        fn reload(self: Pin<&mut Self>);

        #[qinvokable]
        fn submit_password(self: Pin<&mut Self>, password: QString);

        #[qinvokable]
        fn extract_all(self: Pin<&mut Self>);

        /// Extract an archive from the browser into a sibling folder.
        #[qinvokable]
        fn extract_here(self: Pin<&mut Self>, path: QString);

        #[qinvokable]
        fn clear_message(self: Pin<&mut Self>);

        #[qinvokable]
        fn note_message(self: Pin<&mut Self>, message: QString, kind: QString);

        /// Open one entry by extracting it to a private cache directory.
        #[qinvokable]
        fn open_entry(self: Pin<&mut Self>, path: QString);

        #[qsignal]
        fn request_open_image(self: Pin<&mut Self>, path: QString);

        #[qsignal]
        fn request_open_file(self: Pin<&mut Self>, path: QString);

        #[qsignal]
        fn request_open_archive(self: Pin<&mut Self>, path: QString);

        /// Browser-triggered "Extract here" result, shown in the browser toast.
        #[qsignal]
        fn extract_here_finished(self: Pin<&mut Self>, message: QString, kind: QString);

        /// Copy selected archive entries into a directory on disk.
        #[qinvokable]
        fn extract_entries_to(
            self: Pin<&mut Self>,
            archive: QString,
            entries: &QStringList,
            destination: QString,
        );

        #[qinvokable]
        #[cxx_override]
        fn data(self: &ArchiveModel, index: &QModelIndex, role: i32) -> QVariant;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &ArchiveModel) -> QHash_i32_QByteArray;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &ArchiveModel, parent: &QModelIndex) -> i32;
    }

    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut ArchiveModel>);

        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut ArchiveModel>);
    }

    impl cxx_qt::Threading for ArchiveModel {}
}

use core::pin::Pin;
use std::path::Path;

use aperture_core::archive::{ArchiveInfo, ArchiveListing};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

pub struct ArchiveModelRust {
    pub(crate) info: Option<ArchiveInfo>,
    pub(crate) listing: ArchiveListing,
    pub(crate) password: Option<String>,
    /// Bumped on every `open`/list spawn. Worker completions carrying an
    /// older token are stale and must not overwrite the current archive.
    pub(crate) generation: std::sync::Arc<std::sync::atomic::AtomicU64>,

    pub(crate) archive_path: QString,
    pub(crate) archive_name: QString,
    pub(crate) current_path: QString,
    pub(crate) display_path: QString,
    pub(crate) loading: bool,
    pub(crate) error: QString,
    pub(crate) needs_password: bool,
    pub(crate) format_label: QString,
    pub(crate) summary: QString,
    pub(crate) unsafe_count: i32,
    pub(crate) extracting: bool,
    pub(crate) can_go_up: bool,
    pub(crate) count: i32,
    pub(crate) message: QString,
    pub(crate) message_kind: QString,
}

impl Default for ArchiveModelRust {
    fn default() -> Self {
        Self {
            info: None,
            listing: empty_listing(),
            password: None,
            generation: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            archive_path: QString::default(),
            archive_name: QString::default(),
            current_path: QString::default(),
            display_path: QString::default(),
            loading: false,
            error: QString::default(),
            needs_password: false,
            format_label: QString::default(),
            summary: QString::default(),
            unsafe_count: 0,
            extracting: false,
            can_go_up: false,
            count: 0,
            message: QString::default(),
            message_kind: QString::from("info"),
        }
    }
}

pub(crate) fn empty_listing() -> ArchiveListing {
    ArchiveListing {
        path: String::new(),
        entries: Vec::new(),
        total_size: 0,
        file_count: 0,
        folder_count: 0,
        hidden_count: 0,
    }
}

pub(crate) fn archive_display(archive: &str, current: &str) -> String {
    let name = Path::new(archive)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| archive.to_string());
    if current.is_empty() {
        name
    } else {
        format!("{name} / {current}")
    }
}

impl qobject::ArchiveModel {
    pub fn open(mut self: Pin<&mut Self>, path: QString) {
        let path_text = path.to_string();
        if path_text.is_empty() {
            return;
        }
        if self.archive_path != path {
            self.as_mut().rust_mut().password = None;
        }
        self.as_mut().set_archive_path(path);
        self.as_mut().set_archive_name(QString::from(
            Path::new(&path_text)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path_text.clone()),
        ));
        self.as_mut().set_current_path(QString::default());
        self.as_mut()
            .set_display_path(QString::from(archive_display(&path_text, "")));
        self.as_mut().set_loading(true);
        self.as_mut().set_error(QString::default());
        self.as_mut().set_needs_password(false);
        self.as_mut().set_summary(QString::default());
        self.as_mut().set_unsafe_count(0);
        self.as_mut().set_can_go_up(false);
        self.as_mut().set_count(0);
        self.as_mut().set_message(QString::default());
        self.as_mut().set_extracting(false);
        unsafe {
            self.as_mut().begin_reset_model();
        }
        {
            let mut rust = self.as_mut().rust_mut();
            rust.info = None;
            rust.listing = empty_listing();
            rust.extracting = false;
        }
        unsafe {
            self.as_mut().end_reset_model();
        }
        self.as_mut()
            .spawn_list(Path::new(&path_text).to_path_buf());
    }

    pub fn enter(mut self: Pin<&mut Self>, path: QString) {
        let path = path.to_string();
        let Some(info) = self.info.as_ref() else {
            return;
        };
        let listing = info.browse(&path);
        self.as_mut().apply_listing(listing);
    }

    pub fn go_up(mut self: Pin<&mut Self>) {
        let Some(parent) = self.listing.parent() else {
            return;
        };
        let Some(info) = self.info.as_ref() else {
            return;
        };
        let listing = info.browse(&parent);
        self.as_mut().apply_listing(listing);
    }

    pub fn reload(mut self: Pin<&mut Self>) {
        let path = self.archive_path.to_string();
        if path.is_empty() {
            return;
        }
        self.as_mut().set_loading(true);
        self.as_mut().set_error(QString::default());
        self.as_mut().spawn_list(Path::new(&path).to_path_buf());
    }

    pub fn submit_password(mut self: Pin<&mut Self>, password: QString) {
        let password = password.to_string();
        if password.is_empty() {
            return;
        }
        self.as_mut().rust_mut().password = Some(password);
        self.as_mut().set_needs_password(false);
        self.as_mut().reload();
    }

    pub fn clear_message(self: Pin<&mut Self>) {
        self.set_message(QString::default());
    }

    fn spawn_list(mut self: Pin<&mut Self>, path: std::path::PathBuf) {
        use std::sync::atomic::Ordering;
        let thread = self.as_ref().qt_thread();
        let password = self.password.clone();
        let generation = self.as_mut().rust_mut().generation.clone();
        let token = generation.fetch_add(1, Ordering::SeqCst) + 1;
        std::thread::spawn(move || {
            // A panicking parser must surface as an error state, not a
            // permanently-loading tab.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                aperture_core::archive::list(&path, password.as_deref())
            }))
            .unwrap_or_else(|_| {
                Err(aperture_core::error::ArchiveError::Corrupt(
                    "archive listing failed unexpectedly".into(),
                ))
            });
            let _ = thread.queue(move |mut object| {
                if generation.load(Ordering::SeqCst) != token {
                    return; // superseded by a newer open/reload/password
                }
                object.as_mut().handle_list(result);
            });
        });
    }

    pub(crate) fn note_extract(self: Pin<&mut Self>, message: String, kind: &str) {
        let mut this = self;
        this.as_mut().set_message(QString::from(&message));
        this.as_mut().set_message_kind(QString::from(kind));
    }
}
