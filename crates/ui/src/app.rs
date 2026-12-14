//! The browser QObject exposed to QML.
//!
//! The implementation is split across `app_state`, `app_scan`, `app_actions`,
//! and `app_model`; this file is only the cxx-qt contract.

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

        include!("cxx-qt-lib/qvector.h");
        type QVector_i32 = cxx_qt_lib::QVector<i32>;
    }

    unsafe extern "C++Qt" {
        include!(<QtCore/QAbstractListModel>);
        #[qobject]
        type QAbstractListModel;
    }

    #[auto_cxx_name = Camel]
    extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qproperty(QString, path)]
        #[qproperty(QString, display_path)]
        #[qproperty(QString, home_path)]
        #[qproperty(QString, platform_label)]
        #[qproperty(bool, is_tiling)]
        #[qproperty(bool, has_desktop)]
        #[qproperty(bool, loading)]
        #[qproperty(QString, error)]
        #[qproperty(QString, summary)]
        #[qproperty(i32, hidden_count)]
        #[qproperty(i32, visible_count)]
        #[qproperty(i32, data_revision)]
        #[qproperty(bool, show_hidden)]
        #[qproperty(i32, view_mode)]
        #[qproperty(i32, icon_size)]
        #[qproperty(i32, sort_key)]
        #[qproperty(bool, sort_ascending)]
        #[qproperty(i32, theme_mode)]
        #[qproperty(bool, sidebar_visible)]
        #[qproperty(bool, can_go_back)]
        #[qproperty(bool, can_go_forward)]
        #[qproperty(bool, can_go_up)]
        #[qproperty(bool, is_trash)]
        #[qproperty(i32, clipboard_count)]
        #[qproperty(bool, clipboard_cut)]
        #[qproperty(QString, toast)]
        #[qproperty(QString, toast_kind)]
        #[qproperty(bool, operation_busy)]
        #[qproperty(bool, opening)]
        #[qproperty(f64, operation_progress)]
        #[qproperty(QString, operation_label)]
        #[qproperty(QString, properties_title)]
        #[qproperty(QString, properties_text)]
        #[qproperty(bool, properties_visible)]
        #[qproperty(QString, filter_text)]
        #[qproperty(QString, preview_path)]
        #[qproperty(QString, preview_url)]
        type AppController = super::AppControllerRust;

        #[qinvokable]
        fn start(self: Pin<&mut Self>);

        /// Watch the settings file so edits from another process are picked up.
        #[qinvokable]
        fn watch_settings(self: Pin<&mut Self>);

        #[qinvokable]
        fn navigate(self: Pin<&mut Self>, path: QString);

        #[qinvokable]
        fn go_back(self: Pin<&mut Self>);

        #[qinvokable]
        fn go_forward(self: Pin<&mut Self>);

        #[qinvokable]
        fn go_up(self: Pin<&mut Self>);

        #[qinvokable]
        fn reload(self: Pin<&mut Self>);

        /// Re-read quietly from the watcher; only reload if contents changed.
        #[qinvokable]
        fn quiet_reload(self: Pin<&mut Self>);

        /// Resolve a hover-preview URL for an image path (WebP is
        /// converted on a worker; results land in `preview_url`).
        #[qinvokable]
        fn request_preview(self: Pin<&mut Self>, path: QString);

        /// Count folder children on a worker with a bounded fast pass.
        #[qinvokable]
        fn recount_folders(self: Pin<&mut Self>);

        /// Abandon the in-flight scan without touching the disk.
        #[qinvokable]
        fn cancel_load(self: Pin<&mut Self>);

        /// Open a row. Folders navigate; images and archives become tabs.
        #[qinvokable]
        fn open_path(
            self: Pin<&mut Self>,
            path: QString,
            is_dir: bool,
            is_image: bool,
            is_archive: bool,
            is_executable: bool,
        );

        #[qinvokable]
        fn set_filter(self: Pin<&mut Self>, text: QString);

        #[qinvokable]
        fn toggle_hidden(self: Pin<&mut Self>);

        #[qinvokable]
        fn apply_hidden(self: Pin<&mut Self>, value: bool);

        #[qinvokable]
        fn choose_view_mode(self: Pin<&mut Self>, value: i32);

        #[qinvokable]
        fn choose_icon_size(self: Pin<&mut Self>, value: i32);

        #[qinvokable]
        fn set_sort(self: Pin<&mut Self>, key: i32, ascending: bool);

        #[qinvokable]
        fn choose_theme_mode(self: Pin<&mut Self>, value: i32);

        #[qinvokable]
        fn toggle_sidebar(self: Pin<&mut Self>);

        /// Cell data for the row-chunked icons view. `field` is one of the
        /// FileEntry role names; booleans are returned as "1" / "0".
        #[qinvokable]
        fn cell_data(self: &AppController, index: i32, field: QString) -> QString;

        /// Selection mirrored into the model so cell bindings refresh when it
        /// changes, without a QML-side selection object going stale.
        #[qinvokable]
        fn set_selection_paths(self: Pin<&mut Self>, paths: &QStringList);

        #[qinvokable]
        fn row_path(self: &AppController, row: i32) -> QString;

        #[qinvokable]
        fn row_is_dir(self: &AppController, row: i32) -> bool;

        #[qinvokable]
        fn row_is_image(self: &AppController, row: i32) -> bool;

        #[qinvokable]
        fn row_is_archive(self: &AppController, row: i32) -> bool;

        #[qinvokable]
        fn row_is_executable(self: &AppController, row: i32) -> bool;

        #[qinvokable]
        fn row_is_desktop(self: &AppController, row: i32) -> bool;

        #[qinvokable]
        fn open_row(self: Pin<&mut Self>, row: i32);

        #[qinvokable]
        fn sort_by(self: Pin<&mut Self>, key: i32);

        #[qinvokable]
        fn copy_paths(self: Pin<&mut Self>, paths: &QStringList, cut: bool);

        #[qinvokable]
        fn paste(self: Pin<&mut Self>);

        #[qinvokable]
        fn drop_paths(self: Pin<&mut Self>, paths: &QStringList, move_items: bool);

        #[qinvokable]
        fn new_folder(self: Pin<&mut Self>, name: QString);

        #[qinvokable]
        fn rename_path(self: Pin<&mut Self>, path: QString, new_name: QString);

        #[qinvokable]
        fn trash_paths(self: Pin<&mut Self>, paths: &QStringList);

        #[qinvokable]
        fn delete_paths(self: Pin<&mut Self>, paths: &QStringList);

        #[qinvokable]
        fn empty_trash(self: Pin<&mut Self>);

        #[qinvokable]
        fn restore_trash_paths(self: Pin<&mut Self>, paths: &QStringList);

        #[qinvokable]
        fn restore_all_trash(self: Pin<&mut Self>);

        #[qinvokable]
        fn copy_path(self: Pin<&mut Self>, path: QString);

        #[qinvokable]
        fn open_terminal(self: Pin<&mut Self>);

        #[qinvokable]
        fn open_terminal_at(self: Pin<&mut Self>, path: QString);

        /// Display name of the app configured to open `path` (for
        /// "Open with …" menu labels), or empty when unknown.
        #[qinvokable]
        fn default_app_name(self: &AppController, path: QString) -> QString;

        #[qinvokable]
        fn create_file_named(self: Pin<&mut Self>, name: QString);

        #[qinvokable]
        fn create_archive(self: Pin<&mut Self>, paths: &QStringList);

        #[qinvokable]
        fn open_external(self: Pin<&mut Self>, path: QString);

        /// Spawn a new Aperture instance initialised at `path`.
        #[qinvokable]
        fn open_in_new_instance(self: Pin<&mut Self>, path: QString);

        #[qinvokable]
        fn show_properties(self: Pin<&mut Self>, path: QString);

        #[qinvokable]
        fn close_properties(self: Pin<&mut Self>);

        #[qinvokable]
        fn notify(self: Pin<&mut Self>, message: QString, kind: QString);

        #[qinvokable]
        fn clear_toast(self: Pin<&mut Self>);

        #[qinvokable]
        fn cancel_operation(self: Pin<&mut Self>);

        /// Push the worker's atomics into QML properties on a 200ms timer.
        #[qinvokable]
        fn poll_operation(self: Pin<&mut Self>);

        #[qsignal]
        fn request_open_image(self: Pin<&mut Self>, path: QString);

        #[qsignal]
        fn request_open_archive(self: Pin<&mut Self>, path: QString);

        /// Emitted after any operation that changes the contents of the trash.
        #[qsignal]
        fn trash_changed(self: Pin<&mut Self>);

        #[qinvokable]
        #[cxx_override]
        fn data(self: &AppController, index: &QModelIndex, role: i32) -> QVariant;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &AppController) -> QHash_i32_QByteArray;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &AppController, parent: &QModelIndex) -> i32;
    }

    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(
            self: Pin<&mut AppController>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );

        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut AppController>);

        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(
            self: Pin<&mut AppController>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );

        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut AppController>);

        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut AppController>);

        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut AppController>);

        #[inherit]
        #[cxx_name = "index"]
        unsafe fn model_index(
            self: &AppController,
            row: i32,
            column: i32,
            parent: &QModelIndex,
        ) -> QModelIndex;

        #[inherit]
        #[cxx_name = "dataChanged"]
        unsafe fn data_changed(
            self: Pin<&mut AppController>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QVector_i32,
        );
    }

    impl cxx_qt::Threading for AppController {}
}

use crate::app_state::AppControllerRust;
