use super::*;

/// Validate all entries before creating the destination, and find the
/// shared directory even when the ZIP omits its explicit directory entry.
pub(super) fn check(
    archive: &mut zip::ZipArchive<File>,
    password: Option<&str>,
) -> Result<Option<PathBuf>, ArchiveError> {
    let mut common = None;
    let mut flatten = true;
    if archive.len() > MAX_ENTRIES {
        return Err(ArchiveError::Corrupt(format!(
            "archive has more than {MAX_ENTRIES} entries"
        )));
    }
    {
        let mut declared_total: u64 = 0;
        for index in 0..archive.len() {
            let raw_file = archive.by_index_raw(index)?;
            if raw_file.encrypted() && password.is_none_or(|password| password.is_empty()) {
                return Err(ArchiveError::PasswordRequired);
            }
            declared_total = declared_total.saturating_add(raw_file.size());
            if declared_total > MAX_TOTAL_BYTES {
                return Err(ArchiveError::Corrupt(format!(
                    "archive expands to more than {MAX_TOTAL_BYTES} bytes"
                )));
            }
            let raw = match raw_file.name() {
                Ok(name) => name.into_owned(),
                Err(_) => {
                    return Err(ArchiveError::UnsafePath(
                        String::from_utf8_lossy(raw_file.name_raw()).into_owned(),
                    ));
                }
            };
            if raw_file.enclosed_name().is_none() {
                return Err(ArchiveError::UnsafePath(raw));
            }
            let relative = safe_relative_path(&raw)?;
            if flatten && let Some(first) = relative.iter().next() {
                let prefix = common.get_or_insert_with(|| PathBuf::from(first));
                flatten =
                    relative.starts_with(&*prefix) && (relative != *prefix || raw_file.is_dir());
            }
        }
    }

    Ok(common.filter(|_| flatten))
}
