//! Process-wide state shared by the bridge objects.
//!
//! Everything here is initialized in `main` before the QML engine loads, so
//! constructing a QObject never touches the filesystem. That keeps the Qt
//! thread free of even small synchronous reads.

use std::sync::{Arc, Mutex, OnceLock};

use aperture_core::{Settings, SystemInfo, Theme};

static SYSTEM: OnceLock<SystemInfo> = OnceLock::new();
static SETTINGS: OnceLock<Arc<Mutex<Settings>>> = OnceLock::new();
static THEME: OnceLock<Arc<Mutex<Theme>>> = OnceLock::new();

/// Load settings and the theme once, before Qt starts.
pub fn init() {
    let system = aperture_core::system::detect();
    let settings = Settings::load(&system);
    let theme = Theme::load().ok().flatten().unwrap_or_else(Theme::builtin);

    let _ = SYSTEM.set(system);
    let _ = SETTINGS.set(Arc::new(Mutex::new(settings)));
    let _ = THEME.set(Arc::new(Mutex::new(theme)));
}

pub fn system() -> &'static SystemInfo {
    SYSTEM.get().expect("runtime::init must run first")
}

pub fn settings() -> &'static Arc<Mutex<Settings>> {
    SETTINGS.get().expect("runtime::init must run first")
}

pub fn theme() -> &'static Arc<Mutex<Theme>> {
    THEME.get().expect("runtime::init must run first")
}

/// Persist a settings snapshot on a worker thread. The caller has already
/// updated the shared settings under the lock.
pub fn save_settings(snapshot: Settings) {
    std::thread::spawn(move || {
        let _ = snapshot.save();
    });
}
