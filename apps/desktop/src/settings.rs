//! App settings as a GPUI entity: every change is written to disk at once.

use std::time::Duration;

use gpui::{Context, Task};
use lucerna_storage::settings::Settings;

use crate::folders;

/// Shared settings for the whole app.
pub struct AppSettings {
    settings: Settings,
    /// Writes the file a little after the last small change.
    soon: Option<Task<()>>,
}

impl AppSettings {
    /// Loads settings from disk, or defaults.
    pub fn load() -> Self {
        let mut settings = Settings::load(&folders::settings_file());
        settings.last_id = settings.highest_id();
        AppSettings {
            settings,
            soon: None,
        }
    }

    /// An id for something new, that nothing has or had. It is written
    /// with the new thing itself.
    pub fn fresh_id(&mut self) -> u32 {
        self.settings.fresh_id()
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

    /// Changes settings at once and saves them shortly after the last such
    /// change: for zooming with the wheel.
    pub fn update_soon(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        self.preview(change, cx);
        self.soon = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let _ = this.update(cx, |this, _| this.save());
        }));
    }

    /// Writes the settings to disk.
    pub fn save(&mut self) {
        if let Err(error) = self.settings.save(&folders::settings_file()) {
            eprintln!("Could not save settings: {error}");
        }
    }
}
