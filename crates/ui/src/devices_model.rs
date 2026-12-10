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

        /// Device paths by position, for Alt+Shift+number shortcuts.
        #[qinvokable]
        fn device_path_at(self: &DevicesModel, index: i32) -> QString;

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
use cxx_qt_lib::{QByteArray, QHash, QHashPair_i32_QByteArray, QModelIndex, QString, QVariant};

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

pub struct DevicesModelRust {
    devices: Vec<Device>,
    count: i32,
    loading: bool,
    generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    started: bool,
    enumerating: std::sync::Arc<std::sync::atomic::AtomicBool>,
    refresh_pending: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Default for DevicesModelRust {
    fn default() -> Self {
        Self {
            devices: Vec::new(),
            count: 0,
            loading: false,
            generation: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            started: false,
            enumerating: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            refresh_pending: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }
}

/// Current mount table contents, for cheap change detection by the
/// watcher thread started in `start`.
fn read_mount_table() -> String {
    std::fs::read_to_string("/proc/self/mounts").unwrap_or_default()
}

impl qobject::DevicesModel {
    pub fn start(mut self: Pin<&mut Self>) {
        if self.as_mut().rust_mut().started {
            return;
        }
        self.as_mut().rust_mut().started = true;
        self.as_mut().refresh();

        // Watch the mount table so drives mounted after startup (udisks/
        // udiskie automounting a plugged stick, an unmount, ...) appear
        // and disappear without an app restart. Polling /proc/self/mounts
        // is cheap and safe where inotify on procfs is not; enumeration
        // (which statfs's every mount and can block on an unready drive)
        // only runs on an actual change, on a worker, single-flight.
        let thread = self.as_ref().qt_thread();
        std::thread::spawn(move || {
            let mut last = read_mount_table();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(2));
                let current = read_mount_table();
                if current != last {
                    last = current;
                    let _ = thread.queue(|mut object| object.as_mut().refresh());
                }
            }
        });
    }

    pub fn device_path_at(&self, index: i32) -> QString {
        self.devices
            .get(index as usize)
            .map(|device| QString::from(device.path.to_string_lossy().as_ref()))
            .unwrap_or_default()
    }

    pub fn refresh(mut self: Pin<&mut Self>) {
        use std::sync::atomic::Ordering;
        // Single-flight: enumeration can block inside the kernel on an
        // unready volume. Never pile up blocked workers; remember the
        // request and re-run when the in-flight enumeration applies.
        let (enumerating, pending) = {
            let rust = self.as_mut().rust_mut();
            (rust.enumerating.clone(), rust.refresh_pending.clone())
        };
        if enumerating.swap(true, Ordering::SeqCst) {
            pending.store(true, Ordering::SeqCst);
            return;
        }
        self.as_mut().set_loading(true);
        let generation = self.as_mut().rust_mut().generation.clone();
        let token = generation.fetch_add(1, Ordering::SeqCst) + 1;
        let thread = self.as_ref().qt_thread();
        std::thread::spawn(move || {
            let devices =
                std::panic::catch_unwind(aperture_core::devices::devices).unwrap_or_default();
            let _ = thread.queue(move |mut object| {
                if generation.load(Ordering::SeqCst) != token {
                    return; // a newer refresh superseded this enumeration
                }
                object.as_mut().apply(devices);
            });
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

        // Release the single-flight slot; if a mount change arrived
        // while enumerating, run the deferred refresh now.
        let (enumerating, pending) = {
            let rust = self.as_mut().rust_mut();
            (rust.enumerating.clone(), rust.refresh_pending.clone())
        };
        enumerating.store(false, std::sync::atomic::Ordering::SeqCst);
        if pending.swap(false, std::sync::atomic::Ordering::SeqCst) {
            self.as_mut().refresh();
        }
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
