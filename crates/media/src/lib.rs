//! Media playback for Lucerna Presenter.
//!
//! A [`Player`] plays one file and hands out decoded [`VideoFrame`]s. It
//! knows nothing about GPUI or windows: the desktop app decides how to draw
//! frames. Backends sit behind Cargo features so a build carries only the
//! native libraries it needs (TECHNICAL_PROPOSAL 3.1, ADR-0005).

use std::{fmt, sync::Arc, time::Duration};

use lucerna_core::MediaRef;

#[cfg(feature = "gstreamer")]
pub mod effects;
mod filter;
mod frame;
pub use filter::{Pixels, filtered};
pub use frame::{Colors, FramePixels, Matrix, PlaneLayout, PlanePixels, Planes, VideoFrame};

#[cfg(feature = "gstreamer")]
mod audio;
#[cfg(all(windows, feature = "gstreamer"))]
mod card;
#[cfg(all(windows, feature = "gstreamer"))]
pub use card::CardPixels;
#[cfg(feature = "gstreamer")]
mod click;
#[cfg(feature = "gstreamer")]
pub use click::{Beat, Click};
#[cfg(feature = "gstreamer")]
pub mod decklink;
#[cfg(feature = "gstreamer")]
mod gst;
mod link;
#[cfg(feature = "gstreamer")]
mod live;
#[cfg_attr(not(feature = "web"), allow(dead_code, reason = "only pages use it"))]
mod lyric;
pub use link::{Linked, name_address, player};
#[cfg(feature = "gstreamer")]
pub use live::{CAMERA, ScreenArea, cameras};
pub use lyric::{Account, SONGSELECT, is_lyric_video};
#[cfg(feature = "gstreamer")]
mod mixer;
#[cfg(feature = "gstreamer")]
pub mod ndi;
#[cfg(feature = "gstreamer")]
pub mod omt;
#[cfg(feature = "gstreamer")]
mod sound_in;
#[cfg(feature = "gstreamer")]
pub use sound_in::sound_inputs;
#[cfg(feature = "gstreamer")]
pub mod speech;
#[cfg(feature = "gstreamer")]
pub mod timecode;

#[cfg(feature = "gstreamer")]
pub use mixer::{MIXES, Meter, MixOutput, Mixer, SourceKind, StripLevel};

#[cfg(feature = "gstreamer")]
pub use audio::{MAX_VOLUME, output_devices};
#[cfg(feature = "gstreamer")]
mod thumbnail;
#[cfg(feature = "gstreamer")]
pub use thumbnail::{SoundTags, Thumbnail, length, tags as sound_tags, thumbnail};
#[cfg(feature = "web")]
pub mod web;

/// One of the computer's audio outputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    /// Names the device the same way every time; saved in the settings.
    pub id: String,
    /// Name for the operator, as the system shows it.
    pub name: String,
    /// How many output channels it takes (2 for stereo, 8 for an
    /// interface with eight outputs).
    pub channels: u32,
}

/// Where media sound goes and how loud. These are app settings, not part
/// of a presentation, so they follow the computer, not the file.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioOutput {
    /// An [`AudioDevice::id`], or `None` for the system default.
    pub device: Option<String>,
    /// From 0 (silent) to 1 (full), as heard.
    pub volume: f64,
    /// Silences sound without losing the volume.
    pub muted: bool,
}

impl Default for AudioOutput {
    fn default() -> Self {
        Self {
            device: None,
            volume: 1.0,
            muted: false,
        }
    }
}

/// Where a player's sound goes.
#[derive(Debug, Clone)]
pub enum AudioRoute {
    /// Straight to a device, without the mixer.
    Device(AudioOutput),
    /// Into the mixer, on the strip for the player's kind of source.
    #[cfg(feature = "gstreamer")]
    Mixer(Mixer),
}

impl AudioRoute {
    /// The device, volume and mute this route ends at, for players that
    /// can't feed the mixer.
    pub fn output(&self) -> AudioOutput {
        match self {
            AudioRoute::Device(output) => output.clone(),
            #[cfg(feature = "gstreamer")]
            AudioRoute::Mixer(mixer) => mixer.main_output(),
        }
    }
}

/// Where a player is in its lifecycle (TECHNICAL_PROPOSAL 3.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerState {
    /// Opening the file.
    Loading,
    /// Showing frames.
    Playing,
    /// Holding the current frame.
    Paused,
    /// Reached the end and doesn't loop.
    Ended,
    /// Could not play; the message is for the operator.
    Failed(String),
}

/// Numbers for the measurement overlay.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayerStats {
    /// Which backend produced these numbers.
    pub backend: &'static str,
    /// Frames handed out since the file started.
    pub frames: u64,
    /// The file's frame rate, if known.
    pub file_fps: Option<f64>,
    /// Frames the decoder dropped to keep up.
    pub decoder_drops: Option<i64>,
    /// Whether its frames never leave the graphics card.
    pub on_card: bool,
    /// Frames dropped between decoder and our renderer.
    pub output_drops: Option<i64>,
    /// How long converting the last frame to pixels took.
    pub last_frame_cost: Duration,
    /// Size of the video, if known.
    pub video_size: Option<(u32, u32)>,
    /// The video decoding in use, by the name of GStreamer's
    /// decoder element.
    pub hardware_decoding: Option<String>,
}

/// Plays one file. Dropping a player stops it and frees its resources.
pub trait Player: Send {
    /// Starts or resumes playback.
    fn play(&self);
    /// Pauses on the current frame.
    fn pause(&self);
    /// Current lifecycle state.
    fn state(&self) -> PlayerState;
    /// The newest frame, if any. Cheap to call every display refresh.
    fn latest_frame(&self) -> Option<Arc<VideoFrame>>;
    /// Whether its frames never leave the graphics card.
    fn on_card(&self) -> bool {
        false
    }
    /// Numbers for the measurement overlay.
    fn stats(&self) -> PlayerStats;
    /// Applies a new device, volume or mute while playing (players that
    /// feed the mixer ignore it: the mixer has those controls).
    fn set_audio(&self, output: &AudioOutput);
    /// Whether the chosen device wasn't found, so sound plays on the system
    /// default instead.
    fn audio_device_missing(&self) -> bool {
        false
    }
    /// Where it is in the file, if known.
    fn position(&self) -> Option<Duration> {
        None
    }
    /// How long the file is, if known.
    fn duration(&self) -> Option<Duration> {
        None
    }
    /// Jumps to `position`.
    fn seek(&self, _position: Duration) {}
    /// Whether it starts over at its end, changed while it plays. Players
    /// that can't have to be opened again: they answer false.
    fn set_looping(&self, _looping: bool) -> bool {
        false
    }
    /// Turns this item down for a fade: 1 is as set, 0 silent. Only sound
    /// that goes through the mixer fades.
    fn set_fade(&self, _level: f64) {}
    /// Changes how the picture looks, also while paused. Players that can't
    /// ignore it.
    fn set_filter(&self, _filter: lucerna_core::PictureFilter) {}
    /// Turns to the next or the previous page of slides on the internet.
    fn turn_page(&self, _forward: bool) {}
    /// Whether the page waits for someone to sign in.
    fn needs_sign_in(&self) -> bool {
        false
    }
    /// Whether the page has its video stored, so it plays without internet.
    fn stored_offline(&self) -> bool {
        false
    }
    /// Sets this item's own sound level (its trim, in dB) while playing.
    /// Only sound that goes through the mixer has a trim; other players
    /// ignore it.
    fn set_trim(&self, _trim_db: i32) {}
}

/// Why a player couldn't be created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenError(pub String);

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for OpenError {}

/// Opens a sound file and starts playing it on the mixer's Music strip,
/// faded down to `fade`.
#[cfg(feature = "gstreamer")]
pub fn open_audio(path: &str, route: &AudioRoute, fade: f64) -> Result<Box<dyn Player>, OpenError> {
    gst::GstPlayer::open_audio(path, route, fade).map(|p| Box::new(p) as Box<dyn Player>)
}

/// Opens a display to show what is on it.
#[cfg(feature = "gstreamer")]
pub fn open_screen(area: ScreenArea) -> Result<Box<dyn Player>, OpenError> {
    let source = live::screen(area)?;
    gst::GstPlayer::open_live(source, None).map(|p| Box::new(p) as Box<dyn Player>)
}

/// Loads the lyric videos among `coming`, so each starts at once, and
/// closes others that aren't on the screens. Call it on the main thread.
pub fn keep_ready(coming: &[MediaRef], route: &AudioRoute) {
    #[cfg(feature = "web")]
    web::keep_ready(coming, route);
    #[cfg(not(feature = "web"))]
    let _ = (coming, route);
}

/// Whether this build can show web pages.
pub const WEB: bool = cfg!(feature = "web");

/// Opens a browser window to sign in to SongSelect. Call it on the main
/// thread.
pub fn sign_in() -> Result<(), OpenError> {
    #[cfg(feature = "web")]
    return web::sign_in();
    #[cfg(not(feature = "web"))]
    Err(OpenError("this build has no web pages".into()))
}

/// SongSelect's page, to use inside Lucerna: sign in, or make setlists.
/// Dropping it closes the page.
pub struct SignInPage {
    #[cfg(feature = "web")]
    page: web::browse::SignInPage,
}

/// What the operator does on a page, for [`SignInPage::send`]. Places are
/// in the page's own units, from its top left.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub enum PageInput {
    /// The mouse moved, with its button held or not.
    Moved { x: f32, y: f32, held: bool },
    /// The left button went down or up; `clicks` is 2 for a double click.
    Button {
        x: f32,
        y: f32,
        down: bool,
        clicks: usize,
    },
    /// The wheel turned.
    Wheel { x: f32, y: f32, by: (f32, f32) },
    /// Typed text.
    Text(String),
    /// A key that isn't text, by its Windows key code.
    Key { code: u16, shift: bool },
    /// A command from the keyboard.
    Edit(PageEdit),
    /// Goes to the page before.
    Back,
}

/// What Ctrl (or Cmd) with a letter does in a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum PageEdit {
    SelectAll,
    Copy,
    Cut,
    Paste,
    Undo,
}

impl SignInPage {
    /// Opens the page at this size, for a screen with this many pixels to a
    /// unit. Call it on the main thread.
    pub fn open(size: (u32, u32), scale: f32) -> Result<Self, OpenError> {
        #[cfg(feature = "web")]
        return web::browse::SignInPage::open(size, scale).map(|page| Self { page });
        #[cfg(not(feature = "web"))]
        {
            let _ = (size, scale);
            Err(OpenError("this build has no web pages".into()))
        }
    }

    /// How the page looks now, once it has been drawn.
    pub fn frame(&self) -> Option<std::sync::Arc<VideoFrame>> {
        #[cfg(feature = "web")]
        return self.page.frame();
        #[cfg(not(feature = "web"))]
        None
    }

    /// Passes on what the operator did.
    pub fn send(&self, input: PageInput) {
        #[cfg(feature = "web")]
        self.page.send(input);
        #[cfg(not(feature = "web"))]
        drop(input);
    }
}

/// Whether the operator is signed in to SongSelect, as far as its pages
/// have shown.
pub fn account() -> Account {
    #[cfg(feature = "web")]
    return web::account();
    #[cfg(not(feature = "web"))]
    Account::Unknown
}

/// Looks whether the operator is signed in to SongSelect; [`account`] has
/// the answer some seconds later. Call it on the main thread.
pub fn check_account() {
    #[cfg(feature = "web")]
    web::check_account();
}

/// A lyric video's own name, once its page has said it.
pub fn lyric_video_name(address: &str) -> Option<String> {
    #[cfg(feature = "web")]
    return web::lyric_video_name(address);
    #[cfg(not(feature = "web"))]
    {
        let _ = address;
        None
    }
}

/// Whether videos opened from now on stay on the graphics card from the
/// decoder to the screen. Only Windows can do that so far; elsewhere this is
/// always `false`.
pub fn stays_on_card() -> bool {
    #[cfg(all(windows, feature = "gstreamer"))]
    return card::is_on();
    #[cfg(not(all(windows, feature = "gstreamer")))]
    false
}

/// Turns [`stays_on_card`] on or off, off when frames can't be shown that way.
pub fn keep_on_card(on: bool) {
    #[cfg(all(windows, feature = "gstreamer"))]
    card::turn(on);
    #[cfg(not(all(windows, feature = "gstreamer")))]
    let _ = on;
}

/// Opens `media` and starts playing it: web pages through Chromium,
/// anything else through GStreamer.
pub fn open(media: &MediaRef, route: &AudioRoute) -> Result<Box<dyn Player>, OpenError> {
    #[cfg(feature = "web")]
    if web::is_web(media) {
        return web::WebPage::open(media, route).map(|p| Box::new(p) as Box<dyn Player>);
    }
    #[cfg(feature = "gstreamer")]
    {
        if let Some(name) = media.path.strip_prefix(CAMERA) {
            let (source, size) = live::camera(name)?;
            return gst::GstPlayer::open_live(source, size).map(|p| Box::new(p) as Box<dyn Player>);
        }
        gst::GstPlayer::open(media, route).map(|p| Box::new(p) as Box<dyn Player>)
    }
    #[cfg(not(feature = "gstreamer"))]
    {
        let _ = route;
        Err(OpenError(format!("this build can't play {}", media.path)))
    }
}
