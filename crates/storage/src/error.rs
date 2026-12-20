use std::{error::Error, fmt, io, path::Path};

/// Why a presentation could not be saved or opened. Messages are written for
/// the operator.
#[derive(Debug)]
pub enum StorageError {
    /// Reading or writing a file failed.
    Io {
        /// What failed.
        source: io::Error,
        /// The file involved.
        path: String,
    },
    /// The file is not a readable Lucerna presentation.
    Corrupt(String),
    /// The file was saved by a newer Lucerna version.
    TooNew {
        /// The file's schema version.
        found: u64,
        /// The newest version this build reads.
        supported: u64,
    },
    /// The presentation could not be turned into a file.
    Encode(String),
}

impl StorageError {
    pub(crate) fn io(source: io::Error, path: &Path) -> Self {
        StorageError::Io {
            source,
            path: path.display().to_string(),
        }
    }

    pub(crate) fn corrupt(error: impl fmt::Display) -> Self {
        StorageError::Corrupt(error.to_string())
    }

    pub(crate) fn encode(error: impl fmt::Display) -> Self {
        StorageError::Encode(error.to_string())
    }
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StorageError::Io { source, path } => write!(f, "{path}: {source}"),
            StorageError::Corrupt(detail) => {
                write!(f, "not a readable Lucerna presentation ({detail})")
            }
            StorageError::TooNew { found, supported } => write!(
                f,
                "saved by a newer Lucerna Presenter (file version {found}, this version reads up to {supported}); update Lucerna to open it"
            ),
            StorageError::Encode(detail) => write!(f, "could not prepare the file ({detail})"),
        }
    }
}

impl Error for StorageError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            StorageError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
