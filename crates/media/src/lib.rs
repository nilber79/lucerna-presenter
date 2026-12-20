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

#[cfg(feature = "gstreamer")]
mod gst;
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
            #[cfg(feature = "mpv")]
            Backend::Mpv,
            #[cfg(feature = "gstreamer")]
            Backend::Gstreamer,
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

/// Opens `media` and starts playing it: web pages through Chromium,
/// anything else with `backend`.
pub fn open(media: &MediaRef, backend: Backend) -> Result<Box<dyn Player>, OpenError> {
    #[cfg(all(feature = "web", not(target_os = "macos")))]
    if web::is_web(media) {
        return web::WebPage::open(media).map(|p| Box::new(p) as Box<dyn Player>);
    }
    match backend {
        #[cfg(feature = "mpv")]
        Backend::Mpv => mpv::MpvPlayer::open(media).map(|p| Box::new(p) as Box<dyn Player>),
        #[cfg(not(feature = "mpv"))]
        Backend::Mpv => Err(OpenError("this build has no libmpv backend".into())),
        #[cfg(feature = "gstreamer")]
        Backend::Gstreamer => gst::GstPlayer::open(media).map(|p| Box::new(p) as Box<dyn Player>),
        #[cfg(not(feature = "gstreamer"))]
        Backend::Gstreamer => Err(OpenError("this build has no GStreamer backend".into())),
    }
}
