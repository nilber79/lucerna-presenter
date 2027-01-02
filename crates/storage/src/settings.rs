//! App settings: things that belong to this computer, not to a
//! presentation (recent files, audio device, volume).

use std::path::{Path, PathBuf};

use lucerna_core::{
    audience::Poll,
    effects::Effects,
    lights::{Light, LightScene},
};
use serde::{Deserialize, Serialize};

use crate::{StorageError, write};

/// How many recent presentations are remembered.
pub const RECENT_LIMIT: usize = 8;

/// Settings saved between runs. Unknown or missing fields fall back to
/// defaults, so older and newer builds can share the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The highest id that anything in here was ever given. What was deleted
    /// keeps its own: a slide or action that used it must not find
    /// something else in its place.
    pub last_id: u32,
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
    /// The operator's name for the first mix; empty is "Main".
    pub main_mix_name: String,
    /// The first mix's equalizer, compressor and limiter.
    pub main_effects: Effects,
    /// The mixes after Main; Main is the device, volume and mute above.
    pub mixes: Vec<MixSettings>,
    /// How much later sound plays than the mixer's own timing, in ms
    /// (negative: earlier), to line it up with the picture on this
    /// computer's screens.
    pub sound_delay_ms: i32,
    /// Folders the media library shows, in the operator's order.
    pub media_folders: Vec<PathBuf>,
    /// Web pages and lyric videos in the media library.
    pub web_pages: Vec<WebPageSetting>,
    /// The boxes down the right of the Present screen, top to bottom, by
    /// what each shows: "output:<id>" or "next", with "|half" for a box
    /// that takes half the width.
    pub monitor_boxes: Vec<String>,
    /// The outputs, in the operator's order. Empty until first set up:
    /// then the app makes an audience and a stage output.
    pub outputs: Vec<OutputSetting>,
    /// Whether the mouse can't go to displays with an output that is on.
    pub keep_mouse_off: bool,
    /// Whether video goes straight from the graphics card to the outputs,
    /// where Lucerna can do that (Windows).
    pub video_on_card: bool,
    /// Whether the operator can't change the outputs by accident.
    pub outputs_locked: bool,
    /// Whether media loops play their folder shuffled.
    pub loop_shuffle: bool,
    /// How long each image stays up in a media loop, in seconds.
    pub loop_image_seconds: u32,
    /// Whether to ask once a day if a newer Lucerna is out.
    pub check_updates: bool,
    /// Whether browsers on the network can reach the show (phone remote,
    /// stage screen, API).
    pub remote_enabled: bool,
    /// The port browsers connect to.
    pub remote_port: u16,
    /// The PIN browsers need to change the show.
    pub remote_pin: String,
    /// Whether OSC messages can change the show. They carry no PIN.
    pub osc_enabled: bool,
    /// The operator's timers, in order. Empty until first set up.
    pub timers: Vec<TimerSetting>,
    /// The operator's sequences, in order.
    pub sequences: Vec<SequenceSetting>,
    /// What Lucerna does by itself on a day and at a time.
    pub events: Vec<EventSetting>,
    /// Layouts that got another name: the old id and the new one. Slides in
    /// files that aren't open may still say the old one.
    pub renamed_layouts: Vec<(String, String)>,
    /// How Bible passages are shown.
    pub scripture: ScriptureSetting,
    /// The displays the operator named.
    pub displays: Vec<DisplaySetting>,
    /// Saved looks of the outputs.
    pub looks: Vec<LookSetting>,
    /// Variables, by name.
    pub variables: Vec<VariableSetting>,
    /// Details of songs besides title, artist and album ("Website").
    pub song_fields: Vec<String>,
    /// What the operator wrote about songs.
    pub songs: Vec<SongInfo>,
    /// Playlists of music, videos and pictures.
    pub playlists: Vec<PlaylistSetting>,
    /// The buttons that each play a short sound.
    pub sound_pads: Vec<SoundPad>,
    /// The metronome.
    pub metronome: MetronomeSetting,
    /// Whether outputs can have a key for a video switcher.
    pub fill_and_key: bool,
    /// Whether outputs can go over the network with NDI.
    pub ndi: bool,
    /// Whether outputs can go over the network with OMT.
    pub omt: bool,
    /// Whether outputs can go to Blackmagic cards.
    pub decklink: bool,
    /// Whether plans can come from Planning Center.
    pub planning_center: bool,
    /// Whether strips and mixes have effects.
    pub effects: bool,
    /// Chords over the words, for the band.
    pub chords: ChordsSetting,
    /// Stage lights over DMX.
    pub lights: LightsSetting,
    /// Questions and polls from the people in the room.
    pub audience: AudienceSetting,
    /// Snow, confetti and so on, for slides and overlays.
    pub visual_effects: bool,
    /// What is being said, as text on the screens.
    pub captions: CaptionsSetting,
    /// The timecode slides and actions can follow.
    pub timecode: TimecodeSetting,
    /// Tags of templates and layouts, by what they are and their name
    /// ("template:Welcome") or id ("layout:slides").
    pub design_tags: std::collections::BTreeMap<String, Vec<String>>,
    /// Keys the operator changed. What isn't here has its usual keys.
    pub shortcuts: Vec<ShortcutSetting>,
    /// MIDI devices Lucerna doesn't listen to, by name.
    pub midi_off: Vec<String>,
    /// Messages the operator can show over the slides.
    pub messages: Vec<MessageSetting>,
    /// Designs shown over the slides or the stage; each is a file in the
    /// library with the same name.
    pub overlays: Vec<OverlaySetting>,
    /// The designer shows no rulers and guides.
    pub hide_rulers: bool,
    /// Light or dark.
    pub theme: ThemeSetting,
    /// The language of the interface, such as "es"; `None` is the
    /// computer's.
    pub language: Option<String>,
    /// The font new text starts with; `None` is Lucerna's own.
    pub new_text_font: Option<String>,
    /// Who can use Lucerna on this computer, and what each may change.
    /// Besides these there is always full access.
    pub profiles: Vec<ProfileSetting>,
    /// The profile in use, by id; 0 is full access.
    pub profile: u32,
    /// The PIN for full access, not readable; empty is none.
    pub full_access_pin: String,
    /// Places and sizes in the designer are in percent, not pixels.
    pub places_in_percent: bool,
    /// Prepare's left bar is folded away.
    pub prepare_left_hidden: bool,
    /// Whether the list of pages in Library, Setup and Outputs shows only
    /// its icons.
    pub pages_folded: bool,
    /// Words that are spelled wrong aren't marked.
    pub no_spell_check: bool,
    /// Where the weather variables are for.
    pub weather: WeatherSetting,
    /// The operator's own key for looking on Pixabay; empty is none.
    pub pixabay_key: String,
    /// The operator's own key for looking on Pexels; empty is none.
    pub pexels_key: String,
    /// The width of Present's left dock (the run of show), in pixels.
    pub present_left_width: f32,
    /// The width of Present's right dock (outputs), in pixels.
    #[serde(rename = "present_side_width")]
    pub present_right_width: f32,
    /// The width of Prepare's left dock, in pixels. Its name in the file is
    /// new because the screen is: an old width would crowd the slide.
    #[serde(rename = "prepare_dock_width")]
    pub prepare_left_width: f32,
    /// How Present shows slides: "grid", "list" or "lyrics".
    pub present_view: String,
    /// How large Present shows them; 1 is the usual size.
    pub present_zoom: f32,
    /// Whether media shows as a list instead of pictures.
    pub media_as_list: bool,
    /// What can be sent to other equipment.
    pub commands: Vec<CommandSetting>,
    /// The TVs and projectors controlled over the network.
    pub tvs: Vec<TvSetting>,
    /// TVs and projectors controlled as one.
    pub tv_groups: Vec<TvGroupSetting>,
    /// Where runs of show and the library are kept; `None` is the usual
    /// folder in Documents.
    pub files_folder: Option<PathBuf>,
}

/// The keys that do one thing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutSetting {
    /// What they do: "next", "black" and so on, or "action:3" for the
    /// operator's action 3.
    pub what: String,
    /// The keys, such as "ctrl-shift-g". Empty for none.
    pub keys: Vec<String>,
    /// MIDI presses that do it too, such as "note/1/60": the kind, the
    /// channel and the number.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub midi: Vec<String>,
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
    /// What runs it besides a click.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<TriggerSetting>,
    /// Left out of Present.
    #[serde(default)]
    pub hidden: bool,
}

/// Something the calendar does at a time.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventSetting {
    /// Stable id.
    pub id: u32,
    /// The operator's name for it.
    pub name: String,
    /// The time, in seconds after midnight.
    pub seconds: u32,
    /// The days.
    pub repeat: RepeatSetting,
    /// What it does, in order.
    pub steps: Vec<StepSetting>,
    /// Switched off.
    pub off: bool,
    /// Days it is left out ("2026-12-27").
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skip: Vec<String>,
}

/// The days of a calendar event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatSetting {
    /// One day ("2026-12-24").
    Once(String),
    /// Days of the week.
    Weekly {
        /// The days, a bit each from Monday (1) to Sunday (64).
        days: u8,
        /// Every so many weeks.
        every: u32,
        /// From this day on; empty is always.
        from: String,
    },
    /// One day of a week of every month.
    Monthly {
        /// First (1) to fourth (4), or last (0).
        week: u8,
        /// The day, from Monday (0).
        day: u8,
    },
}

impl Default for RepeatSetting {
    fn default() -> Self {
        RepeatSetting::Once(String::new())
    }
}

/// Something that runs an action by itself: "timer" or "playlist"
/// (`a` its id), "video" (`text` its file) or "start".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TriggerSetting {
    /// What it waits for.
    pub kind: String,
    /// First number, if any.
    pub a: u64,
    /// Second number, if any.
    pub b: u64,
    /// Text, if any.
    pub text: String,
}

/// A web page in the media library.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebPageSetting {
    /// The operator's name for it; empty until given.
    pub name: String,
    /// Its address.
    pub address: String,
}

/// A look: how the outputs are set, kept under a name.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LookSetting {
    /// Stable id.
    pub id: u32,
    /// The operator's name for it.
    pub name: String,
    /// Each output's state.
    pub outputs: Vec<LookOutput>,
}

/// One output of a look.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LookOutput {
    /// The output's id.
    pub id: u32,
    /// Whether it is on.
    pub on: bool,
    /// The layout it shows.
    pub layout: String,
    /// The display it opens on.
    pub display: Option<String>,
    /// The size it draws at; `None` is the display's own.
    pub resolution: Option<[u32; 2]>,
    /// How long slides fade into each other, in milliseconds. `None` in
    /// looks saved before these were kept: they leave the display, size and
    /// fade alone.
    pub fade_ms: Option<u32>,
}

/// One step of a sequence. `kind` names it ("show_slide", "next",
/// "wait" and so on; the app's `sequences.rs` lists them all). `a`, `b` and `text` hold what it needs (item and slide, seconds, timer
/// id, on or off as 1 or 0, a folder).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

/// What the operator wrote about a song, by the names of the details. What
/// isn't here is as the song's file says.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SongInfo {
    /// The song's file.
    pub path: PathBuf,
    /// The details, such as "Artist".
    pub details: std::collections::BTreeMap<String, String>,
}

/// A playlist: files from any folder, played one after another.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaylistSetting {
    /// Stable id.
    pub id: u32,
    /// The operator's name for it.
    pub name: String,
    /// What it plays, in order.
    pub items: Vec<PlaylistItem>,
    /// How long each picture stays up, in seconds.
    pub picture_seconds: u32,
    /// How long one song fades into the next, in seconds.
    pub fade_seconds: u32,
    /// Starts over after the last item.
    pub repeat: bool,
    /// Plays in a random order.
    pub shuffle: bool,
}

impl Default for PlaylistSetting {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            items: Vec::new(),
            picture_seconds: 8,
            fade_seconds: 2,
            repeat: true,
            shuffle: false,
        }
    }
}

/// One file of a playlist.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaylistItem {
    /// The file.
    pub path: PathBuf,
    /// This picture's own time, instead of the playlist's.
    pub seconds: Option<u32>,
}

/// A message shown over the slides.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MessageSetting {
    /// Stable id.
    pub id: u32,
    /// The operator's name for it ("Nursery").
    pub name: String,
    /// The words. `{name}` shows a variable.
    pub text: String,
    /// The template it looks like; `None` is a bar along the bottom.
    pub template: Option<String>,
    /// Seconds until it goes away by itself; 0 stays until taken off.
    pub hide_after: u32,
    /// Left out of Present.
    pub hidden: bool,
    /// Which screens it is on.
    pub place: PlaceSetting,
}

/// A button that plays a short sound.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundPad {
    /// Stable id.
    pub id: u32,
    /// The words on it.
    pub name: String,
    /// The sound file.
    pub path: PathBuf,
}

/// Something to send to other equipment: a web request, OSC, text or MIDI.
/// One struct for all kinds, so changing the kind loses nothing typed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommandSetting {
    /// Stable id.
    pub id: u32,
    /// The operator's name for it ("House lights down").
    pub name: String,
    /// "web", "companion", "obs", "osc", "text" or "midi".
    pub kind: String,
    /// Web: "get", "post" or "put". Text: "tcp" or "udp". MIDI: "note",
    /// "note_on", "note_off", "control" or "program". OBS: "scene",
    /// "record_start", "record_stop", "stream_start", "stream_stop",
    /// "camera_start", "camera_stop", "replay", "mute" or "unmute".
    /// Companion: "press", "down" or "up".
    pub how: String,
    /// The web address, or the computer and port.
    pub address: String,
    /// Web: a header. OBS: the password. OSC: the OSC address. MIDI: the
    /// device.
    pub extra: String,
    /// Web: what is sent along. OBS: the scene or audio source. Companion:
    /// the button. OSC: the values. Text: the text. `{name}` is a variable.
    pub text: String,
    /// MIDI: the channel, 1 to 16.
    pub channel: u8,
    /// MIDI: the note, controller or program.
    pub number: u8,
    /// MIDI: the velocity or value.
    pub value: u8,
    /// Companion: the custom variables it sets, before the button.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<CompanionVariable>,
    /// Left out of Present.
    pub hidden: bool,
}

/// A custom variable of Companion that a command sets.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompanionVariable {
    /// Its name in Companion.
    pub name: String,
    /// The value it gets. `{name}` is a variable of Lucerna.
    pub value: String,
}

impl Default for CommandSetting {
    fn default() -> Self {
        CommandSetting {
            id: 0,
            name: String::new(),
            kind: "web".into(),
            how: String::new(),
            address: String::new(),
            extra: String::new(),
            text: String::new(),
            channel: 1,
            number: 60,
            value: 127,
            variables: Vec::new(),
            hidden: false,
        }
    }
}

/// A TV or projector controlled over the network.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TvSetting {
    /// Stable id.
    pub id: u32,
    /// The operator's name for it.
    pub name: String,
    /// "lg", "sony", "roku", "pjlink" or "commands".
    pub kind: String,
    /// Its IP address.
    pub address: String,
    /// Its network card's address, to wake it.
    pub mac: String,
    /// Its keycode, key or password.
    pub code: String,
    /// The HDMI input it goes to when turned on; 0 leaves it alone.
    pub input: u8,
    /// The commands that turn it on, turn it off and set its input, by id;
    /// 0 is none.
    pub on_command: u32,
    /// See `on_command`.
    pub off_command: u32,
    /// See `on_command`.
    pub input_command: u32,
}

/// TVs and projectors controlled as one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TvGroupSetting {
    /// Stable id. No TV has the same one, so steps can name either.
    pub id: u32,
    /// The operator's name for it.
    pub name: String,
    /// The TVs in it, by id.
    pub tvs: Vec<u32>,
}

/// Something a profile may or may not do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Right {
    /// Change runs of show, songs, slides and the rest of the library.
    Slides,
    /// Use the mixer and the Sound screen.
    Sound,
    /// Turn outputs on and off, and give them another layout.
    SwitchOutputs,
    /// Set up outputs, layouts, looks and TVs.
    Outputs,
    /// Set up timers, messages, actions and Lucerna itself.
    Setup,
}

impl Right {
    /// All of them, in the order to list them.
    pub const ALL: [Right; 5] = [
        Right::Slides,
        Right::Sound,
        Right::SwitchOutputs,
        Right::Outputs,
        Right::Setup,
    ];
}

/// Someone who uses Lucerna, or a role such as "Slides volunteer".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileSetting {
    /// Stable id, never 0.
    pub id: u32,
    /// The operator's name for it.
    pub name: String,
    /// What it may do besides running the show.
    pub rights: Vec<Right>,
}

/// The colors of the operator's window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeSetting {
    /// Light words on dark.
    #[default]
    Dark,
    /// Dark words on light.
    Light,
    /// What the system's settings say.
    System,
}

/// Which screens a message or overlay is on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceSetting {
    /// Over the slides, wherever they show.
    #[default]
    Audience,
    /// On outputs that show a stage layout.
    Stage,
    /// On these outputs, by id.
    Outputs(Vec<u32>),
}

/// A design shown over the slides or the stage.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlaySetting {
    /// Stable id.
    pub id: u32,
    /// Its name, and its design's file name.
    pub name: String,
    /// Which screens it is on.
    pub place: PlaceSetting,
    /// Seconds until it goes away by itself; 0 stays until taken off.
    pub hide_after: u32,
    /// Left out of Present.
    pub hidden: bool,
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
    /// Until: the days it counts, as bits from Monday, and
    /// [`TimerSetting::CHOSEN`]. Without that it is from an older version,
    /// where 0 was every day.
    #[serde(default)]
    pub days: u8,
    /// Until: switched off.
    #[serde(default)]
    pub off: bool,
    /// Left out of Present.
    #[serde(default)]
    pub hidden: bool,
}

impl TimerSetting {
    /// Says that no days among [`TimerSetting::days`] means never.
    pub const CHOSEN: u8 = 0x80;

    /// The days it counts, as bits from Monday.
    pub fn on_days(&self) -> u8 {
        match self.days {
            0 => 0x7f,
            days => days & 0x7f,
        }
    }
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
    /// How long slides fade into each other, in milliseconds; 0 to cut.
    #[serde(default)]
    pub fade_ms: u32,
    /// The parts of its picture that go to places of their own; empty when
    /// the whole picture fills one display.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slices: Vec<SliceSetting>,
    /// How slices that overlap are blended.
    #[serde(default)]
    pub blend: BlendSetting,
    /// Its key for a video switcher, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<KeySetting>,
    /// How it goes over the network with NDI, if it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ndi: Option<NetworkSetting>,
    /// How it goes over the network with OMT, if it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub omt: Option<NetworkSetting>,
    /// The Blackmagic card or box it goes to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decklink: Option<DeckLinkSetting>,
}

/// How an output goes to a Blackmagic card or box.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeckLinkSetting {
    /// The name of the card.
    pub card: String,
    /// The signal it gives, such as "1080p5994"; empty for the usual one.
    pub signal: String,
    /// Whether it gives a key on its second connector.
    pub key: bool,
}

/// How an output goes over the network with NDI or OMT.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkSetting {
    /// Pictures per second.
    pub fps: u32,
    /// Whether what is behind the slides is see-through.
    pub clear: bool,
}

impl Default for NetworkSetting {
    fn default() -> Self {
        Self {
            fps: 30,
            clear: false,
        }
    }
}

/// The key of an output: its picture in white on black, on a display of its
/// own, that tells a video switcher what to lay over a camera.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeySetting {
    /// The display it is on, by the app's display key.
    pub display: Option<String>,
    /// Whether slides keep their backgrounds, which cover the camera.
    pub backgrounds: bool,
}

/// A part of an output's picture and where it is shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SliceSetting {
    /// The operator's name for it, such as "Left projector".
    pub name: String,
    /// The display it is on, by the app's display key.
    #[serde(default)]
    pub display: Option<String>,
    /// The part of the picture: left, top, width and height, in the
    /// picture's pixels.
    pub from: [u32; 4],
    /// Where its top left corner is on the display, in the display's
    /// pixels.
    #[serde(default)]
    pub at: [i32; 2],
    /// How wide it is there. The height follows.
    pub width: u32,
}

/// How projectors that overlap are blended into one picture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BlendSetting {
    /// Whether each slice fades out where another one overlaps it.
    pub on: bool,
    /// The projectors' gamma, in tenths.
    pub curve: u32,
}

impl Default for BlendSetting {
    fn default() -> Self {
        Self {
            on: true,
            curve: 22,
        }
    }
}

/// The operator's name for a display.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplaySetting {
    /// The app's key for the display.
    pub key: String,
    /// The name.
    pub name: String,
}

/// Stage lights over DMX.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LightsSetting {
    /// Whether they are used at all.
    pub on: bool,
    /// Whether they are sent as Art-Net instead of sACN.
    pub art_net: bool,
    /// The address of the node or program. Empty for everyone who listens.
    pub address: String,
    /// The lights.
    pub lights: Vec<Light>,
    /// Their scenes.
    pub scenes: Vec<LightScene>,
}

/// Questions and polls from the people in the room.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudienceSetting {
    /// Whether they are used at all.
    pub on: bool,
    /// Whether questions are taken now.
    pub taking: bool,
    /// Whether the page asks for a name.
    pub names: bool,
    /// The heading of the page.
    pub title: String,
    /// Which screens show them.
    pub place: PlaceSetting,
    /// The template a question shows in. `None` is Lucerna's own look.
    pub template: Option<String>,
    /// The color of the bars and names. `None` is gold.
    pub color: Option<String>,
    /// The polls.
    pub polls: Vec<Poll>,
}

impl Default for AudienceSetting {
    fn default() -> Self {
        Self {
            on: false,
            taking: true,
            names: true,
            title: String::new(),
            place: PlaceSetting::Audience,
            template: None,
            color: None,
            polls: Vec::new(),
        }
    }
}

/// How the band sees chords.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChordsSetting {
    /// Whether they are used at all.
    pub on: bool,
    /// Their color, as "#rrggbb"; `None` is Lucerna's gold.
    pub color: Option<String>,
}

/// Captions of what is being said.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionsSetting {
    /// Whether they are used at all.
    pub on: bool,
    /// The audio input they listen to, by the media layer's id.
    pub input: Option<String>,
    /// That input's name as last seen.
    pub input_name: Option<String>,
    /// The language that is spoken, such as "en". `None` is Lucerna's own.
    pub language: Option<String>,
    /// Which screens show them.
    pub place: PlaceSetting,
    /// How many lines there are at most.
    pub lines: u8,
    /// The size of the letters, in percent of the picture's height.
    pub size: f32,
    /// At the top of the picture instead of the bottom.
    pub top: bool,
}

impl Default for CaptionsSetting {
    fn default() -> Self {
        Self {
            on: false,
            input: None,
            input_name: None,
            language: None,
            place: PlaceSetting::Audience,
            lines: 2,
            size: 5.0,
            top: false,
        }
    }
}

/// Where a timecode comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TimecodeSetting {
    /// Whether it is used at all.
    pub on: bool,
    /// The audio input it is heard on, by the media layer's id. `None` is
    /// MIDI.
    pub input: Option<String>,
    /// That input's name as last seen.
    pub input_name: Option<String>,
    /// Whether slides and actions follow it now.
    pub follow: bool,
    /// How many pictures a second it had last: 24, 25 or 30.
    pub rate: u8,
}

impl Default for TimecodeSetting {
    fn default() -> Self {
        Self {
            on: false,
            input: None,
            input_name: None,
            follow: true,
            rate: 30,
        }
    }
}

/// One mixer strip's fader, mute and sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StripSettings {
    /// Videos.
    pub video: StripSetting,
    /// Music and sounds.
    pub audio: StripSetting,
    /// Web pages.
    pub web: StripSetting,
    /// The metronome. It is for the musicians, so it isn't sent to Main
    /// until someone asks for that.
    pub click: StripSetting,
}

impl Default for StripSettings {
    fn default() -> Self {
        Self {
            video: StripSetting::default(),
            audio: StripSetting::default(),
            web: StripSetting::default(),
            click: StripSetting {
                sends: vec![false],
                ..StripSetting::default()
            },
        }
    }
}

/// The metronome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MetronomeSetting {
    /// Whether Lucerna shows it at all.
    pub on: bool,
    /// Beats a minute.
    pub tempo: u32,
    /// Beats in a bar.
    pub bar: u32,
    /// Whether the first beat of a bar sounds higher.
    pub accent: bool,
    /// Clicks in a beat.
    pub split: u32,
    /// Whether it takes the tempo of the song on the screens.
    pub follow: bool,
}

impl MetronomeSetting {
    /// The slowest and the fastest tempo.
    pub const TEMPOS: std::ops::RangeInclusive<u32> = 30..=300;
}

impl Default for MetronomeSetting {
    fn default() -> Self {
        Self {
            on: false,
            tempo: 100,
            bar: 4,
            accent: true,
            split: 1,
            follow: true,
        }
    }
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
    /// Its equalizer, compressor and limiter.
    pub effects: Effects,
}

impl Default for StripSetting {
    fn default() -> Self {
        Self {
            volume: 1.0,
            muted: false,
            sends: vec![true],
            effects: Effects::default(),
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
    /// Whether it is on the desk and plays.
    pub enabled: bool,
    /// The operator's name for it; empty is "Mix 2" and so on.
    pub name: String,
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
    /// Its equalizer, compressor and limiter.
    pub effects: Effects,
}

impl Default for MixSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            name: String::new(),
            device: None,
            device_name: None,
            volume: 1.0,
            muted: false,
            channel_pair: 0,
            effects: Effects::default(),
        }
    }
}

impl Settings {
    /// An id for something new, that nothing has or had.
    pub fn fresh_id(&mut self) -> u32 {
        self.last_id = self.highest_id() + 1;
        self.last_id
    }

    /// The highest id that is or was in use.
    pub fn highest_id(&self) -> u32 {
        let lights = &self.lights;
        (self.timers.iter().map(|x| x.id))
            .chain(self.sequences.iter().map(|x| x.id))
            .chain(self.events.iter().map(|x| x.id))
            .chain(self.playlists.iter().map(|x| x.id))
            .chain(self.sound_pads.iter().map(|x| x.id))
            .chain(lights.lights.iter().map(|x| x.id))
            .chain(lights.scenes.iter().map(|x| x.id))
            .chain(self.audience.polls.iter().map(|x| x.id))
            .chain(self.messages.iter().map(|x| x.id))
            .chain(self.overlays.iter().map(|x| x.id))
            .chain(self.profiles.iter().map(|x| x.id))
            .chain(self.commands.iter().map(|x| x.id))
            .chain(self.tvs.iter().map(|x| x.id))
            .chain(self.tv_groups.iter().map(|x| x.id))
            .fold(self.last_id, u32::max)
    }

    /// The profile in use; `None` is full access.
    pub fn current_profile(&self) -> Option<&ProfileSetting> {
        self.profiles.iter().find(|p| p.id == self.profile)
    }

    /// Whether whoever uses Lucerna now may do this.
    pub fn may(&self, right: Right) -> bool {
        self.current_profile().is_none_or(|p| {
            p.rights.contains(&right)
                // Who sets the outputs up can turn them on, too.
                || right == Right::SwitchOutputs && p.rights.contains(&Right::Outputs)
        })
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            recent: Vec::new(),
            last_id: 0,
            audio_device: None,
            audio_device_name: None,
            volume: 1.0,
            muted: false,
            channel_pair: 0,
            strips: StripSettings::default(),
            main_mix_name: String::new(),
            main_effects: Effects::default(),
            mixes: Vec::new(),
            sound_delay_ms: 0,
            media_folders: Vec::new(),
            web_pages: Vec::new(),
            monitor_boxes: vec!["output:1|half".into(), "output:2|half".into()],
            outputs: Vec::new(),
            loop_shuffle: false,
            loop_image_seconds: 8,
            check_updates: true,
            keep_mouse_off: true,
            video_on_card: true,
            outputs_locked: false,
            remote_enabled: false,
            remote_port: 7380,
            remote_pin: String::new(),
            osc_enabled: false,
            timers: Vec::new(),
            sequences: Vec::new(),
            events: Vec::new(),
            renamed_layouts: Vec::new(),
            hide_rulers: false,
            theme: ThemeSetting::Dark,
            language: None,
            new_text_font: None,
            profiles: Vec::new(),
            profile: 0,
            full_access_pin: String::new(),
            places_in_percent: false,
            prepare_left_hidden: false,
            pages_folded: false,
            no_spell_check: false,
            weather: WeatherSetting::default(),
            pixabay_key: String::new(),
            pexels_key: String::new(),
            scripture: ScriptureSetting::default(),
            variables: Vec::new(),
            song_fields: Vec::new(),
            songs: Vec::new(),
            sound_pads: Vec::new(),
            metronome: MetronomeSetting::default(),
            fill_and_key: false,
            ndi: false,
            omt: false,
            decklink: false,
            planning_center: false,
            effects: false,
            chords: ChordsSetting::default(),
            lights: LightsSetting::default(),
            audience: AudienceSetting::default(),
            visual_effects: false,
            captions: CaptionsSetting::default(),
            timecode: TimecodeSetting::default(),
            playlists: Vec::new(),
            messages: Vec::new(),
            overlays: Vec::new(),
            shortcuts: Vec::new(),
            design_tags: Default::default(),
            midi_off: Vec::new(),
            displays: Vec::new(),
            looks: Vec::new(),
            present_left_width: 260.0,
            present_right_width: 320.0,
            prepare_left_width: 320.0,
            present_view: "grid".into(),
            present_zoom: 1.0,
            media_as_list: false,
            commands: Vec::new(),
            tvs: Vec::new(),
            tv_groups: Vec::new(),
            files_folder: None,
        }
    }
}

impl Settings {
    /// Points everything kept in the folder `from` to the same place in
    /// `to`, where that is there: recent runs of show, playlists, what
    /// actions open and play, and so on.
    pub fn move_paths(&mut self, from: &Path, to: &Path) {
        fn walk(value: &mut serde_json::Value, from: &Path, to: &Path) {
            use serde_json::Value;
            match value {
                Value::String(text) => {
                    let there = Path::new(text.as_str())
                        .strip_prefix(from)
                        .map(|rest| {
                            if rest.as_os_str().is_empty() {
                                to.to_path_buf()
                            } else {
                                to.join(rest)
                            }
                        })
                        .ok()
                        .filter(|path| path.exists());
                    if let Some(there) = there {
                        *text = there.to_string_lossy().into_owned();
                    }
                }
                Value::Array(list) => list.iter_mut().for_each(|v| walk(v, from, to)),
                Value::Object(fields) => fields.values_mut().for_each(|v| walk(v, from, to)),
                _ => {}
            }
        }
        let Ok(mut value) = serde_json::to_value(&*self) else {
            return;
        };
        walk(&mut value, from, to);
        if let Ok(moved) = serde_json::from_value(value) {
            *self = moved;
        }
    }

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

    /// What mix `index` is called (0 is Main).
    pub fn mix_name(&self, index: usize) -> String {
        let (given, usual) = match index.checked_sub(1) {
            None => (self.main_mix_name.clone(), "Main".to_string()),
            Some(extra) => (self.mix(extra).name, format!("Mix {}", index + 1)),
        };
        if given.trim().is_empty() {
            usual
        } else {
            given
        }
    }

    /// Names mix `index` (0 is Main). An empty name is its usual one.
    pub fn name_mix(&mut self, index: usize, name: &str) {
        let name = name.trim().to_string();
        match index.checked_sub(1) {
            None => self.main_mix_name = name,
            Some(extra) => self.mix_mut(extra).name = name,
        }
    }

    /// Whether mix `index` is on the desk (0 is Main, which always is).
    pub fn mix_on(&self, index: usize) -> bool {
        index == 0 || self.mix(index - 1).enabled
    }

    /// Puts another mix on the desk, if one of `most` is still free.
    pub fn add_mix(&mut self, most: usize) {
        if let Some(free) = (1..most).find(|index| !self.mix_on(*index)) {
            *self.mix_mut(free - 1) = MixSettings {
                enabled: true,
                ..Default::default()
            };
        }
    }

    /// Takes mix `index` off the desk and forgets its setup. Main stays.
    pub fn remove_mix(&mut self, index: usize) {
        if index == 0 {
            return;
        }
        *self.mix_mut(index - 1) = MixSettings::default();
        for strip in [
            &mut self.strips.video,
            &mut self.strips.audio,
            &mut self.strips.web,
            &mut self.strips.click,
        ] {
            strip.set_send(index, false);
        }
    }

    /// Reads settings, or the defaults if there are none yet or the file
    /// can't be read (a broken settings file must never stop the app).
    pub fn load(path: &Path) -> Settings {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok())
            .map(Settings::with_events)
            .unwrap_or_default()
    }

    /// Times that actions had of their own, before there was a calendar,
    /// as events.
    fn with_events(mut self) -> Settings {
        for sequence in &mut self.sequences {
            for t in std::mem::take(&mut sequence.triggers) {
                if t.kind != "time" {
                    sequence.triggers.push(t);
                    continue;
                }
                let repeat = if t.text.is_empty() {
                    RepeatSetting::Weekly {
                        days: t.b as u8,
                        every: 1,
                        from: String::new(),
                    }
                } else {
                    RepeatSetting::Once(t.text)
                };
                self.events.push(EventSetting {
                    id: self.events.iter().map(|e| e.id).max().unwrap_or(0) + 1,
                    name: sequence.name.clone(),
                    seconds: t.a as u32,
                    repeat,
                    steps: vec![StepSetting {
                        kind: "run_action".into(),
                        a: u64::from(sequence.id),
                        b: 0,
                        text: String::new(),
                        value: String::new(),
                    }],
                    ..Default::default()
                });
            }
        }
        self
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

/// The place whose weather slides can show.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherSetting {
    /// Its name; empty is no place, and then nothing is asked.
    pub place: String,
    /// Where it is, in degrees.
    pub latitude: f64,
    /// Where it is, in degrees.
    pub longitude: f64,
    /// Degrees Celsius instead of Fahrenheit.
    pub celsius: bool,
}

/// How Bible passages are shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScriptureSetting {
    /// The translation in use, by its file's name; empty is the first.
    pub bible: String,
    /// How many verses go on a slide; 0 is as many as fit.
    pub each: u8,
    /// Whether verses have their numbers.
    pub numbers: bool,
    /// The template passages are made in; empty is none.
    pub template: String,
}

impl Default for ScriptureSetting {
    fn default() -> Self {
        ScriptureSetting {
            bible: String::new(),
            each: 0,
            numbers: true,
            template: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_actions_own_time_moves_to_the_calendar() {
        let old = r#"{"sequences": [{"id": 4, "name": "Pre-service", "triggers": [
            {"kind": "time", "a": 37800, "b": 64},
            {"kind": "start"}
        ]}]}"#;
        let s = serde_json::from_str::<Settings>(old).unwrap().with_events();
        assert_eq!(s.sequences[0].triggers.len(), 1);
        assert_eq!(s.events.len(), 1);
        assert_eq!(s.events[0].seconds, 37_800);
        assert_eq!(s.events[0].steps[0].a, 4);
        assert!(matches!(
            s.events[0].repeat,
            RepeatSetting::Weekly { days: 64, .. }
        ));
    }

    #[test]
    fn a_profile_may_do_what_it_has_a_right_to() {
        let mut s = Settings::default();
        assert!(Right::ALL.into_iter().all(|r| s.may(r)));
        s.profiles.push(ProfileSetting {
            id: 1,
            name: "Slides".into(),
            rights: vec![Right::Slides],
        });
        assert!(s.may(Right::Setup), "full access until it is picked");
        s.profile = 1;
        assert!(s.may(Right::Slides) && !s.may(Right::Setup));
        assert!(!s.may(Right::SwitchOutputs));
        s.profiles[0].rights.push(Right::Outputs);
        assert!(s.may(Right::SwitchOutputs));
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), s);
    }

    #[test]
    fn mixes_are_added_named_and_removed() {
        let mut s = Settings::default();
        assert_eq!(s.mix_name(0), "Main");
        s.add_mix(3);
        s.add_mix(3);
        s.add_mix(3);
        assert!(s.mix_on(1) && s.mix_on(2) && !s.mix_on(3));
        s.name_mix(0, " Room ");
        s.name_mix(1, "Recording");
        s.strips.video.set_send(1, true);
        assert_eq!(s.mix_name(0), "Room");
        assert_eq!(s.mix_name(1), "Recording");
        assert_eq!(s.mix_name(2), "Mix 3");
        s.remove_mix(0);
        s.remove_mix(1);
        assert!(s.mix_on(0) && !s.mix_on(1) && s.mix_on(2));
        // The next one added starts afresh.
        s.add_mix(3);
        assert_eq!(s.mix_name(1), "Mix 2");
        assert!(!s.strips.video.sends_to(1));
    }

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

    #[test]
    fn a_moved_folder_takes_what_is_in_it_along() {
        let old = tempfile::tempdir().unwrap();
        let new = tempfile::tempdir().unwrap();
        std::fs::write(new.path().join("a.lucerna"), b"").unwrap();
        let inside = old.path().join("a.lucerna");
        let mut settings = Settings {
            recent: vec![inside.clone(), old.path().join("gone.lucerna")],
            media_folders: vec![old.path().into(), "/elsewhere".into()],
            sequences: vec![SequenceSetting {
                id: 1,
                name: "Start".into(),
                in_order: false,
                steps: vec![StepSetting {
                    kind: "open_show".into(),
                    a: 0,
                    b: 0,
                    text: inside.to_string_lossy().into_owned(),
                    value: String::new(),
                }],
                triggers: Vec::new(),
                hidden: false,
            }],
            ..Settings::default()
        };
        settings.move_paths(old.path(), new.path());
        let there = new.path().join("a.lucerna");
        assert_eq!(
            settings.recent,
            [there.clone(), old.path().join("gone.lucerna")]
        );
        assert_eq!(
            settings.media_folders,
            [new.path().to_path_buf(), PathBuf::from("/elsewhere")]
        );
        assert_eq!(settings.sequences[0].steps[0].text, there.to_string_lossy());
    }

    #[test]
    fn ids_of_deleted_things_are_not_given_again() {
        let mut settings = Settings::default();
        let first = settings.fresh_id();
        settings.sound_pads.push(SoundPad {
            id: first,
            ..SoundPad::default()
        });
        settings.sound_pads.clear();
        assert_ne!(settings.fresh_id(), first);
        // Files from before have no number, only what is in them.
        let mut old = Settings::default();
        old.messages.push(MessageSetting {
            id: 7,
            ..MessageSetting::default()
        });
        assert_eq!(old.fresh_id(), 8);
    }
}
