//! Process-wide state shared by the bridge objects.
//!
//! Everything here is initialized in `main` before the QML engine loads, so
//! constructing a QObject never touches the filesystem. That keeps the Qt
//! thread free of even small synchronous reads.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use aperture_core::{Settings, SystemInfo, Theme};

static SYSTEM: OnceLock<SystemInfo> = OnceLock::new();
static SETTINGS: OnceLock<Arc<Mutex<Settings>>> = OnceLock::new();
static THEME: OnceLock<Arc<Mutex<Theme>>> = OnceLock::new();

/// Install the process-wide state before Qt starts.
///
/// The application crate decides how settings, theme, and system information
/// are produced; the UI only stores them and hands them to the bridge objects.
pub fn init(system: SystemInfo, settings: Settings, theme: Theme) {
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

static SAVE_SEQ: AtomicU64 = AtomicU64::new(0);
static SAVE_LOCK: Mutex<()> = Mutex::new(());
static SETTINGS_VERSION: AtomicU64 = AtomicU64::new(0);

/// Monotonic version of the in-memory settings, bumped on every mutation.
/// External-settings reloads capture it before loading so a stale
/// snapshot cannot overwrite a newer in-memory change.
pub fn settings_version() -> u64 {
    SETTINGS_VERSION.load(Ordering::SeqCst)
}

pub fn bump_settings_version() {
    SETTINGS_VERSION.fetch_add(1, Ordering::SeqCst);
}

/// Persist a settings snapshot on a worker thread. The caller has already
/// updated the shared settings under the lock.
///
/// Saves are serialized and coalesced by sequence number: an older
/// snapshot whose thread is scheduled late must never overwrite a newer
/// one (rapid toggles otherwise lose updates, and concurrent writers to
/// the same temp file could publish a torn file).
pub fn save_settings(snapshot: Settings) {
    let seq = SAVE_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        let _guard = SAVE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if seq != SAVE_SEQ.load(Ordering::SeqCst) {
            return; // a newer snapshot supersedes this one
        }
        let _ = snapshot.save();
    });
}

/// Write the current settings synchronously, waiting out any in-flight
/// save. Called once at exit so a quit right after a toggle cannot lose
/// the still-queued save thread.
pub fn flush_settings() {
    let snapshot = settings()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let _guard = SAVE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let _ = snapshot.save();
}
