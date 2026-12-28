//! Where Lucerna keeps things on this computer.

use std::{path::PathBuf, sync::RwLock};

pub const APP_FOLDER: &str = "Lucerna Presenter";

/// The folder the operator chose for their files, instead of the usual one.
static CHOSEN: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Keeps the operator's files in `folder` from now on; `None` is the usual
/// place.
pub fn keep_in(folder: Option<PathBuf>) {
    if let Ok(mut chosen) = CHOSEN.write() {
        *chosen = folder;
    }
}

/// Lucerna's own data folder: settings and recovery copies.
pub fn app_data() -> PathBuf {
    dirs::data_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_FOLDER)
}

/// The settings file.
pub fn settings_file() -> PathBuf {
    app_data().join("settings.json")
}

/// What is on the screens, while Lucerna runs.
pub fn session_file() -> PathBuf {
    app_data().join("session.json")
}

/// Where web pages keep their cookies and sign-ins.
#[cfg_attr(
    not(all(feature = "web", not(target_os = "macos"))),
    allow(dead_code, reason = "only pages use it")
)]
pub fn web_profile() -> PathBuf {
    app_data().join("web")
}

/// The usage log.
pub fn usage_file() -> PathBuf {
    app_data().join("usage.jsonl")
}

/// What the people in the room sent.
pub fn audience_file() -> PathBuf {
    app_data().join("audience.json")
}

/// The speech recognition for captions, once it was downloaded.
pub fn speech() -> PathBuf {
    // The number goes up when another version of the files is needed.
    app_data().join("speech-1")
}

/// An update on its way.
pub fn updates() -> PathBuf {
    app_data().join("updates")
}

/// Autosaved copies of unsaved work.
pub fn recovery() -> PathBuf {
    app_data().join("recovery")
}

/// Older versions of runs of show.
pub fn backups() -> PathBuf {
    app_data().join("Backups")
}

/// Deleted runs of show.
pub fn deleted() -> PathBuf {
    app_data().join("Deleted")
}

/// Where the operator's files are unless they choose another folder:
/// `Documents\Lucerna Presenter`.
pub fn usual() -> PathBuf {
    dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_FOLDER)
}

/// Where the operator's files are: runs of show, and the library in it.
/// Created on first use.
pub fn presentations() -> PathBuf {
    let chosen = CHOSEN.read().ok().and_then(|c| c.clone());
    let folder = chosen.unwrap_or_else(usual);
    let _ = std::fs::create_dir_all(&folder);
    folder
}

/// The library: presentations saved one per file to use again, in the
/// folder `Library` of [`presentations`].
pub fn library() -> PathBuf {
    presentations().join("Library")
}
