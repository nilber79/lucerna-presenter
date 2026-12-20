//! App settings: things that belong to this computer, not to a
//! presentation (recent files, audio device, volume).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{StorageError, write};

/// How many recent presentations are remembered.
pub const RECENT_LIMIT: usize = 8;

/// Settings saved between runs. Unknown or missing fields fall back to
/// defaults, so older and newer builds can share the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Recently opened or saved presentations, newest first.
    pub recent: Vec<PathBuf>,
    /// The audio output for media, by the id the media layer gives it.
    /// `None` means the system default.
    pub audio_device: Option<String>,
    /// That device's name as last seen, to tell the operator which device
    /// is missing when it isn't connected.
    pub audio_device_name: Option<String>,
    /// Media volume as heard, 0.0 to 1.0.
    pub volume: f64,
    /// Media muted.
    pub muted: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            recent: Vec::new(),
            audio_device: None,
            audio_device_name: None,
            volume: 1.0,
            muted: false,
        }
    }
}

impl Settings {
    /// Reads settings, or the defaults if there are none yet or the file
    /// can't be read (a broken settings file must never stop the app).
    pub fn load(path: &Path) -> Settings {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Writes settings safely, creating the folder if needed.
    pub fn save(&self, path: &Path) -> Result<(), StorageError> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| StorageError::io(e, folder))?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(StorageError::encode)?;
        write::replace(path, &json)
    }

    /// Puts `path` first in the recent list.
    pub fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(RECENT_LIMIT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_list_is_newest_first_without_repeats() {
        let mut settings = Settings::default();
        for name in ["a", "b", "a", "c"] {
            settings.add_recent(Path::new(name));
        }
        let names: Vec<_> = settings
            .recent
            .iter()
            .map(|p| p.to_str().unwrap())
            .collect();
        assert_eq!(names, ["c", "a", "b"]);
        for i in 0..20 {
            settings.add_recent(Path::new(&format!("x{i}")));
        }
        assert_eq!(settings.recent.len(), RECENT_LIMIT);
    }

    #[test]
    fn missing_or_broken_settings_give_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(Settings::load(&path), Settings::default());
        std::fs::write(&path, b"{broken").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        std::fs::write(&path, br#"{"volume": 0.5, "future_field": 1}"#).unwrap();
        assert_eq!(Settings::load(&path).volume, 0.5);
    }

    #[test]
    fn settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("settings.json");
        let mut settings = Settings {
            audio_device: Some("Speakers".into()),
            muted: true,
            ..Settings::default()
        };
        settings.add_recent(Path::new("/x/a.lucerna"));
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
    }
}
