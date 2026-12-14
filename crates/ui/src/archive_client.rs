//! Client for the `--archive-helper` child process (self re-exec).
//!
//! The UI process links no archive backends (see `crates/core`'s
//! `archive-native` feature): listing, extraction, and ZIP creation run
//! in a one-shot child of this same binary, keeping untrusted-format
//! parsers out of the file manager itself. The helper takes the
//! password on stdin's first line and answers with one JSON value on
//! stdout (errors on stderr, nonzero exit).
//!
//! All functions block; call from worker threads only.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use aperture_core::error::ArchiveError;

/// The current executable itself, re-exec'd with `--archive-helper`
/// (see `apps/aperture/src/archive_helper.rs`): one shipped binary,
/// parsing still isolated in a child process.
fn helper_exe() -> Result<PathBuf, ArchiveError> {
    std::env::current_exe()
        .map_err(|error| ArchiveError::message(format!("Could not locate executable: {error}")))
}

fn run(args: &[OsString], password: Option<&str>) -> Result<String, ArchiveError> {
    let exe = helper_exe()?;
    let mut child = Command::new(exe)
        .arg("--archive-helper")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            ArchiveError::message(format!("Could not start archive helper: {error}"))
        })?;
    if let Some(mut stdin) = child.stdin.take() {
        writeln!(stdin, "{}", password.unwrap_or("")).map_err(|error| {
            ArchiveError::message(format!("Could not write to archive helper: {error}"))
        })?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| ArchiveError::message(format!("Archive helper failed: {error}")))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(ArchiveError::message(if message.is_empty() {
            "Archive helper failed".to_string()
        } else {
            message
        }));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn parse<T>(text: &str) -> Result<T, ArchiveError>
where
    T: serde::de::DeserializeOwned,
{
    serde_json::from_str(text)
        .map_err(|error| ArchiveError::message(format!("Bad archive helper response: {error}")))
}

fn os(path: &Path) -> OsString {
    path.as_os_str().to_os_string()
}

pub fn list(
    path: &Path,
    password: Option<&str>,
) -> Result<aperture_core::archive::ArchiveInfo, ArchiveError> {
    let text = run(&["list".into(), os(path)], password)?;
    parse(&text)
}

pub fn extract(
    path: &Path,
    destination: &Path,
    password: Option<&str>,
) -> Result<aperture_core::archive::ExtractReport, ArchiveError> {
    let text = run(&["extract".into(), os(path), os(destination)], password)?;
    parse(&text)
}

pub fn extract_entries_to(
    path: &Path,
    entries: &[String],
    destination: &Path,
    password: Option<&str>,
) -> Result<Vec<PathBuf>, ArchiveError> {
    let mut args: Vec<OsString> = vec!["extract-entries".into(), os(path), os(destination)];
    args.extend(entries.iter().map(OsString::from));
    let text = run(&args, password)?;
    let sources: Vec<PathBuf> = parse(&text)?;
    // The helper resolved cache sources only; copying them to the
    // destination is plain file work and happens here in-process.
    aperture_core::ops::transfer(&sources, destination, false)
        .map_err(|error| ArchiveError::message(error.to_string()))
}

pub fn extract_temporary(
    path: &Path,
    entry: &str,
    password: Option<&str>,
) -> Result<PathBuf, ArchiveError> {
    let text = run(
        &["extract-temporary".into(), os(path), entry.into()],
        password,
    )?;
    parse(&text)
}

/// Write `sources` as a ZIP at `destination` (naming/uniquification is
/// the caller's job: `ops::archive_destination`).
pub fn create_archive(sources: &[PathBuf], destination: &Path) -> Result<(), ArchiveError> {
    let mut args: Vec<OsString> = vec!["create".into(), os(destination)];
    args.extend(
        sources
            .iter()
            .map(|source| source.as_os_str().to_os_string()),
    );
    run(&args, None)?;
    Ok(())
}
