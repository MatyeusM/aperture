//! Tab state for the browser, archive, and image tabs.
//!
//! The Qt-facing bridge lives in `tabs_model.rs`; this module stays pure state
//! so the model file can remain small.

use std::path::Path;

use cxx_qt_lib::QString;

#[derive(Clone)]
pub(crate) struct Tab {
    pub(crate) kind: &'static str,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) path: String,
    pub(crate) icon: &'static str,
}

impl Tab {
    pub(crate) fn browser() -> Self {
        Self {
            kind: "browser",
            title: "Files".into(),
            subtitle: String::new(),
            path: String::new(),
            icon: "folder",
        }
    }

    pub(crate) fn viewer(kind: &'static str, path: &str) -> Self {
        let path_buf = Path::new(path);
        let title = path_buf
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string());
        let subtitle = path_buf
            .parent()
            .map(|parent| parent.display().to_string())
            .unwrap_or_default();
        Self {
            kind,
            title,
            subtitle,
            path: path.to_string(),
            icon: if kind == "image" {
                "file-image"
            } else {
                "zip-box"
            },
        }
    }
}

pub struct TabsModelRust {
    pub(crate) tabs: Vec<Tab>,
    pub(crate) count: i32,
    pub(crate) active_index: i32,
    pub(crate) active_kind: QString,
    pub(crate) active_title: QString,
    pub(crate) active_path: QString,
    pub(crate) has_viewers: bool,
}

impl Default for TabsModelRust {
    fn default() -> Self {
        Self {
            tabs: vec![Tab::browser()],
            count: 1,
            active_index: 0,
            active_kind: QString::from("browser"),
            active_title: QString::from("Files"),
            active_path: QString::default(),
            has_viewers: false,
        }
    }
}
