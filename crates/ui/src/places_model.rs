//! Sidebar Places model: Home first, XDG folders by persisted usage.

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
        #[qproperty(bool, trash_empty)]
        type PlacesModel = super::PlacesModelRust;

        #[qinvokable]
        fn refresh(self: Pin<&mut Self>);

        #[qinvokable]
        fn record_use(self: Pin<&mut Self>, id: QString);

        /// Sidebar entries by position, for Alt+number keyboard shortcuts.
        #[qinvokable]
        fn place_path_at(self: &PlacesModel, index: i32) -> QString;

        #[qinvokable]
        fn place_id_at(self: &PlacesModel, index: i32) -> QString;

        #[qinvokable]
        #[cxx_override]
        fn data(self: &PlacesModel, index: &QModelIndex, role: i32) -> QVariant;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &PlacesModel) -> QHash_i32_QByteArray;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &PlacesModel, parent: &QModelIndex) -> i32;
    }

    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut PlacesModel>);

        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut PlacesModel>);
    }

    impl cxx_qt::Threading for PlacesModel {}
}

use core::pin::Pin;

use aperture_core::Place;
use aperture_core::places::places_for_usage;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QVariant};

use crate::runtime;
use crate::shared::update_settings;
use crate::variant;

const ROLE_ID: i32 = 0x0200;
const ROLE_NAME: i32 = 0x0201;
const ROLE_PATH: i32 = 0x0202;
const ROLE_ICON: i32 = 0x0203;
const ROLE_KIND: i32 = 0x0204;
const ROLE_DESCRIPTION: i32 = 0x0205;
const ROLE_USAGE: i32 = 0x0206;

pub struct PlacesModelRust {
    places: Vec<Place>,
    count: i32,
    trash_empty: bool,
    generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl Default for PlacesModelRust {
    fn default() -> Self {
        // Start empty: building places reads XDG user-dirs from disk,
        // which must not happen synchronously when QML constructs this
        // singleton on the Qt thread. Main.qml calls refresh() on
        // completion, which builds on a worker.
        Self {
            count: 0,
            places: Vec::new(),
            trash_empty: true,
            generation: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
        }
    }
}

fn build() -> Vec<Place> {
    let usage = runtime::settings()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .place_usage
        .clone();
    places_for_usage(runtime::system(), &usage)
}

impl qobject::PlacesModel {
    pub fn refresh(mut self: Pin<&mut Self>) {
        use std::sync::atomic::Ordering;
        let generation = self.as_mut().rust_mut().generation.clone();
        let token = generation.fetch_add(1, Ordering::SeqCst) + 1;
        let thread = self.qt_thread();

        // Building places reads user-dirs.dirs and friends: worker only,
        // and only the latest refresh may apply.
        let build_thread = thread.clone();
        let build_generation = generation.clone();
        std::thread::spawn(move || {
            let places = std::panic::catch_unwind(build).unwrap_or_default();
            let _ = build_thread.queue(move |mut object| {
                if build_generation.load(Ordering::SeqCst) != token {
                    return;
                }
                unsafe {
                    object.as_mut().begin_reset_model();
                }
                object.as_mut().rust_mut().places = places;
                unsafe {
                    object.as_mut().end_reset_model();
                }
                let count = object.places.len() as i32;
                object.as_mut().set_count(count);
            });
        });

        // Checking the trash can stat disks; keep it off the Qt thread.
        std::thread::spawn(move || {
            let empty = aperture_core::ops::trash_is_empty();
            let _ = thread.queue(move |mut object| {
                if generation.load(Ordering::SeqCst) == token {
                    object.as_mut().set_trash_empty(empty);
                }
            });
        });
    }

    pub fn place_path_at(&self, index: i32) -> QString {
        self.places
            .get(index as usize)
            .map(|place| QString::from(place.path.to_string_lossy().as_ref()))
            .unwrap_or_default()
    }

    pub fn place_id_at(&self, index: i32) -> QString {
        self.places
            .get(index as usize)
            .map(|place| QString::from(&place.id))
            .unwrap_or_default()
    }

    pub fn record_use(mut self: Pin<&mut Self>, id: QString) {
        let id = id.to_string();
        if id.is_empty() {
            return;
        }
        update_settings(|settings| settings.record_place_use(&id));
        self.as_mut().refresh();
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(place) = self.places.get(index.row() as usize) else {
            return QVariant::default();
        };
        match role {
            ROLE_ID => variant::text(&place.id),
            ROLE_NAME => variant::text(&place.name),
            ROLE_PATH => variant::text(&place.path.to_string_lossy()),
            ROLE_ICON => variant::text(&place.icon),
            ROLE_KIND => variant::text(&place.kind),
            ROLE_DESCRIPTION => variant::text(&place.description),
            ROLE_USAGE => variant::number(place.usage as i64),
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut roles = QHash::<QHashPair_i32_QByteArray>::default();
        for (role, name) in [
            (ROLE_ID, "placeId"),
            (ROLE_NAME, "name"),
            (ROLE_PATH, "path"),
            (ROLE_ICON, "iconName"),
            (ROLE_KIND, "kind"),
            (ROLE_DESCRIPTION, "description"),
            (ROLE_USAGE, "usage"),
        ] {
            roles.insert(role, QByteArray::from(name));
        }
        roles
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.places.len() as i32
    }
}
