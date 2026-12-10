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
    // Control characters and bidi formatting characters make the checked
    // path differ from the displayed path (display strips controls), so
    // an entry could be listed under one name and extracted under
    // another. Reject them outright instead.
    if raw
        .chars()
        .any(|character| character.is_control() || is_bidi_control(character))
    {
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

/// Unicode bidi controls (Cf) that can visually reorder a filename to
/// disguise its real extension or name. `char::is_control` misses these.
fn is_bidi_control(character: char) -> bool {
    matches!(
        character,
        '\u{200e}'
            | '\u{200f}'
            | '\u{061c}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}'
    )
}

/// Remove control characters and normalize separators for display only.
pub fn sanitize_display_name(raw: &str) -> String {
    let normalized = raw.replace('\\', "/");
    let mut cleaned = String::with_capacity(normalized.len());
    for character in normalized.chars() {
        if character.is_control() || is_bidi_control(character) {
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

/// Join a relative path onto `root`, clamped so the result can never
/// escape it: `..` components pop at most back to `root` itself, and
/// root/prefix components are dropped. (Plain `root.join(relative)` is
/// unsafe for untrusted input — an absolute `relative` discards `root`.)
pub fn safe_join(root: &Path, relative: &Path) -> PathBuf {
    let mut out = root.to_path_buf();
    for component in relative.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir | Component::RootDir | Component::Prefix(_) => {}
            Component::ParentDir => {
                if out != root {
                    out.pop();
                }
            }
        }
    }
    out
}

/// Create the parent of `path` and prove that it is still inside `root`.
///
/// `root` must be canonical and `path` must be built on it lexically
/// (`root.join(relative)`). Directories are created one component at a
/// time, validating each existing component's canonical location *before*
/// descending into it — creating the whole chain in one `create_dir_all`
/// call would happily create directories outside the root through a
/// planted symlink, and only then notice.
pub fn prepare_parent(root: &Path, path: &Path) -> Result<(), ArchiveError> {
    let parent = path.parent().unwrap_or(root);
    let unsafe_path = || {
        ArchiveError::UnsafePath(
            path.strip_prefix(root)
                .unwrap_or(path)
                .display()
                .to_string(),
        )
    };
    let relative_parent = parent.strip_prefix(root).map_err(|_| unsafe_path())?;

    let mut current = root.to_path_buf();
    for component in relative_parent.components() {
        let Component::Normal(part) = component else {
            return Err(unsafe_path());
        };
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(_) => {
                let canonical = fs::canonicalize(&current).map_err(|_| unsafe_path())?;
                if !canonical.starts_with(root) || !canonical.is_dir() {
                    return Err(unsafe_path());
                }
            }
            Err(_) => {
                fs::create_dir(&current).map_err(|error| ArchiveError::io(&current, error))?;
            }
        }
    }
    Ok(())
}

/// Create/truncate a regular file at `path` without ever following a
/// symlink at the final component. A pre-existing symlink (planted by an
/// earlier extraction or another process) is unlinked first, so
/// `File::create` cannot be tricked into truncating its target outside
/// the extraction root. The file is created with `create_new` after the
/// unlink, so a racing creator gets an error instead of our writer.
pub(crate) fn create_regular_file(path: &Path) -> Result<fs::File, ArchiveError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.is_dir() && !metadata.file_type().is_symlink() {
                return Err(ArchiveError::UnsafePath(format!(
                    "{} (directory in the way)",
                    path.display()
                )));
            }
            fs::remove_file(path).map_err(|error| ArchiveError::io(path, error))?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(ArchiveError::io(path, error)),
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| ArchiveError::io(path, error))
}

/// Ensure a directory exists at `path`, replacing a symlink there instead
/// of following it (following would let later entries write outside).
pub(crate) fn ensure_directory(path: &Path) -> Result<(), ArchiveError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            fs::remove_file(path).map_err(|error| ArchiveError::io(path, error))?;
            fs::create_dir(path).map_err(|error| ArchiveError::io(path, error))
        }
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(ArchiveError::UnsafePath(format!(
            "{} (file in the way)",
            path.display()
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(path).map_err(|error| ArchiveError::io(path, error))
        }
        Err(error) => Err(ArchiveError::io(path, error)),
    }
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

/// Resolve `target` for `link`, expanding any *other* symlinks in the
/// archive that the target traverses. `links` maps each archived symlink's
/// root-relative path to its (separator-normalized) target.
///
/// Purely lexical resolution is bypassable by chains: with `d -> .`
/// planted, `evil -> d/../outside` looks contained lexically (push `d`,
/// pop, push `outside`) but the kernel resolves `d` to `.` first, so the
/// `..` climbs out of the root. Expanding known links during the walk
/// makes the validation match kernel resolution.
pub(crate) fn resolve_symlink_target_with_links(
    link: &Path,
    target: &Path,
    links: &std::collections::HashMap<PathBuf, PathBuf>,
) -> Option<PathBuf> {
    use std::collections::VecDeque;

    #[derive(Clone)]
    enum Token {
        Normal(OsString),
        CurDir,
        ParentDir,
        Bad,
    }

    fn tokenize(path: &Path, out: &mut VecDeque<Token>) {
        for component in path.components() {
            match component {
                Component::Normal(part) => out.push_back(Token::Normal(part.to_os_string())),
                Component::CurDir => out.push_back(Token::CurDir),
                Component::ParentDir => out.push_back(Token::ParentDir),
                Component::RootDir | Component::Prefix(_) => out.push_back(Token::Bad),
            }
        }
    }

    if target.is_absolute() {
        return None;
    }

    let mut queue: VecDeque<Token> = VecDeque::new();
    // Start from the link's own directory, itself expanded through links.
    if let Some(parent) = link.parent() {
        tokenize(parent, &mut queue);
    }
    tokenize(target, &mut queue);

    let mut stack: Vec<OsString> = Vec::new();
    let mut expansions = 0usize;
    while let Some(token) = queue.pop_front() {
        match token {
            Token::Bad => return None,
            Token::CurDir => {}
            Token::ParentDir => {
                stack.pop()?;
            }
            Token::Normal(part) => {
                let mut candidate = PathBuf::new();
                for element in &stack {
                    candidate.push(element);
                }
                candidate.push(&part);
                if let Some(link_target) = links.get(&candidate) {
                    if link_target.is_absolute() {
                        return None;
                    }
                    expansions += 1;
                    if expansions > 40 {
                        return None; // symlink loop
                    }
                    let mut front: VecDeque<Token> = VecDeque::new();
                    tokenize(link_target, &mut front);
                    front.extend(queue);
                    queue = front;
                } else {
                    stack.push(part);
                }
            }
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

    #[test]
    fn safe_join_never_escapes_root() {
        let root = Path::new("/dest");
        assert_eq!(
            safe_join(root, Path::new("a/b")),
            PathBuf::from("/dest/a/b")
        );
        assert_eq!(
            safe_join(root, Path::new("../outside")),
            PathBuf::from("/dest/outside")
        );
        assert_eq!(
            safe_join(root, Path::new("/etc/passwd")),
            PathBuf::from("/dest/etc/passwd")
        );
        assert_eq!(
            safe_join(root, Path::new("a/../../b")),
            PathBuf::from("/dest/b")
        );
    }

    #[test]
    fn symlink_chain_resolution_expands_known_links() {
        use std::collections::HashMap;
        // d -> . ; evil -> d/../outside must be rejected even though the
        // purely lexical walk (push d, pop, push outside) stays inside.
        let mut links = HashMap::new();
        links.insert(PathBuf::from("d"), PathBuf::from("."));
        assert_eq!(
            resolve_symlink_target_with_links(Path::new("evil"), Path::new("d/../outside"), &links),
            None
        );
        // A chain that stays inside after expansion is accepted.
        let mut links2 = HashMap::new();
        links2.insert(PathBuf::from("d"), PathBuf::from("real"));
        assert_eq!(
            resolve_symlink_target_with_links(Path::new("evil"), Path::new("d/file.txt"), &links2),
            Some(PathBuf::from("real/file.txt"))
        );
    }

    #[test]
    fn prepare_parent_does_not_create_through_escaping_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        let outside = dir.path().join("outside");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        let canonical_root = fs::canonicalize(&root).unwrap();
        let file = canonical_root.join("link/newdir/file.txt");
        assert!(prepare_parent(&canonical_root, &file).is_err());
        assert!(
            !outside.join("newdir").exists(),
            "must not create outside the root"
        );
    }

    #[test]
    fn create_regular_file_does_not_follow_final_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("victim.txt");
        fs::write(&victim, b"precious").unwrap();
        let link = dir.path().join("a.txt");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&victim, &link).unwrap();
        {
            let mut file = create_regular_file(&link).unwrap();
            use std::io::Write;
            file.write_all(b"new").unwrap();
        }
        assert_eq!(fs::read(&victim).unwrap(), b"precious");
        assert_eq!(fs::read(&link).unwrap(), b"new");
        assert!(
            !fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
}
