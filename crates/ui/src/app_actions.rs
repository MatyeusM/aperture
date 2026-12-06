//! Browser navigation, view preferences, and row opening.

use core::pin::Pin;
use std::path::{Path, PathBuf};

use aperture_core::settings::{ThemeMode, ViewMode};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};
use std::sync::atomic::Ordering;

use crate::app::qobject::AppController;
use crate::shared::{sort_key_from_index, to_paths, update_settings};

/// Compare paths without touching the filesystem. Collapses redundant
/// separators and `.` components so clicking the current place is a no-op.
fn lexical_path(text: &str) -> PathBuf {
    let absolute = text.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in text.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            value => parts.push(value),
        }
    }
    let mut result = if absolute {
        PathBuf::from("/")
    } else {
        PathBuf::new()
    };
    for part in parts {
        result.push(part);
    }
    result
}

impl AppController {
    pub fn navigate(self: Pin<&mut Self>, path: QString) {
        let text = path.to_string();
        if text.trim().is_empty() {
            return;
        }
        let requested = lexical_path(&text);
        if requested == self.current {
            return;
        }
        self.start_load(requested, true);
    }

    pub fn go_back(mut self: Pin<&mut Self>) {
        let Some(previous) = self.as_mut().rust_mut().back.pop() else {
            return;
        };
        let current = self.current.clone();
        self.as_mut().rust_mut().forward.push(current);
        self.start_load(previous, false);
    }

    pub fn go_forward(mut self: Pin<&mut Self>) {
        let Some(next) = self.as_mut().rust_mut().forward.pop() else {
            return;
        };
        let current = self.current.clone();
        self.as_mut().rust_mut().back.push(current);
        self.start_load(next, false);
    }

    pub fn go_up(self: Pin<&mut Self>) {
        let Some(parent) = self.current.parent().map(Path::to_path_buf) else {
            return;
        };
        if parent == self.current {
            return;
        }
        self.start_load(parent, true);
    }

    pub fn reload(self: Pin<&mut Self>) {
        let path = self.current.clone();
        self.start_load(path, false);
    }

    /// A watcher event: re-list off-thread and only touch the model if the
    /// folder really changed. Writing to a log file then causes no flicker.
    pub fn quiet_reload(self: Pin<&mut Self>) {
        let path = self.current.clone();
        let options = self.options.clone();
        let previous = self.entries.clone();
        let generation = self.generation.clone();
        let token = generation.load(Ordering::SeqCst);
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            let changed = match aperture_core::listing::read_directory(&path, &options) {
                Ok(listing) => !aperture_core::listing::same_listing(&previous, &listing.entries),
                Err(_) => true,
            };
            if !changed {
                return;
            }
            let _ = thread.queue(move |mut object| {
                if generation.load(Ordering::SeqCst) != token {
                    return;
                }
                object.as_mut().reload();
            });
        });
    }

    pub fn open_path(
        mut self: Pin<&mut Self>,
        path: QString,
        is_dir: bool,
        is_image: bool,
        is_archive: bool,
        is_executable: bool,
    ) {
        let text = path.to_string();
        if text.is_empty() {
            return;
        }
        if is_dir {
            self.as_mut().navigate(path);
        } else if is_image {
            self.as_mut().request_open_image(path);
        } else if is_archive {
            self.as_mut().request_open_archive(path);
        } else {
            let target = PathBuf::from(text);
            if is_executable {
                self.as_mut().spawn_op(
                    move || aperture_core::ops::launch_executable(&target),
                    None,
                    false,
                );
                return;
            }
            self.as_mut().spawn_op(
                move || aperture_core::ops::open_external(&target),
                None,
                false,
            );
        }
    }

    pub fn set_filter(mut self: Pin<&mut Self>, text: QString) {
        self.as_mut().set_filter_text(text);
        {
            let mut rust = self.as_mut().rust_mut();
            rust.filter = rust.filter_text.to_string();
            rust.rebuild_visible();
        }
        unsafe {
            self.as_mut().begin_reset_model();
            self.as_mut().end_reset_model();
        }
        let count = self.visible.len() as i32;
        self.as_mut().set_visible_count(count);
        let revision = self.data_revision.wrapping_add(1);
        self.as_mut().set_data_revision(revision);
    }

    pub fn toggle_hidden(self: Pin<&mut Self>) {
        let value = !self.show_hidden;
        self.apply_hidden(value);
    }

    pub fn apply_hidden(mut self: Pin<&mut Self>, value: bool) {
        self.as_mut().set_show_hidden(value);
        self.as_mut().rust_mut().options.show_hidden = value;
        update_settings(|settings| settings.show_hidden = value);
        self.as_mut().reload();
    }

    pub fn choose_view_mode(mut self: Pin<&mut Self>, value: i32) {
        let value = if value == 1 { 1 } else { 0 };
        self.as_mut().set_view_mode(value);
        update_settings(|settings| {
            settings.view_mode = if value == 1 {
                ViewMode::Icons
            } else {
                ViewMode::List
            };
        });
    }

    pub fn choose_icon_size(mut self: Pin<&mut Self>, value: i32) {
        let value = match value {
            64 => 64,
            128 => 128,
            _ => 96,
        };
        self.as_mut().set_icon_size(value);
        update_settings(|settings| settings.icon_size = value as u32);
    }

    pub fn set_sort(mut self: Pin<&mut Self>, key: i32, ascending: bool) {
        let sort = sort_key_from_index(key);
        self.as_mut().set_sort_key(key);
        self.as_mut().set_sort_ascending(ascending);
        {
            let mut rust = self.as_mut().rust_mut();
            rust.options.sort = sort;
            rust.options.ascending = ascending;
        }
        update_settings(|settings| {
            settings.sort_key = sort;
            settings.sort_ascending = ascending;
        });
        self.as_mut().reload();
    }

    pub fn choose_theme_mode(mut self: Pin<&mut Self>, value: i32) {
        let value = value.clamp(0, 2);
        self.as_mut().set_theme_mode(value);
        update_settings(|settings| {
            settings.theme = match value {
                1 => ThemeMode::Dark,
                2 => ThemeMode::Light,
                _ => ThemeMode::System,
            };
        });
    }

    pub fn toggle_sidebar(mut self: Pin<&mut Self>) {
        let value = !self.sidebar_visible;
        self.as_mut().set_sidebar_visible(value);
        update_settings(|settings| settings.sidebar_visible = value);
    }

    pub fn set_selection_paths(mut self: Pin<&mut Self>, paths: &QStringList) {
        let paths = to_paths(paths);
        let revision = self.data_revision.wrapping_add(1);
        {
            let mut rust = self.as_mut().rust_mut();
            rust.selection_paths = paths.into_iter().collect();
        }
        self.as_mut().set_data_revision(revision);
    }

    pub fn cell_data(&self, index: i32, field: QString) -> QString {
        let Some(row_index) = self.visible.get(index as usize) else {
            return QString::default();
        };
        let Some(entry) = self.entries.get(*row_index) else {
            return QString::default();
        };
        let value = match field.to_string().as_str() {
            "name" => entry.name.clone(),
            "path" => entry.path.to_string_lossy().into_owned(),
            "isDir" => entry.is_dir.to_string(),
            "isArchive" => (entry.kind == aperture_core::entry::FileKind::Archive).to_string(),
            "selected" => self.selection_paths.contains(&entry.path).to_string(),
            "sizeLabel" => {
                if entry.is_dir {
                    String::new()
                } else {
                    aperture_core::entry::human_size(entry.size)
                }
            }
            "modified" => aperture_core::entry::format_modified(entry.modified),
            "kindLabel" => entry.description.to_string(),
            "iconName" => entry.icon.to_string(),
            "customIcon" => entry
                .custom_icon
                .as_ref()
                .map(|path| crate::shared::file_uri(path))
                .unwrap_or_default(),
            _ => String::new(),
        };
        QString::from(&value)
    }

    pub fn row_path(&self, row: i32) -> QString {
        self.entry_at(row)
            .map(|entry| QString::from(entry.path.to_string_lossy().as_ref()))
            .unwrap_or_default()
    }

    pub fn row_is_dir(&self, row: i32) -> bool {
        self.entry_at(row).is_some_and(|entry| entry.is_dir)
    }

    pub fn row_is_image(&self, row: i32) -> bool {
        self.entry_at(row)
            .is_some_and(|entry| entry.kind == aperture_core::entry::FileKind::Image)
    }

    pub fn row_is_archive(&self, row: i32) -> bool {
        self.entry_at(row)
            .is_some_and(|entry| entry.kind == aperture_core::entry::FileKind::Archive)
    }

    pub fn row_is_executable(&self, row: i32) -> bool {
        self.entry_at(row)
            .is_some_and(|entry| entry.kind == aperture_core::entry::FileKind::Executable)
    }

    pub fn open_row(mut self: Pin<&mut Self>, row: i32) {
        let Some(entry) = self.entry_at(row).cloned() else {
            return;
        };
        let path = QString::from(entry.path.to_string_lossy().as_ref());
        let is_image = entry.kind == aperture_core::entry::FileKind::Image;
        let is_archive = entry.kind == aperture_core::entry::FileKind::Archive;
        let is_executable = entry.kind == aperture_core::entry::FileKind::Executable;
        self.as_mut()
            .open_path(path, entry.is_dir, is_image, is_archive, is_executable);
    }

    pub fn sort_by(mut self: Pin<&mut Self>, key: i32) {
        let ascending = if key == self.sort_key {
            !self.sort_ascending
        } else {
            true
        };
        self.as_mut().set_sort(key, ascending);
    }
}
