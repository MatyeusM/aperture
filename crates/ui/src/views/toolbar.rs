//! Browser toolbar: navigation buttons, breadcrumbs doubling as the
//! location/filter editor, view toggles, sort and more menus.
//! Mirrors `BrowserToolbar.qml` + `Breadcrumbs.qml`.

use std::path::PathBuf;

mod bar;
mod menus;

pub const TOOLBAR_H: f32 = 46.0;

fn is_path_like(text: &str) -> bool {
    let text = text.trim();
    text.starts_with('/')
        || text.starts_with('~')
        || text.starts_with("./")
        || text.starts_with("../")
}

#[derive(Debug, Clone)]
pub struct Crumb {
    pub label: String,
    pub path: PathBuf,
    pub ellipsis: bool,
}

/// Breadcrumb segments for `path` (home collapsed to `~`, deep paths
/// collapsed to first … last five). Pure string work.
pub fn build_crumbs(path: &str, home: &str) -> Vec<Crumb> {
    let current = path.trim_end_matches('/');
    if current.is_empty() {
        return Vec::new();
    }
    let home = home.trim_end_matches('/');
    let mut list: Vec<Crumb> = Vec::new();
    let rest = if !home.is_empty() && (current == home || current.starts_with(&format!("{home}/")))
    {
        list.push(Crumb {
            label: "~".into(),
            path: PathBuf::from(home),
            ellipsis: false,
        });
        if current == home {
            String::new()
        } else {
            current[home.len() + 1..].to_owned()
        }
    } else {
        list.push(Crumb {
            label: "/".into(),
            path: PathBuf::from("/"),
            ellipsis: false,
        });
        current.trim_start_matches('/').to_owned()
    };
    let mut base = list[0].path.clone();
    for part in rest.split('/').filter(|part| !part.is_empty()) {
        base = if base.as_os_str() == "/" {
            PathBuf::from(format!("/{part}"))
        } else {
            base.join(part)
        };
        list.push(Crumb {
            label: part.to_owned(),
            path: base.clone(),
            ellipsis: false,
        });
    }
    if list.len() > 7 {
        let mut out = vec![
            list[0].clone(),
            Crumb {
                label: "…".into(),
                path: PathBuf::new(),
                ellipsis: true,
            },
        ];
        out.extend(list[list.len() - 5..].iter().cloned());
        out
    } else {
        list
    }
}
