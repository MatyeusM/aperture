use std::io;
use std::path::Path;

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
