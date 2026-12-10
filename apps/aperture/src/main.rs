//! Aperture's shipped binary.
//!
//! This crate is the glue between `aperture-core` (settings, theme, system
//! detection) and `aperture-ui` (the Qt/QML view). It owns only the boot
//! sequence; everything else lives in one of the two workspace crates.

fn main() {
    let system = aperture_core::system::detect();
    let mut settings = aperture_core::Settings::load(&system);
    // Optional initial folder (used by "Open in new window" from the
    // breadcrumb menu): a directory argument replaces the restored path.
    if let Some(arg) = std::env::args().nth(1) {
        let dir = std::path::PathBuf::from(arg);
        if dir.is_dir() {
            settings.last_path = Some(dir);
        }
    }
    let theme = match aperture_core::Theme::load() {
        Ok(theme) => theme.unwrap_or_else(aperture_core::Theme::builtin),
        Err(error) => {
            // A malformed theme.toml keeps the built-in theme (there is
            // no last-good theme yet at first load) but must be reported,
            // not silently swallowed.
            eprintln!("Aperture: {error}; using the built-in theme");
            aperture_core::Theme::builtin()
        }
    };

    aperture_ui::runtime::init(system, settings, theme);
    std::process::exit(aperture_ui::run());
}
