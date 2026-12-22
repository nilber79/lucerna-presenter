//! Media playback for Lucerna Presenter.
//!
//! A [`Player`] plays one file and hands out decoded [`VideoFrame`]s. It
//! knows nothing about GPUI or windows: the desktop app decides how to draw
//! frames. Backends sit behind Cargo features so a build carries only the
//! native libraries it needs (TECHNICAL_PROPOSAL 3.1, ADR-0005).

use std::{
    fmt,
    sync::Arc,
    time::{Duration, Instant},
};

use lucerna_core::MediaRef;

mod filter;
pub use filter::{Pixels, filtered};

#[cfg(feature = "gstreamer")]
mod audio;
#[cfg(feature = "gstreamer")]
mod gst;
#[cfg(feature = "gstreamer")]
mod live;
#[cfg_attr(
    not(all(feature = "web", not(target_os = "macos"))),
    allow(dead_code, reason = "only pages use it")
)]
mod lyric;
#[cfg(feature = "gstreamer")]
pub use live::{CAMERA, ScreenArea, cameras};
pub use lyric::{SONGSELECT, is_lyric_video};
#[cfg(feature = "gstreamer")]
mod mixer;

#[cfg(feature = "gstreamer")]
pub use mixer::{MIXES, Meter, MixOutput, Mixer, SourceKind, StripLevel};

#[cfg(feature = "gstreamer")]
pub use audio::{MAX_VOLUME, output_devices};
#[cfg(feature = "gstreamer")]
mod thumbnail;
#[cfg(feature = "gstreamer")]
pub use thumbnail::{Thumbnail, thumbnail};
#[cfg(feature = "mpv")]
mod mpv;
#[cfg(all(feature = "web", not(target_os = "macos")))]
pub mod web;

/// One decoded video frame: tightly packed BGRA, 4 bytes per pixel, alpha
/// always 255.
pub struct VideoFrame {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixel data, `width * height * 4` bytes.
    pub bgra: Vec<u8>,
    /// Counts up by one for every frame the player produces, so a consumer
    /// can tell how many it skipped.
    pub sequence: u64,
    /// When the backend finished making this frame, for measuring the time
    /// from decode to screen.
    pub ready_at: Instant,
}

impl fmt::Debug for VideoFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VideoFrame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("sequence", &self.sequence)
            .finish_non_exhaustive()
    }
}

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
    /// can't feed the mixer (libmpv).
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
    /// Frames dropped between decoder and our renderer.
    pub output_drops: Option<i64>,
    /// How long converting the last frame to pixels took.
    pub last_frame_cost: Duration,
    /// Size of the video, if known.
    pub video_size: Option<(u32, u32)>,
    /// The video decoding in use, as the backend names it: libmpv's
    /// hardware decoder ("no" for software), or GStreamer's decoder element.
    pub hardware_decoding: Option<String>,
}

/// A media backend to choose from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// libmpv (mpv's library).
    Mpv,
    /// GStreamer's playbin.
    Gstreamer,
}

impl Backend {
    /// Backends compiled into this build.
    pub fn available() -> Vec<Backend> {
        [
            // GStreamer first: it is the default engine (ADR-0005).
            #[cfg(feature = "gstreamer")]
            Backend::Gstreamer,
            #[cfg(feature = "mpv")]
            Backend::Mpv,
        ]
        .to_vec()
    }

    /// Name for the operator.
    pub fn label(self) -> &'static str {
        match self {
            Backend::Mpv => "libmpv",
            Backend::Gstreamer => "GStreamer",
        }
    }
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
    /// Turns this item down for a fade: 1 is as set, 0 silent. Only sound
    /// that goes through the mixer fades.
    fn set_fade(&self, _level: f64) {}
    /// Changes how the picture looks, also while paused. Players that can't
    /// ignore it.
    fn set_filter(&self, _filter: lucerna_core::PictureFilter) {}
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
    #[cfg(all(feature = "web", not(target_os = "macos")))]
    web::keep_ready(coming, route);
    #[cfg(not(all(feature = "web", not(target_os = "macos"))))]
    let _ = (coming, route);
}

/// Whether this build can show web pages.
pub const WEB: bool = cfg!(all(feature = "web", not(target_os = "macos")));

/// Opens a browser window to sign in to SongSelect. Call it on the main
/// thread.
pub fn sign_in() -> Result<(), OpenError> {
    #[cfg(all(feature = "web", not(target_os = "macos")))]
    return web::sign_in();
    #[cfg(not(all(feature = "web", not(target_os = "macos"))))]
    Err(OpenError("this build has no web pages".into()))
}

/// Opens `media` and starts playing it: web pages through Chromium,
/// anything else with `backend`.
pub fn open(
    media: &MediaRef,
    backend: Backend,
    route: &AudioRoute,
) -> Result<Box<dyn Player>, OpenError> {
    #[cfg(feature = "gstreamer")]
    if let Some(name) = media.path.strip_prefix(CAMERA) {
        let (source, size) = live::camera(name)?;
        return gst::GstPlayer::open_live(source, size).map(|p| Box::new(p) as Box<dyn Player>);
    }
    #[cfg(all(feature = "web", not(target_os = "macos")))]
    if web::is_web(media) {
        return web::WebPage::open(media, route).map(|p| Box::new(p) as Box<dyn Player>);
    }
    match backend {
        #[cfg(feature = "mpv")]
        Backend::Mpv => {
            mpv::MpvPlayer::open(media, &route.output()).map(|p| Box::new(p) as Box<dyn Player>)
        }
        #[cfg(not(feature = "mpv"))]
        Backend::Mpv => Err(OpenError("this build has no libmpv backend".into())),
        #[cfg(feature = "gstreamer")]
        Backend::Gstreamer => {
            gst::GstPlayer::open(media, route).map(|p| Box::new(p) as Box<dyn Player>)
        }
        #[cfg(not(feature = "gstreamer"))]
        Backend::Gstreamer => Err(OpenError("this build has no GStreamer backend".into())),
    }
}
