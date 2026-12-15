//! Curated MDI icons, rasterized once per (name, pixel size) with
//! resvg and cached as egui textures. Glyphs are white with alpha as
//! coverage, so the painter's tint does the colouring — the runtime
//! equivalent of QML's `AppIcon` + `ColorOverlay`. No system icon
//! theme is ever consulted (AGENTS.md invariant 14).

use std::collections::HashMap;

use eframe::egui::{
    ColorImage, Context, Painter, Pos2, Rect, TextureHandle, TextureId, TextureOptions, vec2,
};

mod generated {
    include!(concat!(env!("OUT_DIR"), "/mdi_icons.rs"));
}

pub use generated::ICON_NAMES;

/// File rows use outline variants where the curated set has them
/// (`Icons.outline()` in QML); chrome keeps filled symbols.
pub fn outline(name: &str) -> &str {
    match name {
        "folder" => "folder-outline",
        "file" => "file-outline",
        "file-image" => "file-image-outline",
        "file-video" => "file-video-outline",
        "file-music" => "file-music-outline",
        "file-document" => "file-document-outline",
        "file-code" => "file-code-outline",
        "zip-box" => "zip-box-outline",
        "application" => "application-outline",
        "image" => "image-multiple-outline",
        other => other,
    }
}

#[derive(Default)]
pub struct IconCache {
    /// (name, px) → (texture, bottom-pad fraction of the glyph image:
    /// empty space below the drawn glyph, measured from the raster
    /// alpha — the runtime equivalent of Qt's generated IconMetrics).
    cache: HashMap<(String, u32), Option<(TextureHandle, f32)>>,
}

impl IconCache {
    /// Texture for `name` rasterized at `px` device pixels (square).
    pub fn texture(&mut self, ctx: &Context, name: &str, px: u32) -> Option<TextureId> {
        self.texture_with_pad(ctx, name, px).map(|(id, _)| id)
    }

    fn texture_with_pad(&mut self, ctx: &Context, name: &str, px: u32) -> Option<(TextureId, f32)> {
        let key = (name.to_owned(), px);
        if !self.cache.contains_key(&key) {
            let handle = rasterize(ctx, name, px);
            self.cache.insert(key.clone(), handle);
        }
        self.cache
            .get(&key)
            .and_then(|h| h.as_ref().map(|(handle, pad)| (handle.id(), *pad)))
    }

    /// Paint `name` at `size` points with its glyph bottom aligned
    /// to `baseline_y` (all glyphs in a row share one baseline,
    /// regardless of their internal bottom padding).
    #[allow(clippy::too_many_arguments)]
    pub fn paint_baseline(
        &mut self,
        painter: &Painter,
        ctx: &Context,
        name: &str,
        center_x: f32,
        baseline_y: f32,
        size: f32,
        tint: eframe::egui::Color32,
    ) {
        let ppp = ctx.pixels_per_point();
        let px = ((size * ppp * 2.0).ceil() as u32).clamp(16, 1024);
        match self.texture_with_pad(ctx, name, px) {
            Some((id, pad_fraction)) => {
                let bottom = baseline_y + pad_fraction * size;
                let rect = Rect::from_center_size(
                    Pos2::new(center_x, bottom - size / 2.0),
                    vec2(size, size),
                );
                painter.image(
                    id,
                    rect,
                    Rect::from_min_max(Pos2::ZERO, eframe::egui::pos2(1.0, 1.0)),
                    tint,
                );
            }
            None => {
                let center = Pos2::new(center_x, baseline_y - size / 2.0);
                let rect = Rect::from_center_size(center, vec2(size * 0.7, size * 0.7));
                painter.rect_stroke(
                    rect,
                    eframe::egui::CornerRadius::ZERO,
                    eframe::egui::Stroke::new(1.0, tint),
                    eframe::egui::StrokeKind::Inside,
                );
            }
        }
    }

    /// Paint `name` centred in `rect` at `size` points, tinted.
    pub fn paint(
        &mut self,
        painter: &Painter,
        ctx: &Context,
        name: &str,
        center: eframe::egui::Pos2,
        size: f32,
        tint: eframe::egui::Color32,
    ) {
        let ppp = ctx.pixels_per_point();
        // Rasterize at 2x display size (QML uses 2x sourceSize too).
        let px = ((size * ppp * 2.0).ceil() as u32).clamp(16, 1024);
        match self.texture(ctx, name, px) {
            Some(id) => {
                let rect = Rect::from_center_size(center, vec2(size, size));
                painter.image(
                    id,
                    rect,
                    Rect::from_min_max(Pos2::ZERO, eframe::egui::pos2(1.0, 1.0)),
                    tint,
                );
            }
            None => {
                // Missing glyph (should not happen for curated names):
                // a hollow square keeps layout honest while debugging.
                let rect = Rect::from_center_size(center, vec2(size * 0.7, size * 0.7));
                painter.rect_stroke(
                    rect,
                    eframe::egui::CornerRadius::ZERO,
                    eframe::egui::Stroke::new(1.0, tint),
                    eframe::egui::StrokeKind::Inside,
                );
            }
        }
    }
}

fn rasterize(ctx: &Context, name: &str, px: u32) -> Option<(TextureHandle, f32)> {
    let svg = generated::svg_for(name)?;
    let tree = resvg::usvg::Tree::from_str(
        svg,
        &resvg::usvg::Options::default(),
        &resvg::usvg::Resolvers::default(),
    )
    .ok()?;
    let svg_size = tree.size();
    let (sx, sy) = (px as f32 / svg_size.width(), px as f32 / svg_size.height());
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
    let transform = resvg::tiny_skia::Transform::from_scale(sx, sy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    // tiny-skia stores premultiplied RGBA; egui wants unmultiplied.
    // The glyph is monochrome, so coverage alpha alone carries the
    // shape and RGB can be constant white for tinting.
    let mut pixels = vec![0u8; (px * px * 4) as usize];
    let src = pixmap.data();
    for i in 0..(px * px) as usize {
        pixels[i * 4] = 255;
        pixels[i * 4 + 1] = 255;
        pixels[i * 4 + 2] = 255;
        pixels[i * 4 + 3] = src[i * 4 + 3];
    }
    // Glyph bottom padding: first row from the bottom with coverage.
    let mut glyph_bottom = 0usize;
    'scan: for y in (0..px as usize).rev() {
        for x in 0..px as usize {
            if src[(y * px as usize + x) * 4 + 3] > 8 {
                glyph_bottom = y + 1;
                break 'scan;
            }
        }
    }
    let pad_fraction = (px as usize - glyph_bottom) as f32 / px.max(1) as f32;
    let image = ColorImage::from_rgba_unmultiplied([px as usize, px as usize], &pixels);
    Some((
        ctx.load_texture(name, image, TextureOptions::default()),
        pad_fraction,
    ))
}
