use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::archive::path::{resolve_symlink_target, safe_relative_path};
use crate::archive::{
    ArchiveEntry, ArchiveFormat, ArchiveInfo, ExtractReport, MAX_ENTRIES, MAX_TOTAL_BYTES,
    enforce_limits,
};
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
        // Names that are not valid UTF-8, or contain backslashes, would be
        // extracted by `unpack_in` under their raw bytes while we checked
        // and display a lossy/converted name — the listed path would not
        // be the on-disk path. Mark them unsafe; extraction skips them.
        if std::str::from_utf8(&entry.path_bytes()).is_err() || raw.contains('\\') {
            item.safe = false;
        }
        item.is_dir = entry_type.is_dir();
        item.is_symlink = entry_type.is_symlink() || entry_type.is_hard_link();
        item.size = if item.is_dir { 0 } else { entry.size() };
        item.modified = header
            .mtime()
            .ok()
            .and_then(|seconds| SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds)));
        item.mode = header.mode().ok();
        entries.push(item);
        if entries.len() > MAX_ENTRIES {
            return Err(ArchiveError::Corrupt(format!(
                "archive has more than {MAX_ENTRIES} entries"
            )));
        }
    }

    enforce_limits(&entries)?;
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

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut declared_total: u64 = 0;

    for entry in archive
        .entries()
        .map_err(|error| ArchiveError::io(path, error))?
    {
        let mut entry = entry.map_err(|error| ArchiveError::io(path, error))?;
        let path_bytes = entry.path_bytes().into_owned();
        let raw = String::from_utf8_lossy(&path_bytes).into_owned();

        // Encoding divergences are skipped, not extracted under a name
        // different from the one we validated and would display.
        let clean_encoding = std::str::from_utf8(&path_bytes).is_ok()
            && !raw.contains('\\')
            && !raw.chars().any(char::is_control);
        if !clean_encoding {
            report
                .skipped
                .push(format!("{raw} (unsupported name encoding)"));
            continue;
        }

        let relative = safe_relative_path(&raw)?;
        if relative.as_os_str().is_empty() {
            continue;
        }
        if seen.len() >= MAX_ENTRIES {
            return Err(ArchiveError::Corrupt(format!(
                "archive has more than {MAX_ENTRIES} entries"
            )));
        }

        let entry_type = entry.header().entry_type();
        let is_dir = entry_type.is_dir();
        let is_symlink = entry_type.is_symlink();
        let is_hardlink = entry_type.is_hard_link();
        let is_regular = entry_type.is_file();
        if !(is_dir || is_regular || is_symlink || is_hardlink) {
            report
                .skipped
                .push(format!("{} (unsupported special file)", relative.display()));
            continue;
        }

        // `unpack_in` validates the entry's own path, but for links it
        // creates the target verbatim: an absolute or `..`-escaping
        // symlink target would be planted in the destination. Validate
        // link targets ourselves and refuse escaping ones.
        if is_symlink {
            let target_ok = matches!(entry.link_name(), Ok(Some(target)) if {
                let normalized = target.to_string_lossy().replace('\\', "/");
                !normalized.is_empty()
                    && resolve_symlink_target(&relative, Path::new(&normalized)).is_some()
            });
            if !target_ok {
                report
                    .skipped
                    .push(format!("{} (escaping symlink)", relative.display()));
                continue;
            }
        }
        if is_hardlink {
            // Hardlink targets are archive-root-relative.
            let target_ok = matches!(entry.link_name(), Ok(Some(target)) if {
                let normalized = target.to_string_lossy().replace('\\', "/");
                safe_relative_path(&normalized)
                    .is_ok_and(|path| !path.as_os_str().is_empty())
            });
            if !target_ok {
                report
                    .skipped
                    .push(format!("{} (escaping hard link)", relative.display()));
                continue;
            }
        }

        if !seen.insert(relative.clone()) {
            report
                .skipped
                .push(format!("{} (duplicate entry)", relative.display()));
            continue;
        }

        let size = entry.size();
        if !is_dir {
            declared_total = declared_total.saturating_add(size);
            if declared_total > MAX_TOTAL_BYTES {
                return Err(ArchiveError::Corrupt(format!(
                    "archive expands to more than {MAX_TOTAL_BYTES} bytes"
                )));
            }
        }

        // `unpack_in` performs the final traversal checks for regular
        // entries; link targets were validated above.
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
        // MultiGzDecoder reads concatenated members; GzDecoder would
        // silently truncate a multi-member .tar.gz after the first member.
        ArchiveFormat::TarGz => Ok(Box::new(flate2::read::MultiGzDecoder::new(file))),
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

    #[test]
    fn escaping_symlink_and_hardlink_targets_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("links.tar");
        let file = File::create(&archive).unwrap();
        let mut builder = tar::Builder::new(file);

        let mut link = tar::Header::new_gnu();
        link.set_entry_type(tar::EntryType::Symlink);
        link.set_link_name("/etc/passwd").unwrap();
        link.set_size(0);
        link.set_cksum();
        builder
            .append_data(&mut link, "link", std::io::empty())
            .unwrap();

        let mut hard = tar::Header::new_gnu();
        hard.set_entry_type(tar::EntryType::Link);
        hard.set_link_name("../../etc/passwd").unwrap();
        hard.set_size(0);
        hard.set_cksum();
        builder
            .append_data(&mut hard, "hard", std::io::empty())
            .unwrap();

        let mut regular = tar::Header::new_gnu();
        regular.set_size(2);
        regular.set_mode(0o644);
        regular.set_cksum();
        builder
            .append_data(&mut regular, "ok.txt", &b"hi"[..])
            .unwrap();
        builder.into_inner().unwrap().flush().unwrap();

        let destination = dir.path().join("out");
        let report = extract(&archive, ArchiveFormat::Tar, &destination).unwrap();
        assert_eq!(report.files, 1);
        assert_eq!(report.skipped.len(), 2);
        assert!(fs::symlink_metadata(destination.join("link")).is_err());
        assert!(fs::symlink_metadata(destination.join("hard")).is_err());
        assert_eq!(
            fs::read_to_string(destination.join("ok.txt")).unwrap(),
            "hi"
        );
    }
}
