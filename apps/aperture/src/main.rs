//! Aperture's shipped binary.
//!
//! This crate is the glue between `aperture-core` (settings, theme, system
//! detection) and `aperture-ui` (the Qt/QML view). It owns only the boot
//! sequence; everything else lives in one of the two workspace crates.

fn main() {
    let system = aperture_core::system::detect();
    let settings = aperture_core::Settings::load(&system);
    let theme = aperture_core::Theme::load()
        .ok()
        .flatten()
        .unwrap_or_else(aperture_core::Theme::builtin);

    aperture_ui::runtime::init(system, settings, theme);
    aperture_ui::run();
}
