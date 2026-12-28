//! Operation toasts in the browser page's top-right corner: one
//! row per running operation, the slow-scan waiting row on top.
//! Progress itself is shown on the full-width separator stack
//! under the toolbar (see `paint_browser`). Transfers get a
//! cancel button until finalization; clicking a row with a
//! destination opens that folder. Rows persist until their
//! operation completes.

use std::time::Duration;

use eframe::egui::{Align2, CursorIcon, Rect, Sense, pos2, vec2};

use crate::app::ApertureApp;
use crate::shapes;
use crate::theme::{F_MEDIUM, FONT_SM, font};
use crate::views::paint_text;

impl ApertureApp {
    pub(super) fn paint_op_chips(&mut self, ui: &mut eframe::egui::Ui, rect: Rect) -> bool {
        let p = self.tokens.palette;
        let font_id = font(FONT_SM, F_MEDIUM);

        struct Chip {
            id: u64,
            label: String,
            dest: Option<std::path::PathBuf>,
            cancel_job: Option<std::sync::Arc<aperture_core::ops::Job>>,
        }
        let mut chips: Vec<Chip> = self
            .ops
            .iter()
            .map(|op| Chip {
                id: op.id,
                label: if op.job.as_ref().is_some_and(|job| job.is_cancelled()) {
                    "Cancelling…".into()
                } else if op.job.as_ref().is_some_and(|job| !job.can_cancel()) {
                    "Finishing move…".into()
                } else if op.progress() >= 0.0 {
                    format!("{} — {}%", op.label, (op.progress() * 100.0) as i32)
                } else {
                    op.label.clone()
                },
                dest: op.dest.clone(),
                cancel_job: op
                    .job
                    .clone()
                    .filter(|job| op.cancellable && job.can_cancel()),
            })
            .collect();
        if self.listing.waiting_for_drive() {
            // Waiting sits above the job rows.
            chips.insert(
                0,
                Chip {
                    id: 0,
                    label: "Waiting for drive…".into(),
                    dest: None,
                    cancel_job: None,
                },
            );
        }
        if chips.is_empty() {
            return false;
        }
        // Progress fills and sweeps animate from atomics/clock:
        // keep repainting at a leisurely rate while ops run.
        ui.ctx().request_repaint_after(Duration::from_millis(50));

        let chip_h = 36.0;
        let max_w = (rect.width() - 24.0).clamp(0.0, 460.0);
        let mut top = rect.min.y + 12.0;
        let mut cancel_job: Option<std::sync::Arc<aperture_core::ops::Job>> = None;
        let mut navigate_dest: Option<std::path::PathBuf> = None;
        for chip in &chips {
            let cancel_w = if chip.cancel_job.is_some() { 24.0 } else { 0.0 };
            let gap = if cancel_w > 0.0 { 8.0 } else { 0.0 };
            let full_w = 12.0
                + shapes::text_width(ui.painter(), &chip.label, &font_id)
                + gap
                + cancel_w
                + 12.0;
            let w = full_w.min(max_w);
            let chip_rect = Rect::from_min_size(pos2(rect.max.x - 12.0 - w, top), vec2(w, chip_h));
            let cy = chip_rect.center().y;
            shapes::chamfer(
                ui.painter(),
                chip_rect,
                shapes::Cuts::toast(12.0),
                p.surface_raised,
                1.0,
                p.border,
            );
            // Body click first (navigate); buttons registered
            // after win their own corners.
            if chip.dest.is_some() {
                let body = ui.interact(
                    chip_rect,
                    eframe::egui::Id::unique(("op-chip", chip.id)),
                    Sense::CLICK,
                );
                body.clone().on_hover_cursor(CursorIcon::PointingHand);
                if body.clicked() {
                    navigate_dest = chip.dest.clone();
                }
            }
            let cancel_x = chip_rect.max.x - 12.0 - cancel_w;
            let shown = shapes::elide_right(
                ui.painter(),
                &chip.label,
                &font_id,
                (cancel_x - gap - (chip_rect.min.x + 12.0)).max(0.0),
            );
            paint_text(
                ui.painter(),
                pos2(chip_rect.min.x + 12.0, cy),
                Align2::LEFT_CENTER,
                &shown,
                &font_id,
                p.text,
            );
            // Progress lives on the full-width separator stack
            // above the status bar (see paint_statusbar); rows
            // here are plain bordered toasts.
            if let Some(job) = &chip.cancel_job {
                let cancel = Rect::from_center_size(
                    pos2(chip_rect.max.x - 12.0 - 12.0, cy),
                    vec2(24.0, 24.0),
                );
                if self
                    .icon_button_keyed(
                        ui,
                        eframe::egui::Id::unique(("cancel-transfer", chip.id)),
                        cancel,
                        "close",
                        "Cancel transfer",
                        12.0,
                        p.text,
                        false,
                        true,
                    )
                    .clicked()
                {
                    cancel_job = Some(job.clone());
                }
            }
            top += chip_h + 6.0;
        }
        if let Some(job) = cancel_job {
            job.cancel();
        }
        if let Some(dest) = navigate_dest {
            self.navigate(dest);
        }
        false
    }
}
