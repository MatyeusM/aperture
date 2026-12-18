//! Archive tab painting: internal breadcrumbs and the entry list.

use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui::{Align2, Rect, pos2, vec2};

use crate::app::ApertureApp;
use crate::shapes;
use crate::theme::{F_MEDIUM, F_SEMIBOLD, FONT_BASE, FONT_SM, font};
use crate::views::paint_text;
use crate::views::toolbar::{Crumb, fit_crumbs};

use super::VIEWER_BAR_H;

mod list;

impl ApertureApp {
    pub fn paint_archive(
        &mut self,
        ui: &mut eframe::egui::Ui,
        rect: Rect,
        archive_path: &Path,
        dt: Duration,
    ) -> bool {
        let _ = dt;
        let p = self.tokens.palette;
        let painter = ui.painter();
        shapes::fill_rect(painter, rect, p.background);
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), VIEWER_BAR_H));
        shapes::fill_rect(painter, bar, p.surface);
        let cy = bar.center().y;
        let mut x = bar.min.x + 12.0;
        let up_enabled = !self.archive_dir.is_empty();
        let up_rect = Rect::from_min_size(pos2(x, cy - 16.0), vec2(32.0, 32.0));
        if self
            .icon_button(
                ui,
                up_rect,
                "arrow-up",
                "Parent folder",
                18.0,
                p.text,
                false,
                up_enabled,
            )
            .clicked()
            && up_enabled
            && let Some(parent) = self.archive_listing().and_then(|l| l.parent())
        {
            self.archive_dir = parent;
            self.archive_caret = None;
        }
        x += 32.0 + 12.0;
        // Archive-internal breadcrumbs.
        let root_label = archive_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Archive".into());
        let mut crumbs: Vec<Crumb> = vec![Crumb {
            label: root_label,
            path: PathBuf::new(),
            ellipsis: false,
        }];
        if !self.archive_dir.is_empty() {
            let mut acc = String::new();
            for part in self.archive_dir.split('/').filter(|s| !s.is_empty()) {
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(part);
                crumbs.push(Crumb {
                    label: part.to_owned(),
                    path: PathBuf::from(&acc),
                    ellipsis: false,
                });
            }
        }
        // Reserve the right cluster (format label, Extract,
        // close) before painting: on narrow windows the crumbs
        // collapse/elide instead of running underneath it (a long
        // archive filename otherwise paints straight through the
        // Extract button).
        let right_reserve = if let Some(info) = &self.archive_info {
            12.0 + 32.0
                + 8.0
                + 130.0
                + 12.0
                + shapes::text_width(painter, &info.format_label, &font(FONT_SM, F_MEDIUM))
                + 12.0
        } else {
            12.0 + 32.0
        };
        let avail = (bar.max.x - right_reserve - x).max(0.0);
        let sep_font = font(FONT_BASE, F_SEMIBOLD);
        let label_font = font(FONT_BASE, F_SEMIBOLD);
        if avail > 0.0 {
            fit_crumbs(painter, &mut crumbs, avail, &sep_font, &label_font);
            for (i, crumb) in crumbs.iter().enumerate() {
                if i > 0 {
                    let w = shapes::text_width(painter, "›", &sep_font);
                    paint_text(
                        painter,
                        pos2(x + w / 2.0, cy),
                        Align2::CENTER_CENTER,
                        "›",
                        &sep_font,
                        p.text_muted,
                    );
                    x += w;
                }
                let is_last = i + 1 == crumbs.len();
                let w = shapes::text_width(painter, &crumb.label, &label_font) + 8.0;
                let btn = Rect::from_min_size(pos2(x, cy - 15.0), vec2(w, 30.0));
                let color = if is_last {
                    p.accent
                } else if crumb.ellipsis {
                    p.text_muted
                } else {
                    p.text
                };
                let resp = self.flat_text_button(ui, btn, &crumb.label, color, &label_font);
                if resp.clicked() && !crumb.ellipsis {
                    self.archive_dir = crumb.path.to_string_lossy().into_owned();
                    self.archive_caret = None;
                }
                x += w;
            }
        }
        // Right: format label, extract, close.
        let mut rx = bar.max.x - 12.0 - 32.0;
        let close_rect = Rect::from_min_size(pos2(rx, cy - 16.0), vec2(32.0, 32.0));
        if self
            .icon_button(ui, close_rect, "close", "Close", 18.0, p.text, false, true)
            .clicked()
        {
            self.close_tab(self.active_tab);
        }
        rx -= 8.0 + 130.0;
        if self.archive_info.is_some() {
            let extract_rect = Rect::from_min_size(pos2(rx, cy - 18.0), vec2(130.0, 36.0));
            if self
                .text_button(ui, extract_rect, "Extract here…", true, false, true)
                .clicked()
            {
                let path = archive_path.to_path_buf();
                self.spawn_op("Extracting…", false, move || {
                    let dest = aperture_core::archive::default_extract_dir(&path);
                    aperture_core::archive::extract(&path, &dest, None)
                        .map(|report| report.summary())
                        .map_err(|e| e.to_string())
                });
            }
            rx -= 12.0;
        }
        if let Some(info) = &self.archive_info {
            paint_text(
                painter,
                pos2(rx, cy),
                Align2::RIGHT_CENTER,
                &info.format_label,
                &font(FONT_SM, F_MEDIUM),
                p.text_muted,
            );
        }

        let body = Rect::from_min_max(pos2(rect.min.x, rect.min.y + VIEWER_BAR_H), rect.max);
        if self.archive_loading {
            paint_text(
                painter,
                body.center(),
                Align2::CENTER_CENTER,
                "Opening archive…",
                &font(FONT_BASE, F_MEDIUM),
                p.text_muted,
            );
            return false;
        }
        if let Some(error) = &self.archive_error {
            let center = body.center();
            let shown = shapes::elide_right(
                painter,
                error,
                &font(FONT_BASE, F_MEDIUM),
                (body.width() - 64.0).min(480.0),
            );
            paint_text(
                painter,
                pos2(center.x, center.y - 30.0),
                Align2::CENTER_CENTER,
                &shown,
                &font(FONT_BASE, F_MEDIUM),
                p.text,
            );
            let btn = Rect::from_center_size(pos2(center.x, center.y + 20.0), vec2(160.0, 36.0));
            if self
                .text_button(ui, btn, "Close tab", false, false, true)
                .clicked()
            {
                self.close_tab(self.active_tab);
            }
            return false;
        }
        self.paint_archive_body(ui, rect, body)
    }
}

fn archive_entry_icon(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "avif" => "file-image-outline",
        "mp4" | "mkv" | "webm" | "mov" | "avi" => "file-video-outline",
        "mp3" | "flac" | "ogg" | "wav" | "opus" => "file-music-outline",
        "pdf" => "file-pdf-box",
        "zip" | "tar" | "gz" | "7z" | "rar" | "xz" | "bz2" | "zst" => "zip-box-outline",
        "txt" | "md" | "log" => "file-document-outline",
        "rs" | "py" | "js" | "ts" | "c" | "h" | "go" | "java" => "file-code-outline",
        _ => "file-outline",
    }
}
