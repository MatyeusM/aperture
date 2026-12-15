//! Launching external programs: new Aperture instance, default
//! opener, direct executables (incl. Wine), and terminals.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::error::FsError;

/// Spawn a new Aperture process initialised at `dir` (the binary takes
/// an optional initial folder as its first argument). The child is
/// reaped on a background thread like other launched executables.
pub fn open_in_new_instance(dir: &Path) -> Result<(), FsError> {
    open_in_new_instance_pid(dir).map(|_| ())
}

/// Like [`open_in_new_instance`], returning the child's PID so callers
/// can watch for its window.
pub fn open_in_new_instance_pid(dir: &Path) -> Result<u32, FsError> {
    let exe = std::env::current_exe().map_err(|error| FsError::io(dir, error))?;
    let mut command = Command::new(exe);
    command
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match command.spawn() {
        Ok(mut child) => {
            let pid = child.id();
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(pid)
        }
        Err(error) => Err(FsError::io(dir, error)),
    }
}

pub fn open_external(path: &Path) -> Result<(), FsError> {
    open::that_detached(path)
        .map_err(|error| FsError::message(format!("Could not open “{}”: {error}", path.display())))
}

/// Launch an executable directly instead of handing it to the desktop MIME
/// opener. AppImages need this: no handler is registered for them, so
/// `xdg-open` would offer to download the file in a browser. Windows
/// programs (`.exe`/`.msi`/`.bat`/`.cmd`) go through Wine for the same
/// reason: the desktop opener resolves `.exe` to an archiver (FileRoller
/// claims the MIME type) instead of running it, which surfaces as a
/// chooser popup rather than the program the user asked to run.
pub fn launch_executable(path: &Path) -> Result<(), FsError> {
    launch_executable_pid(path).map(|_| ())
}

/// Like [`launch_executable`], returning the child's PID so callers can
/// watch for its window.
pub fn launch_executable_pid(path: &Path) -> Result<u32, FsError> {
    let extension = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let via_wine = matches!(extension.as_str(), "exe" | "msi" | "bat" | "cmd" | "com");
    let mut command = if extension == "msi" {
        let mut command = Command::new("wine");
        command.arg("msiexec").arg("/i").arg(path);
        command
    } else if via_wine {
        let mut command = Command::new("wine");
        command.arg(path);
        command
    } else {
        Command::new(path)
    };
    if let Some(parent) = path.parent() {
        command.current_dir(parent);
    }
    match command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        // Reap in the background so finished children do not linger as
        // zombies for the whole session.
        Ok(mut child) => {
            let pid = child.id();
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(pid)
        }
        Err(error) if via_wine && error.kind() == std::io::ErrorKind::NotFound => {
            Err(FsError::message(format!(
                "Wine is not installed, so “{}” cannot be run",
                path.display()
            )))
        }
        Err(error) => Err(FsError::io(path, error)),
    }
}

/// Explicit working-directory arguments for known terminals.
///
/// Passing the directory only via the child's `current_dir` is not
/// enough: single-instance terminals (Ghostty via GApplication,
/// GNOME Terminal via D-Bus activation, Konsole, …) forward the
/// launch to the already-running instance, which creates the new
/// window with *its own* inherited cwd and silently drops ours —
/// "Open terminal here" on a parent breadcrumb then opens in
/// whatever directory the first terminal happened to start in.
/// The explicit flag survives activation (for Ghostty it also
/// keeps the launch independent). Unknown programs (incl. an
/// arbitrary `$TERMINAL`) get no flag and rely on `current_dir`.
fn working_dir_args(program: &str, existing_args: &[String], dir: &Path) -> Vec<String> {
    let name = Path::new(program)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| program.to_string());
    let display = dir.display().to_string();
    match name.as_str() {
        "xdg-terminal-exec" => vec![format!("--dir={display}")],
        "ghostty" | "foot" | "gnome-terminal" | "xfce4-terminal" => {
            vec![format!("--working-directory={display}")]
        }
        "kitty" => vec!["--directory".into(), display],
        "alacritty" => vec!["--working-directory".into(), display],
        "konsole" => vec!["--workdir".into(), display],
        "wezterm" => {
            // `wezterm start --cwd <dir>`; don't duplicate `start`
            // when $TERMINAL already carries it.
            if existing_args.iter().any(|a| a == "start") {
                vec!["--cwd".into(), display]
            } else {
                vec!["start".into(), "--cwd".into(), display]
            }
        }
        _ => Vec::new(),
    }
}

/// Open the user's terminal in `dir`. Uses `$TERMINAL` first, then common
/// terminals. The child also inherits `current_dir`, so no shell quoting
/// is needed; see [`working_dir_args`] for why that alone is not enough.
pub fn open_terminal(dir: &Path) -> Result<(), FsError> {
    open_terminal_pid(dir).map(|_| ())
}

/// Like [`open_terminal`], returning the child's PID so callers can watch
/// for its window.
pub fn open_terminal_pid(dir: &Path) -> Result<u32, FsError> {
    if !dir.is_dir() {
        return Err(FsError::NotADirectory(dir.to_path_buf()));
    }

    // Each candidate is (program, leading args). `$TERMINAL` may carry
    // flags ("kitty --single-instance"); keep them instead of discarding.
    let mut candidates: Vec<(String, Vec<String>)> = Vec::new();
    if let Ok(terminal) = std::env::var("TERMINAL") {
        let mut words = terminal.split_whitespace();
        if let Some(program) = words.next() {
            candidates.push((program.to_string(), words.map(str::to_string).collect()));
        }
    }
    for terminal in [
        "xdg-terminal-exec",
        "kitty",
        "ghostty",
        "alacritty",
        "foot",
        "wezterm",
        "konsole",
        "gnome-terminal",
        "xfce4-terminal",
        "xterm",
    ] {
        candidates.push((terminal.into(), Vec::new()));
    }

    let mut last_error = None;
    for (terminal, args) in candidates {
        let mut command = Command::new(&terminal);
        command
            .current_dir(dir)
            .args(&args)
            .args(working_dir_args(&terminal, &args, dir));
        match command.spawn() {
            // Reap in the background (see launch_executable). Note a
            // successful spawn whose terminal exits with an error is not
            // detected; trying the next candidate would need a wait that
            // would freeze the caller, so spawn success remains the signal.
            Ok(mut child) => {
                let pid = child.id();
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(pid);
            }
            Err(error) => last_error = Some(error),
        }
    }

    Err(FsError::message(match last_error {
        Some(error) => format!("Could not start a terminal: {error}"),
        None => "Could not find a terminal emulator".into(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_dir_args_per_terminal() {
        let dir = Path::new("/home/matth/Projects");
        let none: &[String] = &[];
        assert_eq!(
            working_dir_args("/usr/bin/ghostty", none, dir),
            vec!["--working-directory=/home/matth/Projects"]
        );
        assert_eq!(
            working_dir_args("xdg-terminal-exec", none, dir),
            vec!["--dir=/home/matth/Projects"]
        );
        assert_eq!(
            working_dir_args("kitty", none, dir),
            vec!["--directory", "/home/matth/Projects"]
        );
        assert_eq!(
            working_dir_args("alacritty", none, dir),
            vec!["--working-directory", "/home/matth/Projects"]
        );
        assert_eq!(
            working_dir_args("konsole", none, dir),
            vec!["--workdir", "/home/matth/Projects"]
        );
        assert_eq!(
            working_dir_args("foot", none, dir),
            vec!["--working-directory=/home/matth/Projects"]
        );
        assert_eq!(
            working_dir_args("gnome-terminal", none, dir),
            vec!["--working-directory=/home/matth/Projects"]
        );
        assert_eq!(
            working_dir_args("xfce4-terminal", none, dir),
            vec!["--working-directory=/home/matth/Projects"]
        );
        // Unknown terminals rely on the inherited cwd only.
        assert!(working_dir_args("xterm", none, dir).is_empty());
        assert!(working_dir_args("my-term", none, dir).is_empty());
    }

    #[test]
    fn working_dir_args_wezterm_start_handling() {
        let dir = Path::new("/home/matth/Projects");
        assert_eq!(
            working_dir_args("wezterm", &[], dir),
            vec!["start", "--cwd", "/home/matth/Projects"]
        );
        assert_eq!(
            working_dir_args("wezterm", &["start".into()], dir),
            vec!["--cwd", "/home/matth/Projects"]
        );
    }
}
