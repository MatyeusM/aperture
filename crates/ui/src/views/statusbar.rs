//! Status bar: selection count or folder summary, hidden count,
//! platform label, theme menu. Plus the operation chip that floats
//! above it while a filesystem operation runs.

use std::time::Duration;

use eframe::egui::{Align2, Rect, pos2, vec2};

use aperture_core::settings::ThemeMode;

use crate::app::ApertureApp;
use crate::shapes;
use crate::state::MenuAction;
use crate::state::{MenuEntry, Popup};
use crate::theme::{FONT_BASE, FONT_SM, font};
use crate::views::paint_text;

pub const STATUS_H: f32 = 30.0;

impl ApertureApp {
    /// `50 folders · 30 files · 47 hidden · 543 MiB` — dot-separated
    /// segments, sizes with thin-space units (`format_size`).
    fn status_summary(&self) -> String {
        let mut segments: Vec<String> = Vec::new();
        if !self.selection.paths.is_empty() {
            let selected = self.selection.paths.len();
            if selected > 1 {
                // `6 selected (129 MiB)` — summed file sizes of the
                // visible selection (folders contribute 0).
                let size: u64 = self
                    .visible
                    .iter()
                    .filter(|&&ei| self.selection.paths.contains(&self.listing.path_at(ei)))
                    .map(|&ei| self.listing.entries[ei].size)
                    .sum();
                segments.push(format!(
                    "{selected} selected ({})",
                    crate::state::format_size(size)
                ));
            } else {
                segments.push("1 selected".to_string());
            }
        } else if !self.filter.is_empty() {
            segments.push(format!(
                "{} of {}",
                self.visible_count(),
                self.listing.entries.len()
            ));
        } else if self.listing.entries.is_empty() {
            segments.push("Empty folder".to_string());
        } else {
            let folders = self.listing.entries.iter().filter(|e| e.is_dir()).count();
            let files = self.listing.entries.len() - folders;
            match folders {
                0 => {}
                1 => segments.push("1 folder".to_string()),
                count => segments.push(format!("{count} folders")),
            }
            match files {
                0 => {}
                1 => segments.push("1 file".to_string()),
                count => segments.push(format!("{count} files")),
            }
        }
        if self.listing.hidden_count > 0 {
            segments.push(format!("{} hidden", self.listing.hidden_count));
        }
        if self.listing.total_size > 0 && !self.listing.entries.is_empty() {
            segments.push(crate::state::format_size(self.listing.total_size));
        }
        segments.join(" · ")
    }

    pub fn paint_statusbar(
        &mut self,
        ui: &mut eframe::egui::Ui,
        rect: Rect,
        _dt: Duration,
    ) -> bool {
        let p = self.tokens.palette;
        let painter = ui.painter();
        shapes::fill_rect(painter, rect, p.surface);

        // Operation chip above the bar.
        if let Some(label) = &self.op_pending {
            let label = label.clone();
            let font_id = font(FONT_SM, crate::theme::F_MEDIUM);
            let text_w = shapes::text_width(painter, &label, &font_id);
            let w = (text_w + 120.0 + 24.0).min(rect.width() - 24.0);
            let chip = Rect::from_min_size(
                pos2(rect.min.x + 12.0, rect.min.y - 34.0),
                vec2(w.max(0.0), 34.0),
            );
            shapes::chamfer(
                painter,
                chip,
                shapes::Cuts::toast(12.0),
                p.surface_raised,
                1.0,
                p.border,
            );
            paint_text(
                painter,
                pos2(chip.min.x + 12.0, chip.center().y),
                Align2::LEFT_CENTER,
                &label,
                &font_id,
                p.text,
            );
            let bar = Rect::from_min_size(
                pos2(chip.max.x - 12.0 - 120.0, chip.center().y - 2.0),
                vec2(120.0, 4.0),
            );
            shapes::fill_rect(painter, bar, p.border);
            // Indeterminate sweep.
            let t = ui.ctx().input(|i| i.time) as f32;
            let phase = (t / 0.9).fract();
            let sw = 40.0;
            let sx = bar.min.x - sw + phase * (bar.width() + sw);
            shapes::fill_rect(
                painter,
                Rect::from_min_size(
                    pos2(sx.max(bar.min.x), bar.min.y),
                    vec2(sw.min(bar.max.x - sx.max(bar.min.x)).max(0.0), 4.0),
                ),
                p.accent,
            );
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }

        let cy = rect.center().y;
        let font_id = font(FONT_BASE, crate::theme::F_MEDIUM);
        let mut x = rect.min.x + 12.0;

        let summary = self.status_summary();
        let shown = shapes::elide_right(
            painter,
            &summary,
            &font_id,
            (rect.max.x - x - 260.0).max(40.0),
        );
        paint_text(
            painter,
            pos2(x, cy),
            Align2::LEFT_CENTER,
            &shown,
            &font_id,
            p.text_muted,
        );
        x += shapes::text_width(painter, &shown, &font_id);
        let dot_w = shapes::text_width(painter, "·", &font_id);

        // Right-aligned: platform label, then theme button.
        let btn = Rect::from_min_size(pos2(rect.max.x - 34.0, cy - 16.0), vec2(32.0, 32.0));
        let platform = format!(
            "{} · {}",
            if self.system.desktop_label.is_empty() {
                self.system.compositor.as_str()
            } else {
                self.system.desktop_label.as_str()
            },
            if self.system.is_tiling {
                "tiling"
            } else {
                "desktop"
            }
        );
        let platform_font = &font_id;
        let platform_w = shapes::text_width(painter, &platform, platform_font).min(220.0);
        let platform_shown = shapes::elide_right(painter, &platform, platform_font, platform_w);
        let platform_shown_w = shapes::text_width(painter, &platform_shown, platform_font);
        let platform_right = rect.max.x - 34.0 - 12.0;
        paint_text(
            painter,
            pos2(platform_right - platform_shown_w - 6.0 - dot_w, cy),
            Align2::LEFT_CENTER,
            "·",
            platform_font,
            p.text_muted,
        );
        paint_text(
            painter,
            pos2(platform_right, cy),
            Align2::RIGHT_CENTER,
            &platform_shown,
            platform_font,
            p.text_muted,
        );
        let _ = x;

        let resp = self.icon_button(
            ui,
            btn,
            "theme-light-dark",
            "Change theme",
            14.0,
            p.text,
            false,
            true,
        );
        if resp.clicked() {
            let mode = self.settings.theme;
            self.popup = Some(Popup {
                pos: pos2(btn.min.x - 120.0, btn.min.y - 128.0),
                items: vec![
                    MenuEntry::checkable(
                        "System",
                        mode == ThemeMode::System,
                        MenuAction::SetTheme(ThemeMode::System),
                    ),
                    MenuEntry::checkable(
                        "Dark",
                        mode == ThemeMode::Dark,
                        MenuAction::SetTheme(ThemeMode::Dark),
                    ),
                    MenuEntry::checkable(
                        "Light",
                        mode == ThemeMode::Light,
                        MenuAction::SetTheme(ThemeMode::Light),
                    ),
                ],
            });
        }
        false
    }
}
