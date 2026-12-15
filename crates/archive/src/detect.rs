//! Format detection (extension + magic bytes) and listing dispatch
//! to the per-format backends.

use std::fs;
use std::path::Path;

use super::{ArchiveError, ArchiveFormat, ArchiveInfo, external, sevenz, tar, unsupported, zip};

/// The archive format for `path`, if the extension is supported.
pub fn detect(path: &Path) -> Option<ArchiveFormat> {
    ArchiveFormat::from_path(path)
}

/// Format for *opening* an archive: magic bytes win over the extension,
/// so a ZIP renamed `.rar` goes to the native ZIP handler (with its
/// symlink defenses) instead of an external content-sniffing tool, and a
/// renamed payload cannot smuggle a different parser past the listing
/// the UI showed. Falls back to the extension when no magic matches.
/// Only used on explicit open/extract paths — never during listing
/// classification, where opening every file would be wrong.
pub(super) fn detect_for_open(path: &Path) -> Option<ArchiveFormat> {
    sniff_format(path).or_else(|| detect(path))
}

fn sniff_format(path: &Path) -> Option<ArchiveFormat> {
    use std::io::Read;
    let mut head = [0u8; 512];
    let read = fs::File::open(path).ok()?.read(&mut head).ok()?;
    let head = &head[..read];
    Some(match head {
        [0x50, 0x4B, 0x03, 0x04, ..]
        | [0x50, 0x4B, 0x05, 0x06, ..]
        | [0x50, 0x4B, 0x07, 0x08, ..] => ArchiveFormat::Zip,
        [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C, ..] => ArchiveFormat::SevenZ,
        [0x52, 0x61, 0x72, 0x21, 0x1A, 0x07, 0x00, ..]
        | [0x52, 0x61, 0x72, 0x21, 0x1A, 0x07, 0x01, 0x00, ..] => ArchiveFormat::Rar,
        [0x1F, 0x8B, ..] => ArchiveFormat::TarGz,
        [0xFD, 0x37, 0x7A, 0x58, 0x5A, 0x00, ..] => ArchiveFormat::TarXz,
        [0x42, 0x5A, 0x68, ..] => ArchiveFormat::TarBz2,
        [0x28, 0xB5, 0x2F, 0xFD, ..] => ArchiveFormat::TarZst,
        _ if head.len() >= 262 && &head[257..262] == b"ustar" => ArchiveFormat::Tar,
        _ => return None,
    })
}

pub fn is_archive(path: &Path) -> bool {
    detect(path).is_some()
}

/// List an archive. Listing never writes anything.
///
/// A password is only needed for archives with encrypted headers (7z/RAR) or
/// to inspect encrypted entries; ZIP listings work without one.
pub fn list(path: &Path, password: Option<&str>) -> Result<ArchiveInfo, ArchiveError> {
    let format = detect_for_open(path).ok_or_else(|| unsupported(path))?;
    if !path.is_file() {
        return Err(ArchiveError::io(
            path,
            std::io::Error::new(std::io::ErrorKind::NotFound, "archive not found"),
        ));
    }

    match format {
        ArchiveFormat::Zip => zip::list(path, format),
        format if format.is_tar() => tar::list(path, format),
        ArchiveFormat::SevenZ => sevenz::list(path, password),
        ArchiveFormat::Rar => external::list(path, password),
        _ => Err(unsupported(path)),
    }
}
