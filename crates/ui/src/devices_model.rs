//! Sidebar Devices model. Disk enumeration runs on a worker.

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
        #[qproperty(bool, loading)]
        type DevicesModel = super::DevicesModelRust;

        #[qinvokable]
        fn start(self: Pin<&mut Self>);

        #[qinvokable]
        fn refresh(self: Pin<&mut Self>);

        #[qinvokable]
        #[cxx_override]
        fn data(self: &DevicesModel, index: &QModelIndex, role: i32) -> QVariant;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &DevicesModel) -> QHash_i32_QByteArray;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &DevicesModel, parent: &QModelIndex) -> i32;
    }

    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut DevicesModel>);

        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut DevicesModel>);
    }

    impl cxx_qt::Threading for DevicesModel {}
}

use core::pin::Pin;

use aperture_core::Device;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QVariant};

use crate::variant;

const ROLE_ID: i32 = 0x0300;
const ROLE_NAME: i32 = 0x0301;
const ROLE_PATH: i32 = 0x0302;
const ROLE_ICON: i32 = 0x0303;
const ROLE_DESCRIPTION: i32 = 0x0304;
const ROLE_DETAIL: i32 = 0x0305;
const ROLE_REMOVABLE: i32 = 0x0306;
const ROLE_READ_ONLY: i32 = 0x0307;
const ROLE_TOTAL: i32 = 0x0308;
const ROLE_AVAILABLE: i32 = 0x0309;
const ROLE_TOTAL_LABEL: i32 = 0x030A;

#[derive(Default)]
pub struct DevicesModelRust {
    devices: Vec<Device>,
    count: i32,
    loading: bool,
}

impl qobject::DevicesModel {
    pub fn start(self: Pin<&mut Self>) {
        self.refresh();
    }

    pub fn refresh(mut self: Pin<&mut Self>) {
        self.as_mut().set_loading(true);
        let thread = self.as_ref().qt_thread();
        std::thread::spawn(move || {
            let devices = aperture_core::devices::devices();
            let _ = thread.queue(move |mut object| object.as_mut().apply(devices));
        });
    }

    fn apply(mut self: Pin<&mut Self>, devices: Vec<Device>) {
        unsafe {
            self.as_mut().begin_reset_model();
        }
        self.as_mut().rust_mut().devices = devices;
        unsafe {
            self.as_mut().end_reset_model();
        }
        let count = self.devices.len() as i32;
        self.as_mut().set_count(count);
        self.as_mut().set_loading(false);
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(device) = self.devices.get(index.row() as usize) else {
            return QVariant::default();
        };
        match role {
            ROLE_ID => variant::text(&device.id),
            ROLE_NAME => variant::text(&device.name),
            ROLE_PATH => variant::text(&device.path.to_string_lossy()),
            ROLE_ICON => variant::text(&device.icon),
            ROLE_DESCRIPTION => variant::text(&device.description),
            ROLE_DETAIL => variant::text(&device.detail),
            ROLE_REMOVABLE => variant::flag(device.removable),
            ROLE_READ_ONLY => variant::flag(device.read_only),
            ROLE_TOTAL => variant::number(device.total_space as i64),
            ROLE_AVAILABLE => variant::number(device.available_space as i64),
            ROLE_TOTAL_LABEL => variant::text(&device.total_label),
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut roles = QHash::<QHashPair_i32_QByteArray>::default();
        for (role, name) in [
            (ROLE_ID, "deviceId"),
            (ROLE_NAME, "name"),
            (ROLE_PATH, "path"),
            (ROLE_ICON, "iconName"),
            (ROLE_DESCRIPTION, "description"),
            (ROLE_DETAIL, "detail"),
            (ROLE_REMOVABLE, "removable"),
            (ROLE_READ_ONLY, "readOnly"),
            (ROLE_TOTAL, "totalSpace"),
            (ROLE_AVAILABLE, "availableSpace"),
            (ROLE_TOTAL_LABEL, "totalLabel"),
        ] {
            roles.insert(role, QByteArray::from(name));
        }
        roles
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.devices.len() as i32
    }
}
