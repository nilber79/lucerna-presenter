//! Autosaved copies of unsaved work, offered back after a crash.
//!
//! The desktop app chooses the folder (its own data folder) and calls
//! [`autosave`] while there are unsaved changes, [`discard`] after a real
//! save or when the operator throws the changes away, and [`list`] at start.

use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use lucerna_core::Presentation;
use serde::{Deserialize, Serialize};

use crate::{StorageError, format::PresentationData, migrate, write};

/// What a recovery file holds.
#[derive(Serialize, Deserialize)]
struct RecoveryFile {
    schema_version: u64,
    /// Where the presentation was last saved, if anywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original: Option<String>,
    /// When the copy was written, in seconds since 1970.
    saved_at: u64,
    presentation: PresentationData,
}

/// A recovered copy found at start.
#[derive(Debug, Clone, PartialEq)]
pub struct Recovered {
    /// The recovery file itself, for [`discard`].
    pub file: PathBuf,
    /// Where the presentation was last saved, if anywhere.
    pub original: Option<PathBuf>,
    /// When the copy was written, in seconds since 1970.
    pub saved_at: u64,
    /// The unsaved presentation.
    pub presentation: Presentation,
}

/// The recovery file for a presentation, named after its id.
pub fn file_for(folder: &Path, presentation: &Presentation) -> PathBuf {
    folder.join(format!("presentation-{}.recovery", presentation.id))
}

/// Writes an autosave of `presentation`. Media paths are stored in full.
pub fn autosave(
    folder: &Path,
    presentation: &Presentation,
    original: Option<&Path>,
) -> Result<PathBuf, StorageError> {
    std::fs::create_dir_all(folder).map_err(|e| StorageError::io(e, folder))?;
    let file = crate::format::PresentationFile::from_core(presentation, str::to_string);
    let saved_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    let recovery = RecoveryFile {
        schema_version: file.schema_version,
        original: original.map(|p| p.display().to_string()),
        saved_at,
        presentation: file.presentation,
    };
    let json = serde_json::to_vec(&recovery).map_err(StorageError::encode)?;
    let path = file_for(folder, presentation);
    write::replace(&path, &json)?;
    Ok(path)
}

/// Every readable recovery file in `folder`, newest first. Unreadable files
/// are skipped and returned separately so they can be reported.
pub fn list(folder: &Path) -> (Vec<Recovered>, Vec<(PathBuf, StorageError)>) {
    let mut found = Vec::new();
    let mut broken = Vec::new();
    let Ok(entries) = std::fs::read_dir(folder) else {
        return (found, broken);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("recovery") {
            continue;
        }
        match read(&path) {
            Ok(recovered) => found.push(recovered),
            Err(error) => broken.push((path, error)),
        }
    }
    found.sort_by_key(|a| std::cmp::Reverse(a.saved_at));
    (found, broken)
}

fn read(path: &Path) -> Result<Recovered, StorageError> {
    let bytes = std::fs::read(path).map_err(|e| StorageError::io(e, path))?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(StorageError::corrupt)?;
    let value = migrate::to_current(value, migrate::MIGRATIONS)?;
    let recovery: RecoveryFile = serde_json::from_value(value).map_err(StorageError::corrupt)?;
    let file = crate::format::PresentationFile {
        schema_version: recovery.schema_version,
        presentation: recovery.presentation,
    };
    Ok(Recovered {
        file: path.to_path_buf(),
        original: recovery.original.map(PathBuf::from),
        saved_at: recovery.saved_at,
        presentation: file.into_core(str::to_string),
    })
}

/// Removes a recovery file. A file that is already gone is not an error.
pub fn discard(file: &Path) -> Result<(), StorageError> {
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(StorageError::io(error, file))
        }
        _ => Ok(()),
    }
}
