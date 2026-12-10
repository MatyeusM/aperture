use std::io;
use std::path::{Path, PathBuf};

/// A user-facing filesystem error.
#[derive(Debug, thiserror::Error)]
pub enum FsError {
    #[error("“{0}” does not exist")]
    NotFound(PathBuf),
    #[error("Permission denied: “{0}”")]
    PermissionDenied(PathBuf),
    #[error("“{0}” is not a folder")]
    NotADirectory(PathBuf),
    #[error("“{0}” already exists")]
    AlreadyExists(PathBuf),
    #[error("Invalid name: {0}")]
    InvalidName(String),
    #[error("The disk is full: “{0}”")]
    StorageFull(PathBuf),
    #[error("The filesystem is read-only: “{0}”")]
    ReadOnlyFilesystem(PathBuf),
    #[error("“{0}” is not inside the destination")]
    EscapesDestination(PathBuf),
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Message(String),
}

impl FsError {
    /// Map an I/O error to a message that names the path the user cares about.
    pub fn io(path: &Path, error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::NotFound(path.to_path_buf()),
            io::ErrorKind::PermissionDenied => Self::PermissionDenied(path.to_path_buf()),
            io::ErrorKind::AlreadyExists => Self::AlreadyExists(path.to_path_buf()),
            io::ErrorKind::NotADirectory => Self::NotADirectory(path.to_path_buf()),
            io::ErrorKind::StorageFull => Self::StorageFull(path.to_path_buf()),
            io::ErrorKind::ReadOnlyFilesystem => Self::ReadOnlyFilesystem(path.to_path_buf()),
            io::ErrorKind::InvalidFilename => {
                Self::InvalidName(format!("“{}”: {error}", path.display()))
            }
            _ => match error.raw_os_error() {
                // ENOSPC / EROFS on platforms whose ErrorKind lacks the
                // variants above (older mappings surface as Uncategorized).
                Some(28) => Self::StorageFull(path.to_path_buf()),
                Some(30) => Self::ReadOnlyFilesystem(path.to_path_buf()),
                Some(36) => Self::InvalidName(format!("“{}”: {error}", path.display())),
                _ => Self::Io(format!("{}: {error}", path.display())),
            },
        }
    }

    pub fn message(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }
}

/// An archive error with enough detail for the UI to choose a recovery path.
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("Unsupported archive format: {0}")]
    Unsupported(String),
    #[error("This archive needs a password")]
    PasswordRequired,
    #[error("The password is incorrect")]
    WrongPassword,
    #[error("The archive is corrupt or unreadable: {0}")]
    Corrupt(String),
    #[error("Missing tool: {0}. Install it and try again.")]
    MissingTool(&'static str),
    #[error("Unsafe path inside archive: “{0}”")]
    UnsafePath(String),
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Message(String),
}

impl ArchiveError {
    pub fn io(path: &Path, error: io::Error) -> Self {
        Self::Io(format!("{}: {error}", path.display()))
    }

    pub fn message(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }
}

impl From<io::Error> for ArchiveError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

impl From<zip::result::ZipError> for ArchiveError {
    fn from(error: zip::result::ZipError) -> Self {
        match error {
            zip::result::ZipError::Io(error) => Self::Io(error.to_string()),
            zip::result::ZipError::InvalidArchive(message) => Self::Corrupt(message.to_string()),
            zip::result::ZipError::UnsupportedArchive(message) => Self::Unsupported(message.into()),
            zip::result::ZipError::InvalidPassword => Self::WrongPassword,
            zip::result::ZipError::FileNotFound => Self::Corrupt("file not found".into()),
            _ => Self::Corrupt(error.to_string()),
        }
    }
}
