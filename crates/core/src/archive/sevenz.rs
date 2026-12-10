use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;

use sevenz_rust2::{ArchiveEntry as SevenZEntry, ArchiveReader, Error as SevenZError};

use crate::archive::path::{
    create_regular_file, ensure_directory, prepare_parent, safe_relative_path,
};
use crate::archive::{
    ArchiveEntry, ArchiveFormat, ArchiveInfo, ExtractReport, MAX_ENTRIES, MAX_TOTAL_BYTES,
    enforce_limits, nt_time_to_system_time, password_or_empty,
};
use crate::error::ArchiveError;

pub fn list(path: &Path, password: Option<&str>) -> Result<ArchiveInfo, ArchiveError> {
    let reader = ArchiveReader::open(path, password_or_empty(password)).map_err(map_error)?;
    let archive = reader.archive();
    let entries: Vec<ArchiveEntry> = archive
        .files
        .iter()
        .map(|entry| {
            let mut item = ArchiveEntry::from_raw(&entry.name);
            item.is_dir = entry.is_directory();
            item.is_symlink = is_symlink_entry(entry);
            item.mode = unix_mode(entry);
            item.size = if item.is_dir { 0 } else { entry.size() };
            item.compressed_size = Some(entry.compressed_size);
            item.modified = if entry.has_last_modified_date {
                nt_time_to_system_time(entry.last_modified_date())
            } else {
                None
            };
            item
        })
        .collect();

    enforce_limits(&entries)?;
    Ok(ArchiveInfo::new(path, ArchiveFormat::SevenZ, entries))
}

pub fn extract(
    path: &Path,
    destination: &Path,
    password: Option<&str>,
) -> Result<ExtractReport, ArchiveError> {
    let mut reader = ArchiveReader::open(path, password_or_empty(password)).map_err(map_error)?;
    fs::create_dir_all(destination).map_err(|error| ArchiveError::io(destination, error))?;
    let root =
        fs::canonicalize(destination).map_err(|error| ArchiveError::io(destination, error))?;
    let mut report = ExtractReport::new(destination);
    let mut failure: Option<ArchiveError> = None;
    let mut seen: HashSet<std::path::PathBuf> = HashSet::new();

    // Declared-size budget before writing anything.
    {
        let files = &reader.archive().files;
        if files.len() > MAX_ENTRIES {
            return Err(ArchiveError::Corrupt(format!(
                "archive has more than {MAX_ENTRIES} entries"
            )));
        }
        let declared: u64 = files.iter().fold(0u64, |total, entry| {
            total.saturating_add(if entry.is_directory() {
                0
            } else {
                entry.size()
            })
        });
        if declared > MAX_TOTAL_BYTES {
            return Err(ArchiveError::Corrupt(format!(
                "archive expands to more than {MAX_TOTAL_BYTES} bytes"
            )));
        }
    }

    let result = reader.for_each_entries(|entry, data| {
        if failure.is_some() {
            return Ok(false);
        }
        match extract_entry(entry, data, destination, &root, &mut report, &mut seen) {
            Ok(()) => Ok(true),
            Err(error) => {
                failure = Some(error);
                Ok(false)
            }
        }
    });

    if let Some(error) = failure {
        return Err(error);
    }
    result.map_err(map_error)?;
    Ok(report)
}

fn extract_entry(
    entry: &SevenZEntry,
    data: &mut dyn io::Read,
    destination: &Path,
    root: &Path,
    report: &mut ExtractReport,
    seen: &mut HashSet<std::path::PathBuf>,
) -> Result<(), ArchiveError> {
    if entry.is_anti_item {
        return Ok(());
    }

    let relative = safe_relative_path(&entry.name)?;
    if relative.as_os_str().is_empty() {
        return Ok(());
    }
    let out_path = root.join(&relative);

    if entry.is_directory() {
        if !seen.insert(relative.clone()) {
            return Ok(());
        }
        prepare_parent(root, &out_path)?;
        ensure_directory(&out_path)?;
        report.folders += 1;
        return Ok(());
    }

    if !seen.insert(relative.clone()) {
        report
            .skipped
            .push(format!("{} (duplicate entry)", relative.display()));
        return Ok(());
    }

    // A Unix symlink in a 7z would previously extract as a regular file
    // containing the target text. Skip it explicitly instead: creating
    // links safely needs the deferred, chain-validated handling ZIP has,
    // and silently writing target text as a file is wrong either way.
    if is_symlink_entry(entry) {
        report
            .skipped
            .push(format!("{} (symlink not extracted)", relative.display()));
        return Ok(());
    }

    prepare_parent(root, &out_path)?;
    let mut output = create_regular_file(&out_path)?;
    let remaining = MAX_TOTAL_BYTES.saturating_sub(report.bytes);
    let bytes = copy_limited(data, &mut output, remaining + 1)
        .map_err(|error| ArchiveError::io(&out_path, error))?;
    drop(output);
    if bytes > remaining {
        let _ = fs::remove_file(&out_path);
        return Err(ArchiveError::Corrupt(format!(
            "entry {} exceeds the maximum extractable size",
            relative.display()
        )));
    }
    report.files += 1;
    report.bytes = report.bytes.saturating_add(bytes);
    let _ = destination;
    Ok(())
}

/// Copy at most `limit` bytes; returns `limit` once the cap is hit (the
/// caller treats a full cap with more remaining as an error and removes
/// the partial file).
fn copy_limited(
    reader: &mut dyn io::Read,
    writer: &mut dyn io::Write,
    limit: u64,
) -> io::Result<u64> {
    let mut total: u64 = 0;
    let mut buffer = [0u8; 8192];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 || total >= limit {
            break;
        }
        let allowed = ((limit - total) as usize).min(read);
        writer.write_all(&buffer[..allowed])?;
        total += allowed as u64;
    }
    Ok(total)
}

/// The Unix mode stored in the high half of a 7z entry's external
/// attributes, when present.
fn unix_mode(entry: &SevenZEntry) -> Option<u32> {
    if entry.has_windows_attributes {
        let mode = (entry.windows_attributes >> 16) & 0xFFFF;
        if mode != 0 {
            return Some(mode);
        }
    }
    None
}

fn is_symlink_entry(entry: &SevenZEntry) -> bool {
    if entry.has_windows_attributes && entry.windows_attributes & 0x400 != 0 {
        return true; // FILE_ATTRIBUTE_REPARSE_POINT
    }
    unix_mode(entry).is_some_and(|mode| mode & 0o170000 == 0o120000)
}

fn map_error(error: SevenZError) -> ArchiveError {
    match error {
        SevenZError::PasswordRequired => ArchiveError::PasswordRequired,
        SevenZError::MaybeBadPassword(_) => ArchiveError::WrongPassword,
        SevenZError::UnsupportedCompressionMethod(method) => ArchiveError::Unsupported(method),
        SevenZError::Unsupported(message) => ArchiveError::Unsupported(message.into_owned()),
        SevenZError::Io(error, context) => {
            if context.is_empty() {
                ArchiveError::Io(error.to_string())
            } else {
                ArchiveError::Io(format!("{context}: {error}"))
            }
        }
        SevenZError::FileOpen(error, path) => ArchiveError::Io(format!("{path}: {error}")),
        SevenZError::FileNotFound => ArchiveError::Io("file not found".into()),
        SevenZError::BadSignature(_)
        | SevenZError::UnsupportedVersion { .. }
        | SevenZError::ChecksumVerificationFailed
        | SevenZError::NextHeaderCrcMismatch
        | SevenZError::Other(_)
        | SevenZError::BadTerminatedStreamsInfo(_)
        | SevenZError::BadTerminatedUnpackInfo
        | SevenZError::BadTerminatedPackInfo(_)
        | SevenZError::BadTerminatedSubStreamsInfo
        | SevenZError::BadTerminatedHeader(_)
        | SevenZError::ExternalUnsupported
        | SevenZError::MaxMemLimited { .. } => ArchiveError::Corrupt(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    #[test]
    fn corrupt_archive_is_reported_without_panicking() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("broken.7z");
        let mut file = File::create(&archive).unwrap();
        file.write_all(b"not a 7z archive").unwrap();
        drop(file);

        let error = list(&archive, None).unwrap_err();
        assert!(matches!(error, ArchiveError::Corrupt(_)));
    }
}
