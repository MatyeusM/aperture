//! Archive entry list and summary strip painting, split from
//! the parent archive-view module.

use eframe::egui::{Align2, Rect, Sense, pos2, vec2};

use crate::app::ApertureApp;
use crate::shapes;
use crate::theme::{F_MEDIUM, FONT_BASE, FONT_SM, font};
use crate::views::paint_text;

use super::archive_entry_icon;

impl ApertureApp {
    pub(super) fn paint_archive_body(
        &mut self,
        ui: &mut eframe::egui::Ui,
        rect: Rect,
        body: Rect,
    ) -> bool {
        let p = self.tokens.palette;
        let painter = ui.painter();
        let Some(listing) = self.archive_listing() else {
            return false;
        };
        let row_h = 38.0;
        let count = listing.entries.len();
        let content_h = (count + 1) as f32 * row_h;
        let mut unsettled = self.handle_wheel(ui, body, row_h, content_h);
        let offset = self
            .scroll
            .px
            .value()
            .clamp(0.0, (content_h - body.height()).max(0.0));
        let first = (offset / row_h).floor() as usize;
        let visible_rows = (body.height() / row_h).ceil() as usize + 2;
        let clipped_painter = painter.with_clip_rect(body);
        let painter = &clipped_painter;
        for i in 0..visible_rows {
            let idx = first + i;
            let Some(entry) = listing.entries.get(idx) else {
                break;
            };
            let y = body.min.y + idx as f32 * row_h - offset;
            let row = Rect::from_min_size(pos2(body.min.x, y), vec2(body.width(), row_h));
            let is_caret = self.archive_caret == Some(idx);
            let selected = is_caret;
            if selected {
                shapes::fill_rect(painter, row, p.selection);
                shapes::fill_rect(
                    painter,
                    Rect::from_min_size(row.min, vec2(3.0, row_h)),
                    p.accent,
                );
            }
            let name = entry
                .path
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or(&entry.path)
                .to_owned();
            let icon = if entry.is_dir {
                "folder-outline"
            } else {
                archive_entry_icon(&name)
            };
            self.icons.paint(
                painter,
                ui.ctx(),
                icon,
                pos2(row.min.x + 18.0, row.center().y),
                20.0,
                p.text,
            );
            paint_text(
                painter,
                pos2(row.min.x + 36.0, row.center().y),
                Align2::LEFT_CENTER,
                &shapes::elide_right(
                    painter,
                    &name,
                    &font(FONT_BASE, F_MEDIUM),
                    (row.width() - 200.0).max(0.0),
                ),
                &font(FONT_BASE, F_MEDIUM),
                p.text,
            );
            if !entry.is_dir {
                paint_text(
                    painter,
                    pos2(row.max.x - 8.0, row.center().y),
                    Align2::RIGHT_CENTER,
                    &crate::state::format_size(entry.size),
                    &font(FONT_BASE, F_MEDIUM),
                    p.text_muted,
                );
            }
            let resp = ui.interact(
                row.intersect(body),
                eframe::egui::Id::unique(("archive-row", idx)),
                Sense::CLICK,
            );
            resp.clone()
                .on_hover_cursor(eframe::egui::CursorIcon::PointingHand);
            if resp.double_clicked() {
                self.archive_caret = Some(idx);
                let entry = listing.entries[idx].clone();
                self.open_archive_entry(&entry);
            } else if resp.clicked() {
                self.archive_caret = Some(idx);
            }
        }
        // Summary strip.
        let summary_rect = Rect::from_min_size(
            pos2(rect.min.x, rect.max.y - 30.0),
            vec2(rect.width(), 30.0),
        );
        shapes::fill_rect(painter, summary_rect, p.surface);
        let mut summary = listing.summary();
        if let Some(info) = &self.archive_info
            && info.unsafe_entries > 0
        {
            summary.push_str(&format!(
                " · {} unsafe entries skipped",
                info.unsafe_entries
            ));
        }
        paint_text(
            painter,
            pos2(summary_rect.min.x + 12.0, summary_rect.center().y),
            Align2::LEFT_CENTER,
            &summary,
            &font(FONT_SM, F_MEDIUM),
            p.text_muted,
        );
        unsettled |= !self.scroll.px.settled();
        unsettled
    }
}
