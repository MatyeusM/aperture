mod preflight;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::ArchiveError;
use crate::path::{
    create_regular_file, create_symlink, ensure_directory, prepare_parent,
    resolve_symlink_target_with_links, safe_relative_path,
};
use crate::{
    ArchiveEntry, ArchiveFormat, ArchiveInfo, ExtractReport, MAX_ENTRIES, MAX_SYMLINK_TARGET_BYTES,
    MAX_TOTAL_BYTES, enforce_limits, zip_time_to_system_time,
};

pub fn list(path: &Path, format: ArchiveFormat) -> Result<ArchiveInfo, ArchiveError> {
    let file = File::open(path).map_err(|error| ArchiveError::io(path, error))?;
    let mut archive = zip::ZipArchive::new(file)?;
    if archive.len() > MAX_ENTRIES {
        return Err(ArchiveError::Corrupt(format!(
            "archive has more than {MAX_ENTRIES} entries"
        )));
    }
    let mut entries = Vec::with_capacity(archive.len());

    for index in 0..archive.len() {
        // `by_index_raw` reads metadata only; encrypted entries still list.
        let file = archive.by_index_raw(index)?;
        let (raw, name_is_utf8) = match file.name() {
            Ok(name) => (name.into_owned(), true),
            Err(_) => (String::from_utf8_lossy(file.name_raw()).into_owned(), false),
        };
        let mut entry = ArchiveEntry::from_raw(&raw);
        // Non-UTF-8 names display lossily but cannot be extracted by the
        // path we checked; never present them as safe.
        entry.safe &= name_is_utf8;
        entry.is_dir = file.is_dir();
        entry.is_symlink = file.is_symlink();
        entry.size = file.size();
        entry.compressed_size = Some(file.compressed_size());
        entry.modified = file.last_modified().and_then(zip_time_to_system_time);
        entry.encrypted = file.encrypted();
        entry.mode = file.unix_mode();
        entries.push(entry);
    }

    enforce_limits(&entries)?;
    Ok(ArchiveInfo::new(path, format, entries))
}

/// Write `sources` (files and folder trees) into a new ZIP archive.
/// Symlinks are skipped rather than followed or stored. Duplicate
/// archive names (same-named sources from different places) are
/// uniquified with a ` (2)` suffix instead of overwriting.
pub fn create_archive(sources: &[PathBuf], destination: &Path) -> Result<(), ArchiveError> {
    let file = File::create(destination).map_err(|error| ArchiveError::io(destination, error))?;
    let mut writer = zip::ZipWriter::new(file);
    let mut seen: HashSet<String> = HashSet::new();
    for source in sources {
        let Some(base) = source
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            continue;
        };
        add_path(&mut writer, source, &base, &mut seen)?;
    }
    writer.finish()?;
    Ok(())
}

fn unique_arc(arc: &str, seen: &HashSet<String>) -> String {
    if !seen.contains(arc) {
        return arc.to_string();
    }
    for index in 2.. {
        let candidate = format!("{arc} ({index})");
        if !seen.contains(&candidate) {
            return candidate;
        }
    }
    unreachable!()
}

fn add_path(
    writer: &mut zip::ZipWriter<File>,
    path: &Path,
    arc: &str,
    seen: &mut HashSet<String>,
) -> Result<(), ArchiveError> {
    use std::io::Write as _;

    let metadata = fs::symlink_metadata(path).map_err(|error| ArchiveError::io(path, error))?;
    if metadata.file_type().is_symlink() {
        return Ok(());
    }
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    #[cfg(unix)]
    let options = {
        use std::os::unix::fs::PermissionsExt;
        options.unix_permissions(metadata.permissions().mode() & 0o777)
    };
    if metadata.is_dir() {
        let base_arc = unique_arc(arc, seen);
        let dir_arc = format!("{base_arc}/");
        seen.insert(dir_arc.clone());
        writer.add_directory(&dir_arc, options)?;
        let mut entries: Vec<_> = fs::read_dir(path)
            .map_err(|error| ArchiveError::io(path, error))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| ArchiveError::io(path, error))?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let child_arc = format!("{}/{}", base_arc, entry.file_name().to_string_lossy());
            add_path(writer, &entry.path(), &child_arc, seen)?;
        }
        writer
            .flush()
            .map_err(|error| ArchiveError::io(path, error))?;
    } else if metadata.is_file() {
        let arc = unique_arc(arc, seen);
        seen.insert(arc.clone());
        writer.start_file(&arc, options)?;
        let mut input = File::open(path).map_err(|error| ArchiveError::io(path, error))?;
        io::copy(&mut input, &mut *writer).map_err(|error| ArchiveError::io(path, error))?;
        writer
            .flush()
            .map_err(|error| ArchiveError::io(path, error))?;
    }
    Ok(())
}

pub fn extract(
    path: &Path,
    destination: &Path,
    password: Option<&str>,
) -> Result<ExtractReport, ArchiveError> {
    extract_impl(path, Some(destination), password)
}

pub(super) fn extract_impl(
    path: &Path,
    destination: Option<&Path>,
    password: Option<&str>,
) -> Result<ExtractReport, ArchiveError> {
    let file = File::open(path).map_err(|error| ArchiveError::io(path, error))?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut symlinks: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    let prefix = preflight::check(&mut archive, password)?.filter(|_| destination.is_none());
    let output;
    let destination = if let Some(dest) = destination {
        fs::create_dir_all(dest).map_err(|error| ArchiveError::io(dest, error))?;
        dest
    } else {
        output = match &prefix {
            Some(name) => super::extract::unique_extract_path(&path.with_file_name(name)),
            None => crate::default_extract_dir(path),
        };
        fs::create_dir(&output).map_err(|error| ArchiveError::io(&output, error))?;
        &output
    };
    let root =
        fs::canonicalize(destination).map_err(|error| ArchiveError::io(destination, error))?;
    let mut report = ExtractReport::new(destination);
    if prefix.is_some() {
        report.folders += 1;
    }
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
        // Strip only after validation so symlink checks use the final boundary.
        let relative = match &prefix {
            Some(name) if !relative.as_os_str().is_empty() => relative
                .strip_prefix(name)
                .map_err(|_| ArchiveError::UnsafePath(raw.clone()))?
                .to_owned(),
            _ => relative,
        };
        if relative.as_os_str().is_empty() {
            continue;
        }

        let out_path = root.join(&relative);

        if file.is_dir() {
            if !seen.insert(relative.clone()) {
                continue;
            }
            prepare_parent(&root, &out_path)?;
            ensure_directory(&out_path)?;
            report.folders += 1;
            continue;
        }

        // Duplicate entries (same normalized destination) must not
        // silently overwrite an earlier entry's data.
        if !seen.insert(relative.clone()) {
            report
                .skipped
                .push(format!("{} (duplicate entry)", relative.display()));
            continue;
        }

        if file.is_symlink() {
            if file.size() > MAX_SYMLINK_TARGET_BYTES {
                report
                    .skipped
                    .push(format!("{} (symlink target too large)", relative.display()));
                continue;
            }
            let mut bytes = Vec::new();
            file.by_ref()
                .take(MAX_SYMLINK_TARGET_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|error| ArchiveError::io(&out_path, error))?;
            match String::from_utf8(bytes) {
                Ok(target)
                    if !target.is_empty() && (target.len() as u64) <= MAX_SYMLINK_TARGET_BYTES =>
                {
                    // Backslash targets are Windows-style separators; store
                    // the normalized target so validation and the created
                    // link agree on Unix.
                    symlinks.push((relative, PathBuf::from(target.replace('\\', "/"))));
                }
                _ => report
                    .skipped
                    .push(format!("{} (unreadable symlink)", relative.display())),
            }
            continue;
        }

        prepare_parent(&root, &out_path)?;
        let mut output = create_regular_file(&out_path)?;
        let remaining = MAX_TOTAL_BYTES.saturating_sub(report.bytes);
        let copied = io::copy(&mut file.by_ref().take(remaining + 1), &mut output)
            .map_err(|error| ArchiveError::io(&out_path, error))?;
        drop(output);
        if copied > remaining {
            let _ = fs::remove_file(&out_path);
            return Err(ArchiveError::Corrupt(format!(
                "entry {} exceeds the maximum extractable size",
                relative.display()
            )));
        }
        report.bytes += copied;
        report.files += 1;

        #[cfg(unix)]
        if let Some(mode) = file.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            if let Err(error) =
                fs::set_permissions(&out_path, fs::Permissions::from_mode(mode & 0o777))
            {
                report.skipped.push(format!(
                    "{} (could not set permissions: {error})",
                    relative.display()
                ));
            }
        }
    }

    // Symlinks are created only after every regular file. Otherwise an entry
    // like `dir -> /etc` followed by `dir/passwd` could escape the root.
    // Validation expands other archived links the target traverses, so
    // chains (`d -> .`, `evil -> d/../outside`) cannot escape lexically.
    let links: HashMap<PathBuf, PathBuf> = symlinks.iter().cloned().collect();
    for (relative, target) in symlinks {
        if resolve_symlink_target_with_links(&relative, &target, &links).is_none() {
            report
                .skipped
                .push(format!("{} (escaping symlink)", relative.display()));
            continue;
        }
        let link_path = root.join(&relative);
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
    fn creates_and_roundtrips_an_archive() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("myfolder");
        fs::create_dir_all(folder.join("sub")).unwrap();
        fs::write(folder.join("a.txt"), b"alpha").unwrap();
        fs::write(folder.join("sub/b.txt"), b"beta").unwrap();
        let lone = dir.path().join("lone.txt");
        fs::write(&lone, b"lone").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(folder.join("a.txt"), folder.join("link.txt")).unwrap();

        let archive = dir.path().join("out.zip");
        create_archive(&[folder.clone(), lone], &archive).unwrap();

        let info = list(&archive, ArchiveFormat::Zip).unwrap();
        let names: Vec<&str> = info.entries.iter().map(|e| e.path.as_str()).collect();
        assert!(names.contains(&"myfolder/a.txt"), "{names:?}");
        assert!(names.contains(&"myfolder/sub/b.txt"), "{names:?}");
        assert!(names.contains(&"lone.txt"), "{names:?}");
        // Symlinks are skipped, not stored or followed.
        assert!(!names.iter().any(|n| n.contains("link.txt")), "{names:?}");

        let destination = dir.path().join("roundtrip");
        let report = extract(&archive, &destination, None).unwrap();
        assert_eq!(report.files, 3);
        assert_eq!(
            fs::read_to_string(destination.join("myfolder/a.txt")).unwrap(),
            "alpha"
        );
        assert_eq!(
            fs::read_to_string(destination.join("myfolder/sub/b.txt")).unwrap(),
            "beta"
        );
        assert_eq!(
            fs::read_to_string(destination.join("lone.txt")).unwrap(),
            "lone"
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

    #[cfg(unix)]
    #[test]
    fn extract_here_confines_links_to_the_single_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("alpha.zip");
        let mut writer = ZipWriter::new(File::create(&path).unwrap());
        writer
            .add_symlink("beta/escape", "../sibling", SimpleFileOptions::default())
            .unwrap();
        writer.finish().unwrap();
        let report = crate::extract_here(&path).unwrap();
        assert_eq!(report.skipped.len(), 1);
        assert!(fs::symlink_metadata(dir.path().join("beta/escape")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_chain_cannot_escape() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("chain.zip");
        let file = File::create(&archive).unwrap();
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        writer.add_symlink("d", ".", options).unwrap();
        writer
            .add_symlink("evil", "d/../sibling.txt", options)
            .unwrap();
        writer.finish().unwrap();

        let destination = dir.path().join("out");
        let report = extract(&archive, &destination, None).unwrap();
        assert!(
            fs::symlink_metadata(destination.join("evil")).is_err(),
            "chained escaping symlink must not be created"
        );
        assert!(
            report.skipped.iter().any(|entry| entry.contains("evil")),
            "skipped should name the escaping link: {report:?}",
            report = report.skipped
        );
    }

    #[test]
    fn extraction_does_not_follow_preexisting_final_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("victim.txt");
        std::fs::write(&victim, b"precious").unwrap();
        let destination = dir.path().join("out");
        std::fs::create_dir(&destination).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&victim, destination.join("a.txt")).unwrap();

        let archive = dir.path().join("test.zip");
        make_zip(&archive, &[("a.txt", b"evil")]);
        let report = extract(&archive, &destination, None).unwrap();
        assert_eq!(report.files, 1);
        assert_eq!(std::fs::read(&victim).unwrap(), b"precious");
        assert_eq!(std::fs::read(destination.join("a.txt")).unwrap(), b"evil");
    }

    #[test]
    fn renamed_zip_is_detected_by_content() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("payload.rar");
        make_zip(&archive, &[("hello.txt", b"hi")]);
        let info = crate::list(&archive, None).unwrap();
        assert_eq!(info.format, ArchiveFormat::Zip);
        assert_eq!(info.file_count, 1);
    }
}
