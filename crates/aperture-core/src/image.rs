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
    let size = fs::metadata(path).ok()?.len();
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !is_image_extension(&extension) {
        return None;
    }

    let format = format_name(&extension);
    let dimensions = imagesize::size(path).ok();
    let (width, height) = dimensions
        .map(|size| (size.width as u32, size.height as u32))
        .unwrap_or((0, 0));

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
        .filter(|entry| {
            entry
                .file_type()
                .map(|kind| kind.is_file())
                .unwrap_or(false)
        })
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
