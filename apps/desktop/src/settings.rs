//! App settings as a GPUI entity: every change is written to disk at once.

use gpui::Context;
use lucerna_storage::settings::Settings;

use crate::folders;

/// Shared settings for the whole app.
pub struct AppSettings {
    settings: Settings,
}

impl AppSettings {
    /// Loads settings from disk, or defaults.
    pub fn load() -> Self {
        AppSettings {
            settings: Settings::load(&folders::settings_file()),
        }
    }

    /// The current settings.
    pub fn get(&self) -> &Settings {
        &self.settings
    }

    /// Changes settings, saves them and tells observers.
    pub fn update(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        change(&mut self.settings);
        if let Err(error) = self.settings.save(&folders::settings_file()) {
            eprintln!("Could not save settings: {error}");
        }
        cx.notify();
    }

    /// Changes settings and tells observers without saving: for a fader
    /// being dragged. `save` writes them once the drag ends.
    pub fn preview(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        change(&mut self.settings);
        cx.notify();
    }

    /// Writes the settings to disk.
    pub fn save(&mut self) {
        if let Err(error) = self.settings.save(&folders::settings_file()) {
            eprintln!("Could not save settings: {error}");
        }
    }
}
