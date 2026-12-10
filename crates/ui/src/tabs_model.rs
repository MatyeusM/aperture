//! One browser tab plus deduplicated archive and image viewer tabs.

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
        #[qml_singleton]
        #[qproperty(i32, count)]
        #[qproperty(i32, active_index)]
        #[qproperty(QString, active_kind)]
        #[qproperty(QString, active_title)]
        #[qproperty(QString, active_path)]
        #[qproperty(bool, has_viewers)]
        type TabsModel = super::TabsModelRust;

        #[qinvokable]
        fn activate(self: Pin<&mut Self>, index: i32);

        #[qinvokable]
        fn close(self: Pin<&mut Self>, index: i32);

        #[qinvokable]
        fn close_active(self: Pin<&mut Self>);

        #[qinvokable]
        fn next(self: Pin<&mut Self>);

        #[qinvokable]
        fn previous(self: Pin<&mut Self>);

        #[qinvokable]
        fn open_archive(self: Pin<&mut Self>, path: QString);

        #[qinvokable]
        fn open_image(self: Pin<&mut Self>, path: QString);

        #[qinvokable]
        #[cxx_override]
        fn data(self: &TabsModel, index: &QModelIndex, role: i32) -> QVariant;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &TabsModel) -> QHash_i32_QByteArray;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &TabsModel, parent: &QModelIndex) -> i32;
    }

    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(
            self: Pin<&mut TabsModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );

        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut TabsModel>);

        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(
            self: Pin<&mut TabsModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );

        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut TabsModel>);
    }
}

use core::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QVariant};

use crate::tabs_state::Tab;
use crate::variant;

pub use crate::tabs_state::TabsModelRust;

const ROLE_KIND: i32 = 0x0400;
const ROLE_TITLE: i32 = 0x0401;
const ROLE_SUBTITLE: i32 = 0x0402;
const ROLE_PATH: i32 = 0x0403;
const ROLE_ICON: i32 = 0x0404;
const ROLE_CLOSABLE: i32 = 0x0405;

impl qobject::TabsModel {
    fn sync(mut self: Pin<&mut Self>) {
        let (count, active, kind, title, path, viewers) = {
            let rust = self.as_ref();
            let tab = rust.tabs.get(rust.active_index as usize);
            (
                rust.tabs.len() as i32,
                rust.active_index,
                tab.map(|tab| tab.kind).unwrap_or("browser"),
                tab.map(|tab| tab.title.clone()).unwrap_or_default(),
                tab.map(|tab| tab.path.clone()).unwrap_or_default(),
                rust.tabs.len() > 1,
            )
        };
        self.as_mut().set_count(count);
        self.as_mut().set_active_index(active);
        self.as_mut().set_active_kind(QString::from(kind));
        self.as_mut().set_active_title(QString::from(&title));
        self.as_mut().set_active_path(QString::from(&path));
        self.as_mut().set_has_viewers(viewers);
    }

    pub fn activate(mut self: Pin<&mut Self>, index: i32) {
        let max = self.tabs.len() as i32 - 1;
        let index = index.clamp(0, max);
        if index == self.active_index {
            return;
        }
        self.as_mut().rust_mut().active_index = index;
        self.as_mut().sync();
    }

    pub fn close(mut self: Pin<&mut Self>, index: i32) {
        if index <= 0 || index as usize >= self.tabs.len() {
            return;
        }
        unsafe {
            self.as_mut()
                .begin_remove_rows(&QModelIndex::default(), index, index);
        }
        self.as_mut().rust_mut().tabs.remove(index as usize);
        unsafe {
            self.as_mut().end_remove_rows();
        }
        // Closing a tab before the active one shifts the active tab left;
        // without this the same index silently activates the *next* tab
        // and close_active then closes the wrong tab.
        let mut active = self.as_mut().rust_mut().active_index;
        if index < active {
            active -= 1;
        }
        let last = self.tabs.len() as i32 - 1;
        if active > last {
            active = last.max(0);
        }
        self.as_mut().rust_mut().active_index = active;
        self.as_mut().sync();
    }

    pub fn close_active(self: Pin<&mut Self>) {
        let index = self.active_index;
        self.close(index);
    }

    pub fn next(mut self: Pin<&mut Self>) {
        if self.tabs.len() <= 1 {
            return;
        }
        let next = (self.active_index + 1) % self.tabs.len() as i32;
        self.as_mut().rust_mut().active_index = next;
        self.as_mut().sync();
    }

    pub fn previous(mut self: Pin<&mut Self>) {
        if self.tabs.len() <= 1 {
            return;
        }
        let len = self.tabs.len() as i32;
        let previous = (self.active_index + len - 1) % len;
        self.as_mut().rust_mut().active_index = previous;
        self.as_mut().sync();
    }

    pub fn open_archive(mut self: Pin<&mut Self>, path: QString) {
        let path = path.to_string();
        if path.is_empty() {
            return;
        }
        self.as_mut().open_viewer("archive", &path);
    }

    pub fn open_image(mut self: Pin<&mut Self>, path: QString) {
        let path = path.to_string();
        if path.is_empty() {
            return;
        }
        self.as_mut().open_viewer("image", &path);
    }

    fn open_viewer(mut self: Pin<&mut Self>, kind: &'static str, path: &str) {
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.kind == kind && tab.path == path)
        {
            self.as_mut().rust_mut().active_index = index as i32;
            self.as_mut().sync();
            return;
        }
        let index = self.tabs.len() as i32;
        unsafe {
            self.as_mut()
                .begin_insert_rows(&QModelIndex::default(), index, index);
        }
        self.as_mut().rust_mut().tabs.push(Tab::viewer(kind, path));
        unsafe {
            self.as_mut().end_insert_rows();
        }
        self.as_mut().rust_mut().active_index = index;
        self.as_mut().sync();
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(tab) = self.tabs.get(index.row() as usize) else {
            return QVariant::default();
        };
        match role {
            ROLE_KIND => variant::text(tab.kind),
            ROLE_TITLE => variant::text(&tab.title),
            ROLE_SUBTITLE => variant::text(&tab.subtitle),
            ROLE_PATH => variant::text(&tab.path),
            ROLE_ICON => variant::text(tab.icon),
            ROLE_CLOSABLE => variant::flag(index.row() > 0),
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut roles = QHash::<QHashPair_i32_QByteArray>::default();
        for (role, name) in [
            (ROLE_KIND, "kind"),
            (ROLE_TITLE, "title"),
            (ROLE_SUBTITLE, "subtitle"),
            (ROLE_PATH, "path"),
            (ROLE_ICON, "iconName"),
            (ROLE_CLOSABLE, "closable"),
        ] {
            roles.insert(role, QByteArray::from(name));
        }
        roles
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.tabs.len() as i32
    }
}
