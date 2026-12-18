//! Browser toolbar: navigation buttons, breadcrumbs doubling as the
//! location/filter editor, view toggles, sort and more menus.
//! Mirrors `BrowserToolbar.qml` + `Breadcrumbs.qml`.

use std::path::PathBuf;

use eframe::egui::{FontId, Painter};

use crate::shapes;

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

/// Shrink `crumbs` (in place) until their painted width fits
/// `avail_w`: first collapse middle segments into a single
/// ellipsis (keeping first + last), then elide the widest labels
/// until the row fits. Without this, narrow windows paint
/// breadcrumbs straight over the toolbar's right-side buttons
/// (and the archive bar's Extract button). Each step strictly
/// reduces the total width, so this always terminates; at
/// degenerate widths labels elide to "" and only padding remains.
pub fn fit_crumbs(
    painter: &Painter,
    crumbs: &mut Vec<Crumb>,
    avail_w: f32,
    sep_font: &FontId,
    label_font: &FontId,
) {
    if avail_w <= 0.0 {
        return;
    }
    let sep_w = shapes::text_width(painter, "›", sep_font);
    let total = |cs: &[Crumb]| -> f32 {
        cs.iter()
            .map(|c| shapes::text_width(painter, &c.label, label_font) + 8.0)
            .sum::<f32>()
            + sep_w * cs.len().saturating_sub(1) as f32
    };
    while crumbs.len() > 2 && total(crumbs) > avail_w {
        if crumbs.iter().any(|c| c.ellipsis) {
            let idx = crumbs
                .iter()
                .skip(1)
                .position(|c| !c.ellipsis)
                .map_or(1, |i| i + 1);
            crumbs.remove(idx);
        } else {
            crumbs[1] = Crumb {
                label: "…".into(),
                path: PathBuf::new(),
                ellipsis: true,
            };
        }
    }
    while total(crumbs) > avail_w {
        let Some((idx, widest)) = crumbs
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.ellipsis)
            .map(|(i, c)| (i, shapes::text_width(painter, &c.label, label_font)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
        else {
            break;
        };
        if widest <= 0.0 {
            break;
        }
        let target = (widest - (total(crumbs) - avail_w)).max(0.0);
        let elided = shapes::elide_right(painter, &crumbs[idx].label.clone(), label_font, target);
        if elided == crumbs[idx].label {
            // Already minimal for this segment; blank it so the
            // loop makes progress instead of spinning.
            crumbs[idx].label.clear();
        } else {
            crumbs[idx].label = elided;
        }
    }
}
