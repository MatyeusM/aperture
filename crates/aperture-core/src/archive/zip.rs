use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::archive::path::{
    create_symlink, prepare_parent, resolve_symlink_target, safe_relative_path,
};
use crate::archive::{
    ArchiveEntry, ArchiveFormat, ArchiveInfo, ExtractReport, zip_time_to_system_time,
};
use crate::error::ArchiveError;

pub fn list(path: &Path, format: ArchiveFormat) -> Result<ArchiveInfo, ArchiveError> {
    let file = File::open(path).map_err(|error| ArchiveError::io(path, error))?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut entries = Vec::with_capacity(archive.len());

    for index in 0..archive.len() {
        // `by_index_raw` reads metadata only; encrypted entries still list.
        let file = archive.by_index_raw(index)?;
        let raw = match file.name() {
            Ok(name) => name.into_owned(),
            Err(_) => String::from_utf8_lossy(file.name_raw()).into_owned(),
        };
        let mut entry = ArchiveEntry::from_raw(&raw);
        entry.is_dir = file.is_dir();
        entry.is_symlink = file.is_symlink();
        entry.size = file.size();
        entry.compressed_size = Some(file.compressed_size());
        entry.modified = file.last_modified().and_then(zip_time_to_system_time);
        entry.encrypted = file.encrypted();
        entry.mode = file.unix_mode();
        entries.push(entry);
    }

    Ok(ArchiveInfo::new(path, format, entries))
}

pub fn extract(
    path: &Path,
    destination: &Path,
    password: Option<&str>,
) -> Result<ExtractReport, ArchiveError> {
    let file = File::open(path).map_err(|error| ArchiveError::io(path, error))?;
    let mut archive = zip::ZipArchive::new(file)?;
    fs::create_dir_all(destination).map_err(|error| ArchiveError::io(destination, error))?;
    let root =
        fs::canonicalize(destination).map_err(|error| ArchiveError::io(destination, error))?;
    let mut report = ExtractReport::new(destination);
    let mut symlinks: Vec<(PathBuf, PathBuf)> = Vec::new();

    for index in 0..archive.len() {
        let encrypted = archive.by_index_raw(index)?.encrypted();
        let mut file = if encrypted {
            let password = password
                .filter(|password| !password.is_empty())
                .ok_or(ArchiveError::PasswordRequired)?;
            archive
                .by_index_decrypt(index, password.as_bytes())
                .map_err(map_password_error)?
        } else {
            archive.by_index(index)?
        };

        let raw = match file.name() {
            Ok(name) => name.into_owned(),
            Err(_) => {
                return Err(ArchiveError::UnsafePath(
                    String::from_utf8_lossy(file.name_raw()).into_owned(),
                ));
            }
        };

        // `enclosed_name` is the zip crate's traversal guard. Our own check is
        // stricter (it also rejects `a/../b`), so both are used.
        if file.enclosed_name().is_none() {
            return Err(ArchiveError::UnsafePath(raw));
        }
        let relative = safe_relative_path(&raw)?;
        if relative.as_os_str().is_empty() {
            continue;
        }

        let out_path = destination.join(&relative);

        if file.is_dir() {
            prepare_parent(&root, &out_path)?;
            fs::create_dir_all(&out_path).map_err(|error| ArchiveError::io(&out_path, error))?;
            report.folders += 1;
            continue;
        }

        if file.is_symlink() {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)
                .map_err(|error| ArchiveError::io(&out_path, error))?;
            match String::from_utf8(bytes) {
                Ok(target) if !target.is_empty() => {
                    symlinks.push((relative, PathBuf::from(target)));
                }
                _ => report
                    .skipped
                    .push(format!("{} (unreadable symlink)", relative.display())),
            }
            continue;
        }

        prepare_parent(&root, &out_path)?;
        let mut output =
            File::create(&out_path).map_err(|error| ArchiveError::io(&out_path, error))?;
        report.bytes +=
            io::copy(&mut file, &mut output).map_err(|error| ArchiveError::io(&out_path, error))?;
        report.files += 1;

        #[cfg(unix)]
        if let Some(mode) = file.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&out_path, fs::Permissions::from_mode(mode & 0o777));
        }
    }

    // Symlinks are created only after every regular file. Otherwise an entry
    // like `dir -> /etc` followed by `dir/passwd` could escape the root.
    for (relative, target) in symlinks {
        if resolve_symlink_target(&relative, &target).is_none() {
            report
                .skipped
                .push(format!("{} (escaping symlink)", relative.display()));
            continue;
        }
        let link_path = destination.join(&relative);
        if fs::symlink_metadata(&link_path).is_ok() {
            report
                .skipped
                .push(format!("{} (already exists)", relative.display()));
            continue;
        }
        prepare_parent(&root, &link_path)?;
        match create_symlink(&link_path, &target) {
            Ok(()) => report.files += 1,
            Err(ArchiveError::Unsupported(_)) => report
                .skipped
                .push(format!("{} (symlink unsupported)", relative.display())),
            Err(error) => return Err(error),
        }
    }

    Ok(report)
}

fn map_password_error(error: zip::result::ZipError) -> ArchiveError {
    match error {
        zip::result::ZipError::InvalidPassword => ArchiveError::WrongPassword,
        other => other.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).unwrap();
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for (name, data) in entries {
            if name.ends_with('/') {
                writer.add_directory(*name, options).unwrap();
            } else {
                writer.start_file(*name, options).unwrap();
                writer.write_all(data).unwrap();
            }
        }
        writer.finish().unwrap();
    }

    #[test]
    fn lists_and_extracts_a_zip() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("test.zip");
        make_zip(
            &archive,
            &[
                ("folder/", b""),
                ("folder/hello.txt", b"hello"),
                ("root.txt", b"world"),
            ],
        );

        let info = list(&archive, ArchiveFormat::Zip).unwrap();
        assert_eq!(info.file_count, 2);
        assert_eq!(info.folder_count, 1);
        assert_eq!(info.total_size, 10);
        assert!(info.entries.iter().all(|entry| entry.safe));

        let destination = dir.path().join("out");
        let report = extract(&archive, &destination, None).unwrap();
        assert_eq!(report.files, 2);
        assert_eq!(report.folders, 1);
        assert_eq!(
            fs::read_to_string(destination.join("folder/hello.txt")).unwrap(),
            "hello"
        );
        assert_eq!(
            fs::read_to_string(destination.join("root.txt")).unwrap(),
            "world"
        );
    }

    #[test]
    fn rejects_traversal_entries() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("evil.zip");
        make_zip(&archive, &[("../escape.txt", b"nope")]);

        let info = list(&archive, ArchiveFormat::Zip).unwrap();
        assert_eq!(info.unsafe_entries, 1);
        assert!(!info.entries[0].safe);

        let destination = dir.path().join("out");
        let error = extract(&archive, &destination, None).unwrap_err();
        assert!(matches!(error, ArchiveError::UnsafePath(_)));
        assert!(!dir.path().join("escape.txt").exists());
    }

    #[cfg(unix)]
    #[test]
    fn extracts_safe_symlinks_and_skips_escaping_ones() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("target.txt"), b"target").unwrap();
        symlink("target.txt", source.join("good-link")).unwrap();
        symlink("/etc/passwd", source.join("bad-link")).unwrap();

        let archive = dir.path().join("links.zip");
        let file = File::create(&archive).unwrap();
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        writer.start_file("target.txt", options).unwrap();
        writer.write_all(b"target").unwrap();
        writer
            .add_symlink("good-link", "target.txt", options)
            .unwrap();
        writer
            .add_symlink("bad-link", "/etc/passwd", options)
            .unwrap();
        writer.finish().unwrap();

        let destination = dir.path().join("out");
        let report = extract(&archive, &destination, None).unwrap();
        assert_eq!(report.files, 2);
        assert_eq!(report.skipped.len(), 1);
        assert_eq!(
            fs::read_link(destination.join("good-link")).unwrap(),
            Path::new("target.txt")
        );
        assert!(fs::symlink_metadata(destination.join("bad-link")).is_err());
    }
}
