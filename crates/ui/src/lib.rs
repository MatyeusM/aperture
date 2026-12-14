//! Aperture's Qt/QML visual layer.
//!
//! This crate owns the cxx-qt bridge objects, the QML module, and the embedded
//! assets. It contains no application boot logic; `apps/aperture` wires it to
//! the settings, theme, and system information from `aperture-core`.

mod app;
mod app_actions;
mod app_model;
mod app_ops;
mod app_props;
mod app_scan;
mod app_state;
mod archive_actions;
mod archive_apply;
mod archive_client;
mod archive_model;
mod archive_rows;
mod devices_model;
mod image_copy;
mod image_viewer;
mod places_model;
mod qml_debug;
pub mod runtime;
mod shared;
mod tabs_model;
mod tabs_state;
mod theme_bridge;
mod variant;
mod workers;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};

/// Start the Qt event loop and load the QML scene.
///
/// `runtime::init` must have been called by the application first.
pub fn run() -> i32 {
    let mut app = QGuiApplication::new();
    if let Some(app) = app.as_mut() {
        app.set_application_name(&QString::from("Aperture"));
    }
    if let Some(app) = app.as_mut() {
        app.set_application_version(&QString::from(env!("CARGO_PKG_VERSION")));
    }

    static ROOT_CREATED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine
            .on_object_created(|_, object, _| {
                if object.is_null() {
                    eprintln!("Aperture: root QML object is null");
                } else {
                    ROOT_CREATED.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            })
            .release();
    }
    if let Some(engine) = engine.as_mut() {
        engine
            .on_object_creation_failed(|_, url| {
                eprintln!("Aperture: QML creation failed for {url}");
            })
            .release();
    }

    let mut messages = QString::default();
    qml_debug::qml_debug::install_message_handler(&mut messages);
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from("qrc:/qt/qml/Aperture/qml/Main.qml"));
    }
    let captured = messages.to_string();
    qml_debug::qml_debug::clear_message_buffer();
    if !captured.is_empty() {
        eprintln!("Aperture: Qt messages during QML load:\n{captured}");
    }

    // A failed QML load must fail fast, not enter the event loop
    // windowless and hang forever.
    if !ROOT_CREATED.load(std::sync::atomic::Ordering::SeqCst) {
        eprintln!("Aperture: no root QML object; exiting");
        return 1;
    }

    let code = app.pin_mut().exec();
    runtime::flush_settings();
    code
}
