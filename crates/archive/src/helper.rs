//! One-shot archive-helper protocol, run in a child process.
//!
//! The UI re-executes the shipped binary with `--archive-helper`,
//! which dispatch­es here before any Qt/settings initialization, so
//! untrusted-format parsers never run in the file-manager process.
//! The password (possibly empty) is the first line on stdin; the
//! result is one JSON value on stdout; failures write the error
//! message to stderr and exit nonzero.
//!
//! Usage:
//!   aperture --archive-helper list <archive>
//!   aperture --archive-helper extract <archive> <destination-dir>
//!   aperture --archive-helper extract-entries <archive> <destination-dir> <entry>...
//!   aperture --archive-helper extract-temporary <archive> <entry>
//!   aperture --archive-helper create <destination.zip> <source>...

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

/// Entry point for `--archive-helper` child processes. Returns the
/// process exit code.
pub fn run() -> i32 {
    match run_inner() {
        Ok(()) => {
            let _ = io::stdout().flush();
            0
        }
        Err(message) => {
            eprintln!("{message}");
            1
        }
    }
}

fn run_inner() -> Result<(), String> {
    // argv: [prog, "--archive-helper", command, args...]
    let args: Vec<String> = std::env::args().skip(2).collect();
    let Some(command) = args.first() else {
        return Err(
            "usage: aperture --archive-helper <list|extract|extract-entries|extract-temporary|create> ..."
                .into(),
        );
    };

    let stdin = io::stdin();
    let mut first_line = String::new();
    stdin
        .lock()
        .read_line(&mut first_line)
        .map_err(|error| error.to_string())?;
    let password_text = first_line.trim_end_matches(['\n', '\r']);
    let password = if password_text.is_empty() {
        None
    } else {
        Some(password_text)
    };

    let message = |error: crate::ArchiveError| error.to_string();
    match command.as_str() {
        "list" => {
            let archive = arg(&args, 1)?;
            let info = crate::list(Path::new(&archive), password).map_err(message)?;
            println!(
                "{}",
                serde_json::to_string(&info).map_err(|error| error.to_string())?
            );
        }
        "extract" => {
            let archive = arg(&args, 1)?;
            let destination = arg(&args, 2)?;
            let report = crate::extract(Path::new(&archive), Path::new(&destination), password)
                .map_err(message)?;
            println!(
                "{}",
                serde_json::to_string(&report).map_err(|error| error.to_string())?
            );
        }
        "extract-entries" => {
            let archive = arg(&args, 1)?;
            let _destination = arg(&args, 2)?;
            let entries: Vec<String> = args.iter().skip(3).cloned().collect();
            // Resolves cache sources only; the UI copies them to the
            // destination in-process (plain file copy, no parsing).
            let paths = crate::cached_entry_sources(Path::new(&archive), &entries, password)
                .map_err(message)?;
            println!(
                "{}",
                serde_json::to_string(&paths).map_err(|error| error.to_string())?
            );
        }
        "extract-temporary" => {
            let archive = arg(&args, 1)?;
            let entry = arg(&args, 2)?;
            let path =
                crate::extract_temporary(Path::new(&archive), &entry, password).map_err(message)?;
            println!(
                "{}",
                serde_json::to_string(&path).map_err(|error| error.to_string())?
            );
        }
        "create" => {
            let destination = arg(&args, 1)?;
            let sources: Vec<PathBuf> = args.iter().skip(2).map(PathBuf::from).collect();
            if sources.is_empty() {
                return Err("create needs at least one source".into());
            }
            crate::create_archive(&sources, Path::new(&destination)).map_err(message)?;
            println!(
                "{}",
                serde_json::to_string(&destination).map_err(|error| error.to_string())?
            );
        }
        other => return Err(format!("unknown command: {other}")),
    }
    Ok(())
}

fn arg(args: &[String], index: usize) -> Result<String, String> {
    args.get(index)
        .cloned()
        .ok_or_else(|| format!("missing argument at position {index}"))
}
