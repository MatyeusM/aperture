//! RAR support through external tools.
//!
//! `7z` is preferred because it also gives us sizes, timestamps, and symlink
//! metadata. `unrar` is the fallback: `unrar lb` only returns names, so the
//! listing is less detailed but still safe. Extraction is always preceded by a
//! listing so unsafe paths are rejected before the external tool runs.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use crate::archive::{ArchiveEntry, ArchiveFormat, ArchiveInfo, ExtractReport, enforce_limits};
use crate::error::ArchiveError;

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
        let relative = crate::archive::safe_relative_path(&entry.path)?;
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

fn list_with_7z(
    path: &Path,
    name: &str,
    tool: &Path,
    password: Option<&str>,
) -> Result<ArchiveInfo, ArchiveError> {
    let mut command = Command::new(tool);
    command
        .arg("l")
        .arg("-slt")
        .arg("-ba")
        .arg("-y")
        .arg(password_switch_7z(password))
        .arg("--")
        .arg(path);
    let output = output_limited(command, Duration::from_secs(120))
        .map_err(|error| tool_io(path, name, error))?;

    if !output.status.success() {
        return Err(tool_failure(name, &output, has_password(password)));
    }

    let text = String::from_utf8_lossy(&output.stdout);
    Ok(ArchiveInfo::new(
        path,
        ArchiveFormat::Rar,
        parse_7z_listing(&text),
    ))
}

fn list_with_unrar(
    path: &Path,
    name: &str,
    tool: &Path,
    password: Option<&str>,
) -> Result<ArchiveInfo, ArchiveError> {
    let mut command = Command::new(tool);
    command
        .arg("lb")
        .arg(password_switch_unrar(password))
        .arg("--")
        .arg(path);
    let output = output_limited(command, Duration::from_secs(120))
        .map_err(|error| tool_io(path, name, error))?;

    if !output.status.success() {
        return Err(tool_failure(name, &output, has_password(password)));
    }

    let text = String::from_utf8_lossy(&output.stdout);
    let mut entries = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut entry = ArchiveEntry::from_raw(line);
        entry.is_dir = line.ends_with('/') || line.ends_with('\\');
        entries.push(entry);
    }

    Ok(ArchiveInfo::new(path, ArchiveFormat::Rar, entries))
}

fn run_7z_extract(
    path: &Path,
    destination: &Path,
    name: &str,
    tool: &Path,
    password: Option<&str>,
) -> Result<(), ArchiveError> {
    let mut output_argument = OsString::from("-o");
    output_argument.push(destination.as_os_str());

    let mut command = Command::new(tool);
    command
        .arg("x")
        .arg("-ba")
        .arg("-y")
        .arg(password_switch_7z(password))
        .arg(output_argument)
        .arg("--")
        .arg(path);
    let output = output_limited(command, Duration::from_secs(600))
        .map_err(|error| tool_io(path, name, error))?;

    // Exit code 1 means warnings — including CRC failures and partially
    // skipped entries. Extraction is verified entry-by-entry by the
    // caller, but a warning exit must not be reported as clean success.
    if !output.status.success() {
        return Err(tool_failure(name, &output, has_password(password)));
    }
    Ok(())
}

fn run_unrar_extract(
    path: &Path,
    destination: &Path,
    name: &str,
    tool: &Path,
    password: Option<&str>,
) -> Result<(), ArchiveError> {
    let archive = fs::canonicalize(path).map_err(|error| ArchiveError::io(path, error))?;

    let mut command = Command::new(tool);
    command
        .arg("x")
        .arg("-o+")
        .arg(password_switch_unrar(password))
        .current_dir(destination)
        .arg(&archive);
    let output = output_limited(command, Duration::from_secs(600))
        .map_err(|error| tool_io(path, name, error))?;

    if !output.status.success() {
        return Err(tool_failure(name, &output, has_password(password)));
    }
    Ok(())
}

const MAX_TOOL_OUTPUT: usize = 16 * 1024 * 1024;

/// Run an external tool with piped output, a per-stream size cap, and a
/// timeout that kills the child. `Command::output()` buffers unboundedly
/// and waits forever; a crafted archive could exhaust memory before any
/// post-hoc limit check ran.
fn output_limited(mut command: Command, timeout: Duration) -> io::Result<Output> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let overflow = Arc::new(AtomicBool::new(false));

    fn spawn_reader<R: Read + Send + 'static>(
        mut source: R,
        overflow: Arc<AtomicBool>,
    ) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut buffer: Vec<u8> = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                match source.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        if buffer.len() < MAX_TOOL_OUTPUT {
                            let room = MAX_TOOL_OUTPUT - buffer.len();
                            buffer.extend_from_slice(&chunk[..count.min(room)]);
                            if count > room {
                                overflow.store(true, Ordering::Relaxed);
                            }
                        } else {
                            overflow.store(true, Ordering::Relaxed);
                        }
                    }
                }
            }
            buffer
        })
    }

    let stdout_reader = spawn_reader(child.stdout.take().expect("piped stdout"), overflow.clone());
    let stderr_reader = spawn_reader(child.stderr.take().expect("piped stderr"), overflow.clone());

    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait()? {
            Some(status) => break status,
            None => {
                if overflow.load(Ordering::Relaxed) || started.elapsed() > timeout {
                    timed_out = started.elapsed() > timeout;
                    let _ = child.kill();
                    break child.wait()?;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    };
    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();

    if timed_out {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "external tool timed out",
        ));
    }
    if overflow.load(Ordering::Relaxed) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "external tool output exceeded the size limit",
        ));
    }
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn find_tool(names: &[&str]) -> Option<(String, PathBuf)> {
    let path = env::var_os("PATH")?;
    for name in names {
        for directory in env::split_paths(&path) {
            let candidate = directory.join(name);
            // Resolve to an absolute, executable path now: a relative
            // PATH component (or an empty one meaning ".") checked here
            // would resolve inside the destination when unrar changes
            // its working directory for extraction.
            let resolved = fs::canonicalize(&candidate).unwrap_or(candidate);
            let executable = {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::metadata(&resolved)
                        .map(|metadata| {
                            metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
                        })
                        .unwrap_or(false)
                }
                #[cfg(not(unix))]
                {
                    resolved.is_file()
                }
            };
            if executable {
                return Some(((*name).to_string(), resolved));
            }
        }
    }
    None
}

fn has_password(password: Option<&str>) -> bool {
    password.is_some_and(|password| !password.is_empty())
}

fn password_switch_7z(password: Option<&str>) -> String {
    match password.filter(|password| !password.is_empty()) {
        Some(password) => format!("-p{password}"),
        // Bare `-p` means "empty password" and suppresses the prompt.
        None => "-p".into(),
    }
}

fn password_switch_unrar(password: Option<&str>) -> String {
    match password.filter(|password| !password.is_empty()) {
        Some(password) => format!("-p{password}"),
        None => "-p-".into(),
    }
}

fn tool_io(path: &Path, tool: &str, error: std::io::Error) -> ArchiveError {
    ArchiveError::Io(format!(
        "could not run {tool} for {}: {error}",
        path.display()
    ))
}

fn tool_failure(tool: &str, output: &Output, had_password: bool) -> ArchiveError {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let combined = format!("{stderr}\n{stdout}");
    let lower = combined.to_ascii_lowercase();
    let detail = combined
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("unknown error")
        .to_string();

    if lower.contains("wrong password")
        || lower.contains("password is incorrect")
        || lower.contains("bad password")
    {
        return ArchiveError::WrongPassword;
    }
    if !had_password && lower.contains("password") {
        return ArchiveError::PasswordRequired;
    }
    if lower.contains("cannot open the file as archive")
        || lower.contains("can not open the file as archive")
        || lower.contains("is not archive")
        || lower.contains("unexpected end of archive")
        || lower.contains("headers error")
    {
        return ArchiveError::Corrupt(detail);
    }

    ArchiveError::Message(format!("{tool} failed: {detail}"))
}

/// Parse `7z l -slt -ba` output. Exposed for tests; the format is a sequence
/// of `Key = Value` blocks separated by blank lines or dashes.
fn parse_7z_listing(text: &str) -> Vec<ArchiveEntry> {
    let mut entries = Vec::new();
    let mut current: Option<ArchiveEntry> = None;

    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with("----------") {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            continue;
        }

        let Some((key, value)) = line.split_once(" = ") else {
            continue;
        };
        let value = value.trim();

        if key == "Path" {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            current = Some(ArchiveEntry::from_raw(value));
            continue;
        }

        let Some(entry) = current.as_mut() else {
            continue;
        };

        match key {
            "Folder" => entry.is_dir = value == "+" || value.eq_ignore_ascii_case("true"),
            "Size" => entry.size = value.parse().unwrap_or(0),
            "Packed Size" => entry.compressed_size = value.parse().ok(),
            "Modified" => entry.modified = parse_tool_time(value),
            "Encrypted" => {
                entry.encrypted = value == "+" || value.eq_ignore_ascii_case("true");
            }
            "Attributes" => {
                if let Some(attributes) = value
                    .split_whitespace()
                    .last()
                    .filter(|attributes| attributes.len() == 10)
                {
                    entry.mode = parse_unix_mode(attributes);
                    entry.is_dir |= attributes.starts_with('d');
                    entry.is_symlink |= attributes.starts_with('l');
                }
            }
            "Symbolic Link" | "Hard Link" => {
                entry.is_symlink |= !value.is_empty();
            }
            _ => {}
        }
    }

    if let Some(entry) = current.take() {
        entries.push(entry);
    }

    entries
}

fn parse_tool_time(value: &str) -> Option<SystemTime> {
    if value.len() < 19 {
        return None;
    }
    // Byte-index slicing panics when byte 19 splits a multi-byte
    // character in tool output; `get` returns None instead.
    let prefix = value.get(..19)?;
    let bytes = prefix.as_bytes();
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b' '
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let field = |start: usize, len: usize| -> Option<i64> {
        let digits = std::str::from_utf8(bytes.get(start..start + len)?).ok()?;
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        digits.parse().ok()
    };
    let secs = crate::entry::epoch_seconds_from_civil(
        field(0, 4)?,
        field(5, 2)? as u32,
        field(8, 2)? as u32,
        field(11, 2)? as u32,
        field(14, 2)? as u32,
        field(17, 2)? as u32,
    )?;
    if secs >= 0 {
        SystemTime::UNIX_EPOCH.checked_add(Duration::new(secs as u64, 0))
    } else {
        SystemTime::UNIX_EPOCH.checked_sub(Duration::new(secs.unsigned_abs(), 0))
    }
}

fn parse_unix_mode(value: &str) -> Option<u32> {
    let mut characters = value.chars();
    let kind = characters.next()?;
    let type_bits = match kind {
        'd' => 0o040000,
        'l' => 0o120000,
        '-' => 0o100000,
        _ => return None,
    };

    let permissions: Vec<char> = characters.collect();
    if permissions.len() != 9 {
        return None;
    }

    let mut mode = type_bits;
    for (index, character) in permissions.iter().enumerate() {
        let bit = match character {
            'r' => 4,
            'w' => 2,
            'x' => 1,
            '-' => 0,
            _ => return None,
        };
        mode |= bit << (6 - 3 * (index / 3));
    }
    Some(mode)
}

#[cfg(test)]
mod tests {
    use super::*;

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
