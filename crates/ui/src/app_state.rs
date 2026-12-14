//! Browser state and the small presentation helpers that do not touch Qt.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use aperture_core::entry::{ListingEntry, human_size};
use aperture_core::listing::{ListingFingerprint, ListingOptions};
use aperture_core::settings::{ThemeMode, ViewMode};
use cxx_qt_lib::QString;

use crate::runtime;
use crate::shared::{display_path, sort_key_index};

pub struct AppControllerRust {
    pub(crate) entries: Vec<ListingEntry>,
    /// Name arena for `entries` (raw filename bytes).
    pub(crate) names: Vec<u8>,
    pub(crate) visible: Vec<usize>,
    pub(crate) filter: String,
    pub(crate) options: ListingOptions,
    pub(crate) generation: Arc<AtomicU64>,
    pub(crate) count_generation: Arc<AtomicU64>,
    pub(crate) latest_count: Arc<AtomicU64>,
    /// Generation for which the previous directory's rows were removed.
    pub(crate) cleared_generation: u64,
    pub(crate) cache_applied: bool,
    /// Rendered-content fingerprint and total size of the last completed
    /// listing. Watcher reloads compare a fresh read's fingerprint
    /// against these instead of cloning the live entries to diff them.
    pub(crate) listing_fingerprint: ListingFingerprint,
    pub(crate) listing_total_size: u64,

    pub(crate) path: QString,
    pub(crate) display_path: QString,
    pub(crate) home_path: QString,
    pub(crate) platform_label: QString,
    pub(crate) is_tiling: bool,
    pub(crate) has_desktop: bool,
    pub(crate) loading: bool,
    pub(crate) error: QString,
    pub(crate) summary: QString,
    pub(crate) hidden_count: i32,
    pub(crate) visible_count: i32,
    pub(crate) data_revision: i32,
    pub(crate) show_hidden: bool,
    pub(crate) view_mode: i32,
    pub(crate) icon_size: i32,
    pub(crate) sort_key: i32,
    pub(crate) sort_ascending: bool,
    pub(crate) theme_mode: i32,
    pub(crate) sidebar_visible: bool,
    pub(crate) can_go_back: bool,
    pub(crate) can_go_forward: bool,
    pub(crate) can_go_up: bool,
    pub(crate) is_trash: bool,
    pub(crate) clipboard_count: i32,
    pub(crate) clipboard_cut: bool,
    pub(crate) toast: QString,
    pub(crate) toast_kind: QString,
    pub(crate) operation_busy: bool,
    pub(crate) opening: bool,
    pub(crate) operation_progress: f64,
    pub(crate) operation_label: QString,
    pub(crate) properties_title: QString,
    pub(crate) properties_text: QString,
    pub(crate) properties_visible: bool,
    pub(crate) filter_text: QString,
    /// Hover-preview resolution: the path last requested and its
    /// displayable URL once ready (empty while a WebP conversion runs).
    pub(crate) preview_path: QString,
    pub(crate) preview_url: QString,

    pub(crate) watcher: Option<aperture_core::watch::FolderWatcher>,
    pub(crate) settings_watcher: Option<aperture_core::watch::FileWatcher>,
    pub(crate) settings_watch_gen: Arc<AtomicU64>,
    /// Sequence for background file operations; a completion whose
    /// sequence is no longer the latest must not clear the busy state
    /// or reload/toast over a newer operation.
    pub(crate) op_generation: Arc<AtomicU64>,
    /// Launches handed to the OS whose window has not appeared yet;
    /// `opening` (the busy-cursor property) is true while this is > 0.
    /// Counted rather than sequenced so overlapping launches and later
    /// unrelated operations cannot leave the cursor stuck busy.
    pub(crate) pending_openings: usize,
    /// A watcher-triggered reload arrived while `opening`; run one
    /// catch-up reload when the last launch clears instead of
    /// rescanning (and resetting counts) on every watcher tick.
    pub(crate) watcher_deferred: bool,
    pub(crate) job: Option<std::sync::Arc<aperture_core::ops::Job>>,
    pub(crate) selection_paths: std::collections::HashSet<std::path::PathBuf>,
    pub(crate) current: PathBuf,
    pub(crate) back: Vec<PathBuf>,
    pub(crate) forward: Vec<PathBuf>,
    pub(crate) clipboard: Vec<PathBuf>,
}

impl Default for AppControllerRust {
    fn default() -> Self {
        let system = runtime::system();
        let settings = runtime::settings()
            .lock()
            .map(|settings| settings.clone())
            .unwrap_or_default();
        let current = settings.restore_path(system);
        let options = ListingOptions {
            show_hidden: settings.show_hidden,
            hide_desktop: !system.show_desktop_place(),
            desktop_dir: system.desktop_dir.clone(),
            sort: settings.sort_key,
            ascending: settings.sort_ascending,
        };

        Self {
            entries: Vec::new(),
            names: Vec::new(),
            visible: Vec::new(),
            filter: String::new(),
            options,
            generation: Arc::new(AtomicU64::new(0)),
            count_generation: Arc::new(AtomicU64::new(0)),
            latest_count: Arc::new(AtomicU64::new(0)),
            cleared_generation: 0,
            cache_applied: false,
            listing_fingerprint: ListingFingerprint::default(),
            listing_total_size: 0,
            path: QString::from(current.to_string_lossy().as_ref()),
            display_path: QString::from(display_path(&current, &system.home_dir)),
            home_path: QString::from(system.home_dir.to_string_lossy().as_ref()),
            platform_label: QString::from(format!(
                "{} · {}",
                system.desktop_label,
                if system.is_tiling {
                    "tiling"
                } else {
                    "desktop"
                }
            )),
            is_tiling: system.is_tiling,
            has_desktop: system.has_desktop,
            loading: false,
            error: QString::default(),
            summary: QString::default(),
            hidden_count: 0,
            visible_count: 0,
            data_revision: 0,
            show_hidden: settings.show_hidden,
            view_mode: match settings.view_mode {
                ViewMode::List => 0,
                ViewMode::Icons => 1,
            },
            icon_size: settings.icon_size as i32,
            sort_key: sort_key_index(settings.sort_key),
            sort_ascending: settings.sort_ascending,
            theme_mode: match settings.theme {
                ThemeMode::System => 0,
                ThemeMode::Dark => 1,
                ThemeMode::Light => 2,
            },
            sidebar_visible: settings.sidebar_visible,
            can_go_back: false,
            can_go_forward: false,
            can_go_up: current.parent().is_some(),
            is_trash: aperture_core::places::is_trash_files_dir(&current),
            clipboard_count: 0,
            clipboard_cut: false,
            toast: QString::default(),
            toast_kind: QString::from("info"),
            operation_busy: false,
            opening: false,
            operation_progress: -1.0,
            operation_label: QString::default(),
            properties_title: QString::default(),
            properties_text: QString::default(),
            properties_visible: false,
            filter_text: QString::default(),
            preview_path: QString::default(),
            preview_url: QString::default(),
            watcher: None,
            settings_watcher: None,
            settings_watch_gen: Arc::new(AtomicU64::new(0)),
            op_generation: Arc::new(AtomicU64::new(0)),
            pending_openings: 0,
            watcher_deferred: false,
            job: None,
            selection_paths: std::collections::HashSet::new(),
            current,
            back: Vec::new(),
            forward: Vec::new(),
            clipboard: Vec::new(),
        }
    }
}

impl AppControllerRust {
    pub(crate) fn rebuild_visible(&mut self) {
        self.visible = self.compute_visible();
    }

    /// The filtered index list for the current filter, without mutating
    /// state — callers signaling `beginResetModel` compute this first and
    /// assign it between the begin/end calls.
    pub(crate) fn compute_visible(&self) -> Vec<usize> {
        let needle = self.filter.to_lowercase();
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                needle.is_empty() || entry.name(&self.names).to_lowercase().contains(&needle)
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// Append visible indices for entries at `start..` only. Streamed
    /// batches use this instead of rebuilding (and re-lowercasing) the
    /// whole listing per batch, which was O(n²) on large folders.
    pub(crate) fn append_visible(&mut self, start: usize) {
        let needle = self.filter.to_lowercase();
        for (index, entry) in self.entries.iter().enumerate().skip(start) {
            if needle.is_empty() || entry.name(&self.names).to_lowercase().contains(&needle) {
                self.visible.push(index);
            }
        }
    }

    pub(crate) fn summary_text(&self) -> String {
        let folders = self.entries.iter().filter(|entry| entry.is_dir()).count();
        let files = self.entries.len() - folders;
        let total: u64 = self
            .entries
            .iter()
            .filter(|entry| !entry.is_dir())
            .map(|entry| entry.size)
            .sum();
        let mut parts = Vec::new();
        match folders {
            0 => {}
            1 => parts.push("1 folder".to_string()),
            count => parts.push(format!("{count} folders")),
        }
        match files {
            0 => {}
            1 => parts.push("1 file".to_string()),
            count => parts.push(format!("{count} files")),
        }
        if total > 0 {
            parts.push(human_size(total));
        }
        if parts.is_empty() {
            "Empty folder".into()
        } else {
            parts.join(" · ")
        }
    }

    /// Full path of a stored entry: current directory + arena name
    /// (raw bytes on Unix, so non-UTF-8 names round-trip exactly).
    pub(crate) fn entry_path(&self, entry: &ListingEntry) -> PathBuf {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            self.current
                .join(std::ffi::OsStr::from_bytes(entry.name_bytes(&self.names)))
        }
        #[cfg(not(unix))]
        {
            self.current.join(&*entry.name(&self.names))
        }
    }

    pub(crate) fn entry_at(&self, row: i32) -> Option<&ListingEntry> {
        let index = *self.visible.get(row as usize)?;
        self.entries.get(index)
    }
}
