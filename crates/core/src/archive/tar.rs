use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::archive::path::safe_relative_path;
use crate::archive::{ArchiveEntry, ArchiveFormat, ArchiveInfo, ExtractReport};
use crate::error::ArchiveError;

pub fn list(path: &Path, format: ArchiveFormat) -> Result<ArchiveInfo, ArchiveError> {
    let reader = open_reader(path, format)?;
    let mut archive = tar::Archive::new(reader);
    let mut entries = Vec::new();

    for entry in archive
        .entries()
        .map_err(|error| ArchiveError::io(path, error))?
    {
        let entry = entry.map_err(|error| ArchiveError::io(path, error))?;
        let raw = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        let header = entry.header();
        let entry_type = header.entry_type();

        let mut item = ArchiveEntry::from_raw(&raw);
        item.is_dir = entry_type.is_dir();
        item.is_symlink = entry_type.is_symlink() || entry_type.is_hard_link();
        item.size = if item.is_dir { 0 } else { entry.size() };
        item.modified = header
            .mtime()
            .ok()
            .and_then(|seconds| SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds)));
        item.mode = header.mode().ok();
        entries.push(item);
    }

    Ok(ArchiveInfo::new(path, format, entries))
}

pub fn extract(
    path: &Path,
    format: ArchiveFormat,
    destination: &Path,
) -> Result<ExtractReport, ArchiveError> {
    let reader = open_reader(path, format)?;
    let mut archive = tar::Archive::new(reader);
    let mut report = ExtractReport::new(destination);
    fs::create_dir_all(destination).map_err(|error| ArchiveError::io(destination, error))?;

    for entry in archive
        .entries()
        .map_err(|error| ArchiveError::io(path, error))?
    {
        let mut entry = entry.map_err(|error| ArchiveError::io(path, error))?;
        let raw = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        let relative = safe_relative_path(&raw)?;
        if relative.as_os_str().is_empty() {
            continue;
        }

        let is_dir = entry.header().entry_type().is_dir();
        let size = entry.size();

        // `unpack_in` performs the final traversal and symlink checks. Our
        // stricter pre-check gives a useful error before anything is written.
        let unpacked = entry
            .unpack_in(destination)
            .map_err(|error| ArchiveError::io(destination, error))?;
        if !unpacked {
            report
                .skipped
                .push(format!("{} (unsafe path)", relative.display()));
            continue;
        }

        if is_dir {
            report.folders += 1;
        } else {
            report.files += 1;
            report.bytes = report.bytes.saturating_add(size);
        }
    }

    Ok(report)
}

fn open_reader(path: &Path, format: ArchiveFormat) -> Result<Box<dyn Read>, ArchiveError> {
    let file = File::open(path).map_err(|error| ArchiveError::io(path, error))?;
    match format {
        ArchiveFormat::Tar => Ok(Box::new(file)),
        ArchiveFormat::TarGz => Ok(Box::new(flate2::read::GzDecoder::new(file))),
        ArchiveFormat::TarXz => Ok(Box::new(xz2::read::XzDecoder::new(file))),
        ArchiveFormat::TarBz2 => Ok(Box::new(bzip2::read::BzDecoder::new(file))),
        ArchiveFormat::TarZst => {
            let decoder = zstd::stream::read::Decoder::new(file)
                .map_err(|error| ArchiveError::io(path, error))?;
            Ok(Box::new(decoder))
        }
        other => Err(ArchiveError::Unsupported(format!(
            "{} is not a tar container",
            other.label()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;

    fn make_tar_gz(path: &Path) {
        let file = File::create(path).unwrap();
        let encoder = GzEncoder::new(file, Compression::default());
        let mut builder = tar::Builder::new(encoder);

        let mut header = tar::Header::new_gnu();
        header.set_size(5);
        header.set_mode(0o644);
        header.set_mtime(1_700_000_000);
        header.set_cksum();
        builder
            .append_data(&mut header, "folder/hello.txt", &b"hello"[..])
            .unwrap();

        let mut folder = tar::Header::new_gnu();
        folder.set_entry_type(tar::EntryType::Directory);
        folder.set_size(0);
        folder.set_mode(0o755);
        folder.set_cksum();
        builder
            .append_data(&mut folder, "folder", std::io::empty())
            .unwrap();

        let encoder = builder.into_inner().unwrap();
        encoder.finish().unwrap();
    }

    #[test]
    fn lists_and_extracts_tar_gz() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("test.tar.gz");
        make_tar_gz(&archive);

        let info = list(&archive, ArchiveFormat::TarGz).unwrap();
        assert_eq!(info.file_count, 1);
        assert_eq!(info.folder_count, 1);
        assert_eq!(info.total_size, 5);
        assert_eq!(info.entries[0].path, "folder");

        let destination = dir.path().join("out");
        let report = extract(&archive, ArchiveFormat::TarGz, &destination).unwrap();
        assert_eq!(report.files, 1);
        assert_eq!(report.folders, 1);
        assert_eq!(report.bytes, 5);
        assert_eq!(
            fs::read_to_string(destination.join("folder/hello.txt")).unwrap(),
            "hello"
        );
    }

    #[test]
    fn plain_tar_is_supported() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("test.tar");
        let file = File::create(&archive).unwrap();
        let mut builder = tar::Builder::new(file);
        let mut header = tar::Header::new_gnu();
        header.set_size(4);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, "a.txt", &b"data"[..])
            .unwrap();
        builder.into_inner().unwrap().flush().unwrap();

        let info = list(&archive, ArchiveFormat::Tar).unwrap();
        assert_eq!(info.file_count, 1);
        assert_eq!(info.entries[0].name, "a.txt");
    }
}
