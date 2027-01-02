//! Saving and opening Lucerna Presenter files (ADR-0004).
//!
//! A presentation is one JSON file with a `.lucerna` extension. Every file
//! carries `schema_version`; older versions are migrated on open, newer ones
//! are refused with a clear message. Saves never leave a half-written file:
//! the new content goes to a temporary file beside the target and replaces it
//! in one step. Unsaved work is autosaved to a recovery folder.
//!
//! The file format lives here as its own types ([`format`]) so `serde` and
//! file I/O never leak into `lucerna-core`.

pub mod audience;
mod elements;
mod error;
pub mod format;
pub mod library;
mod migrate;
pub mod package;
mod paths;
pub mod recovery;
pub mod settings;
pub mod shows;
pub mod steps;
pub mod templates;
pub mod usage;
mod write;

use std::path::{Path, PathBuf};

pub use error::StorageError;
use lucerna_core::Presentation;
pub use migrate::CURRENT_VERSION;
pub use paths::{media_of, missing_media};

/// The extension of presentation files, without the dot.
pub const EXTENSION: &str = "lucerna";

/// Saves `presentation` to `path`, replacing any file there in one step.
///
/// Media beside the file (in its folder or below) is stored with a relative
/// path, so the folder can be moved or copied to another computer.
pub fn save(path: &Path, presentation: &Presentation) -> Result<(), StorageError> {
    let base = path.parent().unwrap_or(Path::new(""));
    let file =
        format::PresentationFile::from_core(presentation, |media| paths::to_stored(media, base));
    let json = serde_json::to_vec_pretty(&file).map_err(StorageError::encode)?;
    write::replace(path, &json)
}

/// Opens the presentation at `path`, migrating older file versions.
pub fn open(path: &Path) -> Result<Presentation, StorageError> {
    let bytes = std::fs::read(path).map_err(|e| StorageError::io(e, path))?;
    let base = path.parent().unwrap_or(Path::new(""));
    decode(&bytes, base)
}

/// Decodes file contents; relative media paths are resolved against `base`.
pub(crate) fn decode(bytes: &[u8], base: &Path) -> Result<Presentation, StorageError> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(StorageError::corrupt)?;
    let value = migrate::to_current(value, migrate::MIGRATIONS)?;
    let file: format::PresentationFile =
        serde_json::from_value(value).map_err(StorageError::corrupt)?;
    Ok(file.into_core(|media| paths::from_stored(media, base)))
}

/// Adds the `.lucerna` extension when `path` has none.
pub fn with_extension(path: &Path) -> PathBuf {
    if path.extension().is_some() {
        path.to_path_buf()
    } else {
        path.with_extension(EXTENSION)
    }
}
