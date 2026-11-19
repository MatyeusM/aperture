//! Startup-only helper for printing QML load errors.

#[cxx_qt::bridge]
pub mod qml_debug {
    unsafe extern "C++" {
        include!("aperture_qml_debug.h");

        type QString = cxx_qt_lib::QString;

        #[rust_name = "install_message_handler"]
        fn apertureInstallMessageHandler(buffer: &mut QString);

        #[rust_name = "clear_message_buffer"]
        fn apertureClearMessageBuffer();
    }
}
