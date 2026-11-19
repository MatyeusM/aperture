use std::fs::{self, File};
use std::io;
use std::path::Path;

use sevenz_rust2::{ArchiveEntry as SevenZEntry, ArchiveReader, Error as SevenZError};

use crate::archive::path::{prepare_parent, safe_relative_path};
use crate::archive::{
    ArchiveEntry, ArchiveFormat, ArchiveInfo, ExtractReport, nt_time_to_system_time,
    password_or_empty,
};
use crate::error::ArchiveError;

pub fn list(path: &Path, password: Option<&str>) -> Result<ArchiveInfo, ArchiveError> {
    let reader = ArchiveReader::open(path, password_or_empty(password)).map_err(map_error)?;
    let archive = reader.archive();
    let entries = archive
        .files
        .iter()
        .map(|entry| {
            let mut item = ArchiveEntry::from_raw(&entry.name);
            item.is_dir = entry.is_directory();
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

    let result = reader.for_each_entries(|entry, data| {
        if failure.is_some() {
            return Ok(false);
        }
        match extract_entry(entry, data, destination, &root, &mut report) {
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
) -> Result<(), ArchiveError> {
    if entry.is_anti_item {
        return Ok(());
    }

    let relative = safe_relative_path(&entry.name)?;
    if relative.as_os_str().is_empty() {
        return Ok(());
    }
    let out_path = destination.join(&relative);

    if entry.is_directory() {
        prepare_parent(root, &out_path)?;
        fs::create_dir_all(&out_path).map_err(|error| ArchiveError::io(&out_path, error))?;
        report.folders += 1;
        return Ok(());
    }

    prepare_parent(root, &out_path)?;
    let mut output = File::create(&out_path).map_err(|error| ArchiveError::io(&out_path, error))?;
    let bytes = io::copy(data, &mut output).map_err(|error| ArchiveError::io(&out_path, error))?;
    report.files += 1;
    report.bytes = report.bytes.saturating_add(bytes);
    Ok(())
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
        SevenZError::FileNotFound => ArchiveError::Corrupt("file not found".into()),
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
