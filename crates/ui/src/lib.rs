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
    run_request(Startup::Open(initial_path))
}

/// Desktop reveal requests must never launch a file, even if its parent
/// has been replaced since the request was made.
pub enum Startup {
    Open(Option<PathBuf>),
    Folder(PathBuf),
    Reveal {
        folder: PathBuf,
        items: Vec<PathBuf>,
        properties: bool,
    },
}

pub fn run_request(request: Startup) -> eframe::Result {
    let viewport = ViewportBuilder::default()
        .with_inner_size([1100.0, 720.0])
        .with_min_inner_size([760.0, 480.0])
        .with_title("Aperture")
        .with_drag_and_drop(true)
        .with_decorations(false);
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "Aperture",
        options,
        Box::new(move |cc| Ok(Box::new(app::ApertureApp::with_request(cc, request)))),
    )
}
