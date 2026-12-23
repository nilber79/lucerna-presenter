//! Where Lucerna keeps things on this computer.

use std::path::PathBuf;

const APP_FOLDER: &str = "Lucerna Presenter";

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

/// Where new presentations are saved by default: `Documents\Lucerna
/// Presenter`. Created on first use.
pub fn presentations() -> PathBuf {
    let folder = dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_FOLDER);
    let _ = std::fs::create_dir_all(&folder);
    folder
}

/// The library: presentations saved one per file to use again, in
/// `Documents\Lucerna Presenter\Library`.
pub fn library() -> PathBuf {
    presentations().join("Library")
}
