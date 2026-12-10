use std::fs;
use std::path::{Path, PathBuf};

use crate::entry::{human_size, is_image_extension};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub size: u64,
    pub label: String,
}

/// Read image dimensions from the header without decoding pixels.
pub fn info(path: &Path) -> Option<ImageInfo> {
    let metadata = fs::metadata(path).ok()?;
    // Opening a FIFO/device here would block the calling worker.
    if !metadata.is_file() {
        return None;
    }
    let size = metadata.len();
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !is_image_extension(&extension) {
        return None;
    }

    // A corrupt or headerless file is not an image with unknown size:
    // report None so callers show their fallback instead of "PNG · 0 × 0".
    let dimensions = imagesize::size(path).ok()?;
    let width = u32::try_from(dimensions.width).unwrap_or(u32::MAX);
    let height = u32::try_from(dimensions.height).unwrap_or(u32::MAX);
    // Trust the content over the extension when the magic bytes are
    // recognized (JPEG bytes in a .png file are JPEG).
    let format = sniff_format(path)
        .map(str::to_string)
        .unwrap_or_else(|| format_name(&extension));

    let label = if width > 0 && height > 0 {
        format!("{format} · {width} × {height} · {}", human_size(size))
    } else {
        format!("{format} · {}", human_size(size))
    };

    Some(ImageInfo {
        width,
        height,
        format,
        size,
        label,
    })
}

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| is_image_extension(&ext.to_ascii_lowercase()))
        .unwrap_or(false)
}

/// Images in a directory, natural-sorted by name.
pub fn images_in_directory(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut images: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        // `path.is_file()` follows symlinks, so a symlink to an image is
        // navigable like the image itself (file_type() would say symlink).
        .filter(|entry| entry.path().is_file())
        .map(|entry| entry.path())
        .filter(|path| is_image(path))
        .filter(|path| {
            path.file_name()
                .map(|name| !name.to_string_lossy().starts_with('.'))
                .unwrap_or(false)
        })
        .collect();
    images.sort_by(|a, b| {
        let a = a.file_name().unwrap_or_default().to_string_lossy();
        let b = b.file_name().unwrap_or_default().to_string_lossy();
        natord::compare(&a.to_lowercase(), &b.to_lowercase())
    });
    images
}

/// Identify common raster formats by magic bytes. Returns the display
/// name used by [`format_name`], or None for formats identified by
/// extension alone (SVG and friends).
fn sniff_format(path: &Path) -> Option<&'static str> {
    use std::io::Read;
    let mut head = [0u8; 16];
    fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    Some(match &head {
        [0xFF, 0xD8, 0xFF, ..] => "JPEG",
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, ..] => "PNG",
        [b'G', b'I', b'F', b'8', ..] => "GIF",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "WebP",
        [b'B', b'M', ..] => "BMP",
        [0x00, 0x00, 0x01, 0x00, ..] => "ICO",
        [b'q', b'o', b'i', b'f', ..] => "QOI",
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => "TIFF",
        _ => {
            // AVIF/HEIF: `ftyp` box with an avif/avis/heic brand.
            let brand = &head[8..12];
            if &head[4..8] == b"ftyp" && (brand == b"avif" || brand == b"avis") {
                "AVIF"
            } else if &head[4..8] == b"ftyp"
                && matches!(brand, b"heic" | b"heix" | b"hevc" | b"mif1")
            {
                "HEIF"
            } else {
                return None;
            }
        }
    })
}

fn format_name(extension: &str) -> String {
    match extension {
        "jpg" | "jpeg" | "jpe" => "JPEG".into(),
        "png" => "PNG".into(),
        "gif" => "GIF".into(),
        "webp" => "WebP".into(),
        "svg" | "svgz" => "SVG".into(),
        "tif" | "tiff" => "TIFF".into(),
        "avif" => "AVIF".into(),
        "heic" | "heif" => "HEIF".into(),
        "ico" => "ICO".into(),
        "bmp" => "BMP".into(),
        "qoi" => "QOI".into(),
        "jxl" => "JPEG XL".into(),
        other => other.to_ascii_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_extensions_are_recognized() {
        assert!(is_image(Path::new("photo.PNG")));
        assert!(is_image(Path::new("scan.jpeg")));
        assert!(!is_image(Path::new("notes.txt")));
        assert!(!is_image(Path::new("archive.zip")));
    }

    #[test]
    fn image_listing_is_natural_sorted() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["photo10.png", "photo2.png", "photo1.png", "notes.txt"] {
            fs::write(dir.path().join(name), b"").unwrap();
        }
        let images = images_in_directory(dir.path());
        assert_eq!(
            images
                .iter()
                .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            ["photo1.png", "photo2.png", "photo10.png"]
        );
    }
}
