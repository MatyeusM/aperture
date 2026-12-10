//! WebP preview conversion for the image viewer.
//!
//! Qt's WebP image plugin is optional and often absent. Decode WebP here and
//! write a PNG preview into the user cache instead, so the viewer keeps
//! working with only the application's own dependencies.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Files larger than this are never read whole into memory for conversion.
const MAX_WEBP_BYTES: u64 = 64 * 1024 * 1024;
/// Decoded pixel budget. 16,384 × 16,384 (the WebP maximum) would allocate
/// ~1 GiB RGBA from a tiny crafted file; refuse absurd dimensions before
/// the decoder allocates anything.
const MAX_WEBP_PIXELS: u64 = 50_000_000;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Convert a WebP file to a cached PNG and return that path.
///
/// Blocking: call from a worker thread, never from the Qt thread.
pub fn webp_preview(path: &Path) -> Result<PathBuf, String> {
    let metadata = fs::metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err(format!("“{}” is not a regular file", path.display()));
    }
    if metadata.len() > MAX_WEBP_BYTES {
        return Err("WebP file is too large to preview".into());
    }
    let bytes = fs::read(path).map_err(|error| error.to_string())?;

    // Dimension gate from the bitstream header, before any pixel decode.
    let features = webp::BitstreamFeatures::new(&bytes)
        .ok_or_else(|| "Could not decode this WebP image".to_string())?;
    let pixels = features.width() as u64 * features.height() as u64;
    if pixels > MAX_WEBP_PIXELS {
        return Err(format!(
            "WebP image is too large to preview ({} × {})",
            features.width(),
            features.height()
        ));
    }

    let image = webp::Decoder::new(&bytes)
        .decode()
        .ok_or_else(|| "Could not decode this WebP image".to_string())?;

    let directory = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("aperture");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;

    // A unique name per source is essential: QML Image does not reload when
    // `source` stays the same, even if the file behind it changed. Include
    // size and mtime so an edited file does not collide with its old
    // preview, and distinct paths keep distinct names.
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    metadata.len().hash(&mut hasher);
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .hash(&mut hasher);
    let output = directory.join(format!("webp-{:016x}.png", hasher.finish()));

    // Write to a fresh temp file in the same directory, then rename into
    // place: a pre-planted symlink at the output path is replaced itself
    // (rename does not follow it), concurrent conversions of the same
    // source cannot interleave into one truncated PNG, and a failed encode
    // never leaves a partial preview at the final path.
    let temp = loop {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = directory.join(format!(
            ".webp-{:016x}.{}.{}.tmp",
            hasher.finish(),
            std::process::id(),
            counter
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => break (candidate, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    };
    let (temp_path, file) = temp;

    let mut encoder = png::Encoder::new(file, image.width(), image.height());
    if image.is_alpha() {
        encoder.set_color(png::ColorType::Rgba);
    } else {
        encoder.set_color(png::ColorType::Rgb);
    }
    encoder.set_depth(png::BitDepth::Eight);
    let encoded = (|| -> Result<(), String> {
        let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
        writer
            .write_image_data(&image)
            .map_err(|error| error.to_string())
    })();
    if let Err(error) = encoded {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }
    fs::rename(&temp_path, &output).map_err(|error| {
        let _ = fs::remove_file(&temp_path);
        error.to_string()
    })?;

    // Bound cache growth: previews are regenerable on demand.
    if let Some(cutoff) =
        std::time::SystemTime::now().checked_sub(std::time::Duration::from_secs(30 * 24 * 3600))
        && let Ok(entries) = fs::read_dir(&directory)
    {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("webp-")
                && name.ends_with(".png")
                && entry
                    .metadata()
                    .ok()
                    .and_then(|metadata| metadata.modified().ok())
                    .is_some_and(|modified| modified < cutoff)
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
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

    #[test]
    fn non_regular_and_missing_files_are_rejected() {
        assert!(webp_preview(Path::new("/nonexistent/aperture-nope.webp")).is_err());
        assert!(webp_preview(Path::new("/dev/null")).is_err());
    }
}
