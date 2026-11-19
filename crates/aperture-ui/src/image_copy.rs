//! Copy an image to the Wayland clipboard as PNG.

use std::fs;
use std::path::Path;
use std::process::Command;

use aperture_core::error::FsError;

use crate::shared::set_clipboard_bytes;

pub fn copy_image(path: &Path) -> Result<(), FsError> {
    let bytes = png_bytes(path)?;
    set_clipboard_bytes("image/png", &bytes);
    Ok(())
}

fn png_bytes(path: &Path) -> Result<Vec<u8>, FsError> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if extension == "png" {
        return fs::read(path).map_err(|error| FsError::io(path, error));
    }

    for tool in ["magick", "convert"] {
        if let Ok(output) = Command::new(tool).arg(path).arg("png:-").output()
            && output.status.success()
            && !output.stdout.is_empty()
        {
            return Ok(output.stdout);
        }
    }

    if let Ok(output) = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "image2pipe", "-vcodec", "png", "-"])
        .output()
        && output.status.success()
        && !output.stdout.is_empty()
    {
        return Ok(output.stdout);
    }

    Err(FsError::message(
        "Could not convert this image to PNG. Install ImageMagick or ffmpeg.",
    ))
}
