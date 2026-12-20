//! Replacing a file without ever leaving it half written.

use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

use crate::StorageError;

/// Writes `bytes` to a temporary file beside `path`, flushes it to disk and
/// renames it over `path`. Until the rename, the old file is untouched; the
/// rename itself replaces the file in one step on Windows, macOS and Linux.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    let temp = temp_path(path);
    let result = write_and_sync(&temp, bytes).and_then(|()| fs::rename(&temp, path));
    if let Err(error) = result {
        let _ = fs::remove_file(&temp);
        return Err(StorageError::io(error, path));
    }
    sync_folder(path);
    Ok(())
}

/// `.name.lucerna.saving` beside the target: hidden on macOS and Linux, and
/// never mistaken for a presentation.
pub(crate) fn temp_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(".{name}.saving"))
}

fn write_and_sync(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Makes the rename itself durable where the system allows it.
fn sync_folder(path: &Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent()
        && let Ok(folder) = File::open(if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        })
    {
        let _ = folder.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}
