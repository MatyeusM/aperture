//! Archive path handling.
//!
//! Archive entry names are untrusted input. Nothing in this module may be used
//! to touch the filesystem before the name has gone through
//! [`safe_relative_path`]. Listing keeps a sanitized *display* path even when
//! the real path is unsafe, so the UI can explain what was rejected.

use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::error::ArchiveError;

/// Validate an archive entry name and turn it into a relative filesystem path.
///
/// - backslashes are treated as separators (archives made on Windows);
/// - absolute paths, drive prefixes, and `..` are rejected;
/// - `.` components are dropped.
///
/// The archive root itself (`"."` or `"./"`) is allowed and returns an empty
/// path; callers skip it because there is nothing to extract.
pub fn safe_relative_path(raw: &str) -> Result<PathBuf, ArchiveError> {
    if raw.is_empty() {
        return Err(ArchiveError::UnsafePath("empty entry name".into()));
    }
    if raw.contains('\0') {
        return Err(ArchiveError::UnsafePath(sanitize_display_name(raw)));
    }

    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(ArchiveError::UnsafePath(sanitize_display_name(raw)));
    }
    // A Windows drive prefix survives `Path::components` on Unix, so check it
    // explicitly: `C:/Windows` and `C:relative` are both unsafe.
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(ArchiveError::UnsafePath(sanitize_display_name(raw)));
    }

    let mut result = PathBuf::new();
    for component in Path::new(&normalized).components() {
        match component {
            Component::Normal(part) => result.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ArchiveError::UnsafePath(sanitize_display_name(raw)));
            }
        }
    }
    Ok(result)
}

/// Remove control characters and normalize separators for display only.
pub fn sanitize_display_name(raw: &str) -> String {
    let normalized = raw.replace('\\', "/");
    let mut cleaned = String::with_capacity(normalized.len());
    for character in normalized.chars() {
        if character.is_control() {
            continue;
        }
        cleaned.push(character);
    }
    while let Some(rest) = cleaned.strip_prefix("./") {
        cleaned = rest.to_string();
    }
    let trimmed = cleaned.trim_matches('/');
    if trimmed.is_empty() {
        "/".into()
    } else {
        trimmed.into()
    }
}

/// Join a validated relative path onto the extraction root.
pub fn safe_join(root: &Path, relative: &Path) -> PathBuf {
    root.join(relative)
}

/// Create the parent of `path` and prove that it is still inside `root`.
///
/// `root` must be canonical. This catches the "archive contains a symlink to
/// `/etc`, then a file below it" attack as long as symlinks are created after
/// regular files (which the ZIP and 7z backends do).
pub fn prepare_parent(root: &Path, path: &Path) -> Result<(), ArchiveError> {
    let parent = path.parent().unwrap_or(root);
    fs::create_dir_all(parent).map_err(|error| ArchiveError::io(parent, error))?;
    let canonical = fs::canonicalize(parent).map_err(|error| ArchiveError::io(parent, error))?;
    if !canonical.starts_with(root) {
        return Err(ArchiveError::UnsafePath(
            path.strip_prefix(root)
                .unwrap_or(path)
                .display()
                .to_string(),
        ));
    }
    Ok(())
}

/// Resolve a symlink target relative to the link, rejecting escapes.
///
/// Returns the normalized path inside the extraction root, or `None` when the
/// link would point outside it. The original target string is what gets
/// written; the returned path is only used for validation.
pub fn resolve_symlink_target(link: &Path, target: &Path) -> Option<PathBuf> {
    if target.is_absolute() {
        return None;
    }

    let mut stack: Vec<OsString> = Vec::new();
    if let Some(parent) = link.parent() {
        for component in parent.components() {
            match component {
                Component::Normal(part) => stack.push(part.to_os_string()),
                Component::CurDir => {}
                _ => return None,
            }
        }
    }

    for component in target.components() {
        match component {
            Component::Normal(part) => stack.push(part.to_os_string()),
            Component::CurDir => {}
            Component::ParentDir => {
                stack.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    let mut resolved = PathBuf::new();
    for part in stack {
        resolved.push(part);
    }
    Some(resolved)
}

/// Create a symlink whose target has already been validated.
///
/// Non-Unix platforms skip links and record why. The caller owns the report.
#[cfg(unix)]
pub fn create_symlink(link_path: &Path, target: &Path) -> Result<(), ArchiveError> {
    std::os::unix::fs::symlink(target, link_path)
        .map_err(|error| ArchiveError::io(link_path, error))
}

#[cfg(not(unix))]
pub fn create_symlink(link_path: &Path, _target: &Path) -> Result<(), ArchiveError> {
    Err(ArchiveError::Unsupported(format!(
        "symbolic links are not supported on this platform: {}",
        link_path.display()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_normal_paths() {
        assert_eq!(
            safe_relative_path("a/b.txt").unwrap(),
            PathBuf::from("a/b.txt")
        );
        assert_eq!(
            safe_relative_path("./a/b.txt").unwrap(),
            PathBuf::from("a/b.txt")
        );
        assert_eq!(
            safe_relative_path("a\\b\\c.txt").unwrap(),
            PathBuf::from("a/b/c.txt")
        );
    }

    #[test]
    fn archive_root_is_empty() {
        assert_eq!(safe_relative_path(".").unwrap(), PathBuf::new());
        assert_eq!(safe_relative_path("./").unwrap(), PathBuf::new());
    }

    #[test]
    fn rejects_traversal_and_absolute_paths() {
        for name in [
            "",
            "../etc/passwd",
            "a/../../b",
            "/etc/passwd",
            "\\\\server\\share",
            "C:/Windows",
            "C:relative",
            "a/\0b",
        ] {
            assert!(
                safe_relative_path(name).is_err(),
                "expected {name:?} to be rejected"
            );
        }
    }

    #[test]
    fn display_names_drop_control_characters() {
        assert_eq!(sanitize_display_name("a\u{1}b/c"), "ab/c");
        assert_eq!(sanitize_display_name("./a/b/"), "a/b");
        assert_eq!(sanitize_display_name("/"), "/");
    }

    #[test]
    fn symlink_targets_may_not_escape() {
        let link = Path::new("dir/link");
        assert_eq!(
            resolve_symlink_target(link, Path::new("../other")),
            Some(PathBuf::from("other"))
        );
        assert_eq!(resolve_symlink_target(link, Path::new("../../etc")), None);
        assert_eq!(resolve_symlink_target(link, Path::new("/etc/passwd")), None);
        assert_eq!(
            resolve_symlink_target(link, Path::new("a/b")),
            Some(PathBuf::from("dir/a/b"))
        );
    }
}
