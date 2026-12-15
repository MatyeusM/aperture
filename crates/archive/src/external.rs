//! RAR support through external tools.
//!
//! `7z` is preferred because it also gives us sizes, timestamps, and symlink
//! metadata. `unrar` is the fallback: `unrar lb` only returns names, so the
//! listing is less detailed but still safe. Extraction is always preceded by a
//! listing so unsafe paths are rejected before the external tool runs.

use std::fs;
use std::path::Path;

use crate::ArchiveError;
use crate::{ArchiveInfo, ExtractReport, enforce_limits};

mod parse;
mod tools;

use tools::{find_tool, list_with_7z, list_with_unrar, run_7z_extract, run_unrar_extract};

const SEVEN_ZIP_NAMES: [&str; 3] = ["7z", "7zz", "7za"];
const UNRAR_NAMES: [&str; 1] = ["unrar"];

pub fn list(path: &Path, password: Option<&str>) -> Result<ArchiveInfo, ArchiveError> {
    if let Some((name, tool)) = find_tool(&SEVEN_ZIP_NAMES) {
        return list_with_7z(path, &name, &tool, password);
    }
    if let Some((name, tool)) = find_tool(&UNRAR_NAMES) {
        return list_with_unrar(path, &name, &tool, password);
    }
    Err(ArchiveError::MissingTool(
        "7z or unrar (needed to open RAR archives)",
    ))
}

pub fn extract(
    path: &Path,
    destination: &Path,
    password: Option<&str>,
) -> Result<ExtractReport, ArchiveError> {
    // Listing doubles as validation: an archive with a traversal entry never
    // reaches the external extractor.
    let info = list(path, password)?;
    if let Some(unsafe_entry) = info.entries.iter().find(|entry| !entry.safe) {
        return Err(ArchiveError::UnsafePath(unsafe_entry.path.clone()));
    }
    enforce_limits(&info.entries)?;
    // The external tool creates link targets unchecked: a symlink or
    // hardlink entry can point anywhere, and the pre-listing only proves
    // names safe. Refuse link entries entirely instead of trusting the
    // tool to create them safely.
    if let Some(link) = info.entries.iter().find(|entry| entry.is_symlink) {
        return Err(ArchiveError::UnsafePath(format!(
            "{} (link entries are refused)",
            link.path
        )));
    }

    if let Some((name, tool)) = find_tool(&SEVEN_ZIP_NAMES) {
        run_7z_extract(path, destination, &name, &tool, password)?;
    } else if let Some((name, tool)) = find_tool(&UNRAR_NAMES) {
        run_unrar_extract(path, destination, &name, &tool, password)?;
    } else {
        return Err(ArchiveError::MissingTool(
            "7z or unrar (needed to extract RAR archives)",
        ));
    }

    // Do not fabricate success from the pre-listing: verify every listed
    // entry actually materialized, and report the bytes on disk.
    let mut actual_bytes: u64 = 0;
    for entry in &info.entries {
        let relative = crate::safe_relative_path(&entry.path)?;
        if relative.as_os_str().is_empty() {
            continue;
        }
        let extracted = destination.join(&relative);
        let metadata = fs::symlink_metadata(&extracted).map_err(|_| {
            ArchiveError::Corrupt(format!("extraction incomplete: {} is missing", entry.path))
        })?;
        if entry.is_dir {
            if !metadata.is_dir() {
                return Err(ArchiveError::Corrupt(format!(
                    "extraction incomplete: {} is not a folder",
                    entry.path
                )));
            }
        } else {
            actual_bytes = actual_bytes.saturating_add(metadata.len());
        }
    }

    let mut report = ExtractReport::new(destination);
    report.files = info.file_count;
    report.folders = info.folder_count;
    report.bytes = actual_bytes;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::parse::{parse_7z_listing, parse_unix_mode};
    use super::tools::{password_switch_7z, password_switch_unrar};

    const SAMPLE: &str = "\
Path = b.txt
Folder = -
Size = 6
Packed Size = 5
Modified = 2026-11-04 12:23:23
Attributes =  -rw-r--r--
Encrypted = -
CRC = DD3861A8
Method = Store

Path = sub
Folder = +
Size = 0
Packed Size = 0
Attributes = D drwxr-xr-x

Path = sub/a.txt
Folder = -
Size = 6
Packed Size = 5
Attributes =  -rw-r--r--
";

    #[test]
    fn parses_technical_listing() {
        let entries = parse_7z_listing(SAMPLE);
        assert_eq!(entries.len(), 3);

        assert_eq!(entries[0].path, "b.txt");
        assert!(!entries[0].is_dir);
        assert_eq!(entries[0].size, 6);
        assert_eq!(entries[0].compressed_size, Some(5));
        assert!(entries[0].modified.is_some());

        assert_eq!(entries[1].path, "sub");
        assert!(entries[1].is_dir);
        assert_eq!(entries[1].mode, Some(0o040755));

        assert_eq!(entries[2].path, "sub/a.txt");
        assert_eq!(entries[2].mode, Some(0o100644));
    }

    #[test]
    fn marks_unsafe_and_symlink_entries() {
        let text = "\
Path = ../escape.txt
Size = 1
Attributes =  -rw-r--r--

Path = link
Size = 6
Attributes = lrwxrwxrwx
Symbolic Link = /etc/passwd
";
        let entries = parse_7z_listing(text);
        assert!(!entries[0].safe);
        assert!(entries[1].is_symlink);
        assert_eq!(entries[1].mode, Some(0o120777));
    }

    #[test]
    fn unix_modes_parse() {
        assert_eq!(parse_unix_mode("drwxr-xr-x"), Some(0o040755));
        assert_eq!(parse_unix_mode("-rw-------"), Some(0o100600));
        assert_eq!(parse_unix_mode("garbage"), None);
    }

    #[test]
    fn password_switches_never_prompt() {
        assert_eq!(password_switch_7z(None), "-p");
        assert_eq!(password_switch_7z(Some("")), "-p");
        assert_eq!(password_switch_7z(Some("secret")), "-psecret");
        assert_eq!(password_switch_unrar(None), "-p-");
        assert_eq!(password_switch_unrar(Some("secret")), "-psecret");
    }
}
