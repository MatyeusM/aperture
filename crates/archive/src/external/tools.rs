//! External 7z/unrar invocation: tool discovery, bounded output
//! capture with timeout, and failure classification.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::ArchiveError;
use crate::{ArchiveEntry, ArchiveFormat, ArchiveInfo};

use super::parse::parse_7z_listing;

pub(super) fn list_with_7z(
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

pub(super) fn list_with_unrar(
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

pub(super) fn run_7z_extract(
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

pub(super) fn run_unrar_extract(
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

pub(super) fn find_tool(names: &[&str]) -> Option<(String, PathBuf)> {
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

pub(super) fn password_switch_7z(password: Option<&str>) -> String {
    match password.filter(|password| !password.is_empty()) {
        Some(password) => format!("-p{password}"),
        // Bare `-p` means "empty password" and suppresses the prompt.
        None => "-p".into(),
    }
}

pub(super) fn password_switch_unrar(password: Option<&str>) -> String {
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
