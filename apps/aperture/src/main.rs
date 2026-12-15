//! Aperture's shipped binary: a thin launcher over `aperture-ui`
//! (the egui frontend). Settings, theme and session detection happen
//! inside the UI crate at startup; an optional first argument is an
//! initial folder or file ("Open in new window" passes a folder).

fn main() {
    let initial = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    if let Err(error) = aperture_ui::run(initial) {
        eprintln!("Aperture: {error}");
        std::process::exit(1);
    }
}
