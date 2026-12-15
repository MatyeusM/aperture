//! egui frontend for Aperture.
//!
//! Same `aperture-core` engine as the former Qt/QML bridge, with no
//! bridge at all: views read the listing model directly, filesystem
//! work runs on worker threads (`worker.rs`), and rendering is
//! glow-only (`eframe` without wgpu).

use std::path::PathBuf;

use eframe::egui::ViewportBuilder;

pub mod anim;
pub mod app;
pub mod color;
pub mod fonts;
pub mod icons;
pub mod shapes;
pub mod state;
pub mod theme;
pub mod views;
pub mod worker;

/// Run the Aperture window. `initial_path` is an optional folder (or
/// file) from the command line, as passed by "Open in new window".
pub fn run(initial_path: Option<PathBuf>) -> eframe::Result {
    let viewport = ViewportBuilder::default()
        .with_inner_size([1100.0, 720.0])
        .with_min_inner_size([760.0, 480.0])
        .with_title("Aperture")
        .with_drag_and_drop(true)
        .with_decorations(false);
    let mut options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    // Open through Xwayland when an X server is available: winit 0.30
    // delivers no file drops on Wayland, but the X11 backend does
    // (and Xwayland bridges them to native Wayland drag sources).
    // Photocraft does the same. Without $DISPLAY we stay native.
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some_and(|display| !display.is_empty()) {
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11 as _;
            builder.with_x11();
        }));
    }
    eframe::run_native(
        "Aperture",
        options,
        Box::new(move |cc| Ok(Box::new(app::ApertureApp::new(cc, initial_path)))),
    )
}
