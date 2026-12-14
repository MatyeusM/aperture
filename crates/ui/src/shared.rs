//! Small helpers shared by the Qt bridge objects.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use aperture_core::settings::Settings;
use aperture_core::sort::SortKey;
use cxx_qt_lib::QStringList;

use crate::runtime;

/// Operations running at least this long get a desktop notification on
/// completion — the in-app toast is easy to miss once the user has
/// switched away (e.g. during a long copy).
pub(crate) const LONG_OPERATION_THRESHOLD: Duration = Duration::from_secs(30);

/// Send a desktop notification via `notify-send`. Failure is silent: the
/// app must run without optional tools, and the in-app toast still fired.
pub(crate) fn notify_long_operation(body: &str) {
    let _ = Command::new("notify-send")
        .args(["-a", "Aperture", "Operation finished", body])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Call `notify_long_operation` when the operation that started at
/// `started` has run past [`LONG_OPERATION_THRESHOLD`].
pub(crate) fn notify_if_long(started: Instant, body: &str) {
    let elapsed = started.elapsed();
    if elapsed >= LONG_OPERATION_THRESHOLD {
        notify_long_operation(&format!("{body} (took {}s)", elapsed.as_secs()));
    }
}

/// Update the in-memory settings and persist a snapshot on a worker.
pub fn update_settings(update: impl FnOnce(&mut Settings)) {
    // Recover from a poisoned lock instead of silently skipping every
    // future update for the rest of the process.
    let snapshot = {
        let mut settings = runtime::settings()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        update(&mut settings);
        runtime::bump_settings_version();
        settings.clone()
    };
    runtime::save_settings(snapshot);
}

/// `~`-relative display path, matching the breadcrumb text.
pub fn display_path(path: &Path, home: &Path) -> String {
    if path == home {
        return "~".into();
    }
    if let Ok(rest) = path.strip_prefix(home) {
        return format!("~/{}/", rest.display())
            .trim_end_matches('/')
            .to_string();
    }
    path.display().to_string()
}

pub fn to_paths(paths: &QStringList) -> Vec<PathBuf> {
    paths
        .iter()
        .map(|path| PathBuf::from(path.to_string()))
        .collect()
}

pub fn sort_key_index(key: SortKey) -> i32 {
    match key {
        SortKey::Name => 0,
        SortKey::Size => 1,
        SortKey::Modified => 2,
        SortKey::Kind => 3,
    }
}

pub fn sort_key_from_index(index: i32) -> SortKey {
    match index {
        1 => SortKey::Size,
        2 => SortKey::Modified,
        3 => SortKey::Kind,
        _ => SortKey::Name,
    }
}

/// Feed bytes to a Wayland clipboard tool. Failure is silent: the internal
/// clipboard still works when `wl-copy` is unavailable.
pub fn set_clipboard_bytes(kind: &str, bytes: &[u8]) {
    let Ok(mut child) = Command::new("wl-copy")
        .arg("--type")
        .arg(kind)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(bytes);
    }
    let _ = child.wait();
}

/// Percent-encode a path for `text/uri-list`.
pub fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        let keep = byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~');
        if keep {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

pub fn copy_uri_list(paths: &[PathBuf]) {
    let mut text = String::new();
    for path in paths {
        text.push_str(&file_uri(path));
        text.push_str("\r\n");
    }
    set_clipboard_bytes("text/uri-list", text.as_bytes());
}
