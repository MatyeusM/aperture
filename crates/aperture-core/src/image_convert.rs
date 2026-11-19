//! WebP preview conversion for the image viewer.
//!
//! Qt's WebP image plugin is optional and often absent. Decode WebP here and
//! write a PNG preview into the user cache instead, so the viewer keeps
//! working with only the application's own dependencies.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Convert a WebP file to a cached PNG and return that path.
///
/// Blocking: call from a worker thread, never from the Qt thread.
pub fn webp_preview(path: &Path) -> Result<PathBuf, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    let image = webp::Decoder::new(&bytes)
        .decode()
        .ok_or_else(|| "Could not decode this WebP image".to_string())?;

    let directory = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("aperture");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;

    // A unique name per source is essential: QML Image does not reload when
    // `source` stays the same, even if the file behind it changed.
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    let output = directory.join(format!("webp-{:016x}.png", hasher.finish()));

    let file = fs::File::create(&output).map_err(|error| error.to_string())?;
    let mut encoder = png::Encoder::new(file, image.width(), image.height());
    if image.is_alpha() {
        encoder.set_color(png::ColorType::Rgba);
    } else {
        encoder.set_color(png::ColorType::Rgb);
    }
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
    writer
        .write_image_data(&image)
        .map_err(|error| error.to_string())?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webp_is_converted_to_png() {
        let bytes: Vec<u8> = (0..16)
            .flat_map(|index| [index * 8, 0, 255 - index * 8, 255])
            .collect();
        let encoded = webp::Encoder::from_rgba(&bytes, 2, 2).encode_lossless();
        let source = std::env::temp_dir().join("aperture-test.webp");
        fs::write(&source, &*encoded).expect("write webp");

        let preview = webp_preview(&source).expect("convert webp");
        let magic = fs::read(&preview).expect("read png");
        assert_eq!(&magic[..4], b"\x89PNG");

        let other = std::env::temp_dir().join("aperture-test-other.webp");
        fs::write(&other, &*encoded).expect("write second webp");
        let other_preview = webp_preview(&other).expect("convert second webp");
        assert_ne!(preview, other_preview);

        fs::remove_file(&source).ok();
        fs::remove_file(&other).ok();
    }
}
