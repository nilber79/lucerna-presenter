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
    /// Which pair of Main's device channels it plays on: 0 is channels
    /// 1–2, 1 is 3–4 and so on.
    pub channel_pair: u32,
    /// The mixer's strips (M5).
    pub strips: StripSettings,
    /// The mixes after Main ("Mix 2", "Mix 3"); Main is the device,
    /// volume and mute above.
    pub mixes: Vec<MixSettings>,
    /// How much later sound plays than the mixer's own timing, in ms
    /// (negative: earlier), to line it up with the picture on this
    /// computer's screens.
    pub sound_delay_ms: i32,
    /// Folders the media library shows, in the operator's order.
    pub media_folders: Vec<PathBuf>,
    /// The boxes down the right of the Present screen, top to bottom, by
    /// what each shows: "output:<id>" or "next".
    pub monitor_boxes: Vec<String>,
    /// The outputs, in the operator's order. Empty until first set up:
    /// then the app makes an audience and a stage output.
    pub outputs: Vec<OutputSetting>,
    /// Whether media loops play their folder shuffled.
    pub loop_shuffle: bool,
    /// How long each image stays up in a media loop, in seconds.
    pub loop_image_seconds: u32,
    /// Whether browsers on the network can reach the show (phone remote,
    /// stage screen, API).
    pub remote_enabled: bool,
    /// The port browsers connect to.
    pub remote_port: u16,
    /// The PIN browsers need to change the show.
    pub remote_pin: String,
    /// The operator's timers, in order. Empty until first set up.
    pub timers: Vec<TimerSetting>,
    /// The operator's sequences, in order.
    pub sequences: Vec<SequenceSetting>,
    /// Variables, by name.
    pub variables: Vec<VariableSetting>,
    /// The width of Present's left dock (the run of show), in pixels.
    pub present_left_width: f32,
    /// The width of Present's right dock (outputs), in pixels.
    pub present_right_width: f32,
    /// The width of Prepare's left dock, in pixels.
    pub prepare_left_width: f32,
}

/// One sequence: steps run with one click.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SequenceSetting {
    /// Stable id.
    pub id: u32,
    /// The operator's name for it.
    pub name: String,
    /// Steps only run in turn, never on their own.
    #[serde(default)]
    pub in_order: bool,
    /// The steps.
    #[serde(default)]
    pub steps: Vec<StepSetting>,
}

/// One step of a sequence. `kind` names it ("show_slide", "next",
/// "clear_slide", "clear_background", "clear_all", "black", "start_loop",
/// "stop_loop", "start_timer", "timer_on_screen", "set_variable", "wait",
/// "wait_for_go");
/// `a`, `b` and `text` hold what it needs (item and slide, seconds, timer
/// id, on or off as 1 or 0, a folder).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepSetting {
    /// What the step does.
    pub kind: String,
    /// First number, if any.
    #[serde(default)]
    pub a: u64,
    /// Second number, if any.
    #[serde(default)]
    pub b: u64,
    /// Text, if any.
    #[serde(default)]
    pub text: String,
    /// A second text, if any (a variable's value).
    #[serde(default)]
    pub value: String,
}

/// A named value slides can show as `{name}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariableSetting {
    /// Its name.
    pub name: String,
    /// Its value.
    pub value: String,
}

/// One timer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimerSetting {
    /// Stable id.
    pub id: u32,
    /// The operator's name for it ("Service starts").
    pub name: String,
    /// "countdown", "countup" or "until".
    pub kind: String,
    /// Countdown: its length. Until: the time of day, in seconds after
    /// midnight. Count up: unused.
    #[serde(default)]
    pub seconds: u32,
}

/// One output: a window on a display showing the audience or stage view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputSetting {
    /// Stable id, for monitor boxes.
    pub id: u32,
    /// The operator's name for it, such as "Main screen" or "LED strip".
    pub name: String,
    /// What older versions showed: "audience" or "stage". Read only when
    /// `layout` is missing.
    #[serde(default)]
    pub role: String,
    /// The display it opens on, by the app's display key.
    #[serde(default)]
    pub display: Option<String>,
    /// The id of the layout it shows.
    #[serde(default)]
    pub layout: Option<String>,
    /// The width and height it draws at; missing means the display's own.
    #[serde(default)]
    pub resolution: Option<[u32; 2]>,
}

/// One mixer strip's fader, mute and sends.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StripSettings {
    /// Videos.
    pub video: StripSetting,
    /// Web pages.
    pub web: StripSetting,
}

/// A strip's fader, mute and which mixes it is sent to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StripSetting {
    /// Fader, 0.0 to 1.0 as heard.
    pub volume: f64,
    /// Muted.
    pub muted: bool,
    /// Sent to each mix, Main first.
    pub sends: Vec<bool>,
}

impl Default for StripSetting {
    fn default() -> Self {
        Self {
            volume: 1.0,
            muted: false,
            sends: vec![true],
        }
    }
}

impl StripSetting {
    /// Whether the strip is sent to mix `index` (Main is 0). Mixes not yet
    /// recorded get Main only.
    pub fn sends_to(&self, index: usize) -> bool {
        self.sends.get(index).copied().unwrap_or(index == 0)
    }

    /// Sends the strip to mix `index`, or stops.
    pub fn set_send(&mut self, index: usize, on: bool) {
        while self.sends.len() <= index {
            let next = self.sends.len();
            self.sends.push(next == 0);
        }
        self.sends[index] = on;
    }
}

/// A mix after Main.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixSettings {
    /// Whether it plays.
    pub enabled: bool,
    /// Its device, by the media layer's id; `None` is the system default.
    pub device: Option<String>,
    /// That device's name as last seen.
    pub device_name: Option<String>,
    /// Fader, 0.0 to 1.0 as heard.
    pub volume: f64,
    /// Muted.
    pub muted: bool,
    /// Which pair of the device's channels it plays on (0 is 1–2).
    pub channel_pair: u32,
}

impl Default for MixSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            device: None,
            device_name: None,
            volume: 1.0,
            muted: false,
            channel_pair: 0,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            recent: Vec::new(),
            audio_device: None,
            audio_device_name: None,
            volume: 1.0,
            muted: false,
            channel_pair: 0,
            strips: StripSettings::default(),
            mixes: Vec::new(),
            sound_delay_ms: 0,
            media_folders: Vec::new(),
            monitor_boxes: vec!["output:1".into(), "output:2".into()],
            outputs: Vec::new(),
            loop_shuffle: false,
            loop_image_seconds: 8,
            remote_enabled: false,
            remote_port: 7380,
            remote_pin: String::new(),
            timers: Vec::new(),
            sequences: Vec::new(),
            variables: Vec::new(),
            present_left_width: 260.0,
            present_right_width: 400.0,
            prepare_left_width: 400.0,
        }
    }
}

impl Settings {
    /// Mix `index` after Main (0 is "Mix 2"), with defaults if not set yet.
    pub fn mix(&self, index: usize) -> MixSettings {
        self.mixes.get(index).cloned().unwrap_or_default()
    }

    /// Changes mix `index` after Main, adding defaults up to it if needed.
    pub fn mix_mut(&mut self, index: usize) -> &mut MixSettings {
        while self.mixes.len() <= index {
            self.mixes.push(MixSettings::default());
        }
        &mut self.mixes[index]
    }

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
