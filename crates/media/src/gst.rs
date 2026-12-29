//! GStreamer backend: `playbin` decodes and plays the audio; its video goes
//! to an `appsink` that hands us frames in memory or, on Windows, into
//! textures on the graphics card (`card.rs`).

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, Once,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gstreamer_video::{self as gst_video, prelude::*};
use lucerna_core::{MediaRef, PictureFilter};

use crate::{
    AudioOutput, AudioRoute, Colors, FramePixels, Matrix, OpenError, PlaneLayout, PlanePixels,
    Player, PlayerState, PlayerStats, VideoFrame,
    audio::{DeviceSink, restart_clock},
    mixer::{self, Mixer, SourceKind, Trim},
};

/// Where the player's sound goes.
enum AudioPath {
    /// Its own device output (no mixer).
    Device(Arc<DeviceSink>),
    /// The mixer, which has the device, fader and mute; the trim is this
    /// item's own level on its way in.
    Mixer(Mixer, Trim),
    /// It has none (cameras, screens).
    Silent,
}

/// A frame before any filter.
#[derive(Clone)]
enum Raw {
    Sample(gst::Sample),
    #[cfg(windows)]
    Card(crate::CardPixels, (u32, u32)),
}

/// Everything the appsink callback, the bus thread and the player share.
#[derive(Default)]
struct Shared {
    latest: Mutex<Option<Arc<VideoFrame>>>,
    /// How frames shall look, and the last one as it came, to change it
    /// while paused.
    filter: Mutex<PictureFilter>,
    raw: Mutex<Option<Raw>>,
    /// Whether its frames stay on the graphics card.
    on_card: AtomicBool,
    state: Mutex<Option<PlayerState>>,
    frames: AtomicU64,
    last_cost_micros: AtomicU64,
    size: Mutex<Option<(u32, u32)>>,
    fps: Mutex<Option<f64>>,
    dropped: AtomicU64,
    stop: AtomicBool,
}

impl Shared {
    fn set_state(&self, state: PlayerState) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = Some(state);
    }

    fn state(&self) -> PlayerState {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or(PlayerState::Loading)
    }
}

/// A file playing through GStreamer.
pub struct GstPlayer {
    pipeline: gst::Element,
    audio: AudioPath,
    /// Kept for tests that check how far video is held back.
    #[cfg_attr(not(test), allow(dead_code))]
    video_sink: gst::Element,
    shared: Arc<Shared>,
    bus_thread: Option<JoinHandle<()>>,
}

/// The devices of one kind, such as "Audio/Sink"; `None` if they can't be
/// listed. Takes a moment.
pub(crate) fn devices(class: &str) -> Option<Vec<gst::Device>> {
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some(class), None);
    monitor.start().ok()?;
    // From 1.28 on it starts in a thread of its own. Until 1.28.3 the list
    // isn't whole before it says it has started, and GStreamer crashes when
    // it is stopped before that.
    let (major, minor, ..) = gst::version();
    if (major, minor) >= (1, 28) {
        let bus = monitor.bus();
        let until = Instant::now() + Duration::from_secs(5);
        while let Some(message) = bus.timed_pop(gst::ClockTime::from_mseconds(
            until.saturating_duration_since(Instant::now()).as_millis() as u64,
        )) {
            if message
                .structure()
                .is_some_and(|s| s.name() == "GstMessageDeviceMonitorStarted")
            {
                break;
            }
        }
    }
    let devices = monitor.devices().into_iter().collect();
    monitor.stop();
    Some(devices)
}

/// GStreamer's plugins and its plugin scanner, when the app brought its own:
/// in a `gstreamer` folder beside it on Windows, in the app's bundle on
/// macOS. On Linux they are the system's.
fn own_plugins() -> Option<(PathBuf, PathBuf)> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let (plugins, scanner) = if cfg!(target_os = "macos") {
        (
            dir.parent()?.join("PlugIns/gstreamer"),
            dir.join("gst-plugin-scanner"),
        )
    } else {
        let own = dir.join("gstreamer");
        (own.join("plugins"), own.join("gst-plugin-scanner.exe"))
    };
    plugins.is_dir().then_some((plugins, scanner))
}

/// Initialises GStreamer once. When the app brought GStreamer's plugins,
/// points GStreamer there before it loads anything.
pub(crate) fn init() -> Result<(), OpenError> {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        if let Some((plugins, scanner)) = own_plugins() {
            set_env("GST_PLUGIN_SYSTEM_PATH_1_0", &plugins);
            set_env("GST_PLUGIN_SCANNER_1_0", &scanner);
            set_env(
                "GST_REGISTRY_1_0",
                &std::env::temp_dir().join("lucerna-gst-registry.bin"),
            );
        }
    });
    gst::init().map_err(|error| OpenError(format!("GStreamer failed to start: {error}")))
}

fn set_env(name: &str, value: &Path) {
    #[allow(unsafe_code)]
    // SAFETY: called once from `init`, before GStreamer starts its threads
    // and before the app reads these variables anywhere else.
    unsafe {
        std::env::set_var(name, value)
    };
}

pub(crate) fn uri_for(path: &str) -> Result<String, OpenError> {
    if path.contains("://") {
        return Ok(path.to_string());
    }
    let absolute =
        std::path::absolute(path).map_err(|error| OpenError(format!("{path}: {error}")))?;
    gst::glib::filename_to_uri(&absolute, None)
        .map(|uri| uri.to_string())
        .map_err(|error| OpenError(format!("{path}: {error}")))
}

impl GstPlayer {
    /// Builds the pipeline and starts playing.
    pub fn open(media: &MediaRef, route: &AudioRoute) -> Result<Self, OpenError> {
        init()?;
        match route {
            AudioRoute::Device(output) => {
                let audio = DeviceSink::new(output.device.as_deref())?;
                Self::open_with(media, output, audio)
            }
            AudioRoute::Mixer(mixer) => {
                Self::open_into(media, mixer, SourceKind::Video, Trim::new(media.trim_db))
            }
        }
    }

    /// Plays a sound file on the Music strip, faded down to `fade`.
    pub fn open_audio(path: &str, route: &AudioRoute, fade: f64) -> Result<Self, OpenError> {
        init()?;
        let media = MediaRef::once(path);
        match route {
            AudioRoute::Device(output) => {
                let audio = DeviceSink::new(output.device.as_deref())?;
                Self::open_with(&media, output, audio)
            }
            AudioRoute::Mixer(mixer) => {
                let trim = Trim::new(0);
                trim.set_fade(fade);
                Self::open_into(&media, mixer, SourceKind::Audio, trim)
            }
        }
    }

    /// Plays with the sound going into the mixer, on `kind`'s strip.
    fn open_into(
        media: &MediaRef,
        mixer: &Mixer,
        kind: SourceKind,
        trim: Trim,
    ) -> Result<Self, OpenError> {
        let (rate, channels) = mixer::input_format();
        let input = mixer.connect(kind, rate, channels, &trim)?;
        let sink = mixer::player_sink(input)?;
        Self::build(media, AudioPath::Mixer(mixer.clone(), trim), sink)?.start(media)
    }

    /// Plays with the sound going straight to one device.
    fn open_with(
        media: &MediaRef,
        output: &AudioOutput,
        audio: DeviceSink,
    ) -> Result<Self, OpenError> {
        audio.set_level(output.volume, output.muted);
        let element = audio.element();
        Self::build(media, AudioPath::Device(Arc::new(audio)), element)?.start(media)
    }

    /// Shows a camera or a screen: `source` makes the pictures, at `size`
    /// if it is given.
    pub fn open_live(source: gst::Element, size: Option<gst::Caps>) -> Result<Self, OpenError> {
        init()?;
        let fail = |_| OpenError("could not connect the camera".into());
        let make = |name: &str| {
            gst::ElementFactory::make(name)
                .build()
                .map_err(|_| OpenError(format!("GStreamer has no {name}")))
        };
        let shared = Arc::new(Shared::default());
        // Frames are shown when they come: waiting would only add delay.
        let sink = frame_sink(&shared, true);
        let pipeline = gst::Pipeline::new();
        // Many cameras send JPEGs; raw pictures pass straight through.
        let decode = make("decodebin")?;
        // Cameras on cards often send every other line first. Whole pictures
        // pass straight through.
        let whole = make("deinterlace")?;
        let convert = make("videoconvert")?;
        pipeline
            .add_many([&source, &decode, &whole, &convert, sink.upcast_ref()])
            .map_err(fail)?;
        match size {
            Some(size) => source.link_filtered(&decode, &size),
            None => source.link(&decode),
        }
        .map_err(fail)?;
        gst::Element::link_many([&whole, &convert, sink.upcast_ref()]).map_err(fail)?;
        connect_decoded(&pipeline, &decode, &whole);
        let bus = pipeline
            .bus()
            .ok_or_else(|| OpenError("GStreamer pipeline has no bus".into()))?;
        let pipeline: gst::Element = pipeline.upcast();
        let (bus_shared, bus_pipeline) = (shared.clone(), pipeline.downgrade());
        let range = Range {
            looping: false,
            start: gst::ClockTime::ZERO,
            end: None,
        };
        let bus_thread = std::thread::Builder::new()
            .name("gst-bus".into())
            .spawn(move || watch_bus(&bus, &bus_pipeline, &bus_shared, None, None, range))
            .map_err(|error| OpenError(format!("could not start a thread: {error}")))?;
        let player = Self {
            pipeline,
            audio: AudioPath::Silent,
            video_sink: sink.upcast(),
            shared,
            bus_thread: Some(bus_thread),
        };
        player
            .pipeline
            .set_state(gst::State::Playing)
            .map_err(|_| OpenError("another program may be using it".into()))?;
        Ok(player)
    }

    fn start(self, media: &MediaRef) -> Result<Self, OpenError> {
        // A start point needs the file opened (paused) first; the bus
        // thread jumps there and plays.
        let first = if media.start_ms > 0 {
            gst::State::Paused
        } else {
            gst::State::Playing
        };
        self.pipeline
            .set_state(first)
            .map_err(|_| OpenError(format!("GStreamer could not play {}", media.path)))?;
        Ok(self)
    }

    fn build(
        media: &MediaRef,
        audio: AudioPath,
        audio_sink: gst::Element,
    ) -> Result<Self, OpenError> {
        let uri = uri_for(&media.path)?;
        let shared = Arc::new(Shared::default());
        *lock(&shared.filter) = media.filter;
        let sink = file_sink(&shared);

        let pipeline = gst::ElementFactory::make("playbin")
            .property("uri", &uri)
            .property("video-sink", &sink)
            .property("audio-sink", &audio_sink)
            .build()
            .map_err(|_| {
                OpenError("GStreamer has no playbin (is gst-plugins-base installed?)".into())
            })?;

        let bus = pipeline
            .bus()
            .ok_or_else(|| OpenError("GStreamer pipeline has no bus".into()))?;
        let bus_shared = shared.clone();
        let bus_pipeline = pipeline.downgrade();
        let range = Range {
            looping: media.looping,
            start: gst::ClockTime::from_mseconds(u64::from(media.start_ms)),
            end: (media.end_ms > media.start_ms)
                .then(|| gst::ClockTime::from_mseconds(u64::from(media.end_ms))),
        };
        let bus_thread = std::thread::Builder::new()
            .name("gst-bus".into())
            .spawn({
                let (device, sync) = match &audio {
                    AudioPath::Device(device) => (Some(device.clone()), None),
                    AudioPath::Mixer(mixer, _) => (None, Some(mixer.clone())),
                    AudioPath::Silent => (None, None),
                };
                move || {
                    watch_bus(
                        &bus,
                        &bus_pipeline,
                        &bus_shared,
                        device.as_deref(),
                        sync.as_ref(),
                        range,
                    )
                }
            })
            .map_err(|error| OpenError(format!("could not start a thread: {error}")))?;

        Ok(Self {
            pipeline,
            audio,
            video_sink: sink,
            shared,
            bus_thread: Some(bus_thread),
        })
    }

    /// The video decoder playbin picked, by factory name, e.g. `d3d11h264dec`
    /// (hardware) or `avdec_h264` (software).
    fn decoder(&self) -> Option<String> {
        let bin = self.pipeline.downcast_ref::<gst::Bin>()?;
        bin.iterate_recurse()
            .into_iter()
            .flatten()
            .filter_map(|element| element.factory())
            .find(|factory| {
                let klass = factory.klass();
                klass.contains("Decoder") && klass.contains("Video")
            })
            .map(|factory| factory.name().to_string())
    }
}

fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where a pipeline's video ends: each frame goes to `shared`. `live`
/// pictures are shown as soon as they are there and are copied, since a
/// camera has only a few places for them; others wait for their time.
fn frame_sink(shared: &Arc<Shared>, live: bool) -> gst_app::AppSink {
    use gst_video::VideoFormat::{Bgra, Bgrx, I420, Nv12};
    // Files are nearly all YUV; the graphics card turns it into RGB.
    let formats = if live {
        vec![Bgrx, Bgra, Nv12, I420]
    } else {
        vec![Nv12, I420]
    };
    let sink = gst_app::AppSink::builder()
        .caps(
            &gst_video::VideoCapsBuilder::new()
                .format_list(formats)
                .build(),
        )
        // Keep only the newest frame; the app reads at display rate.
        .max_buffers(1)
        .drop(true)
        .sync(!live)
        .build();
    let callback_shared = shared.clone();
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                publish(&callback_shared, &sample, live);
                Ok(gst::FlowSuccess::Ok)
            })
            .new_preroll(|_| Ok(gst::FlowSuccess::Ok))
            .build(),
    );
    sink
}

/// Planes that lie in GStreamer's memory.
struct Mapped(gst_video::VideoFrame<gst_video::video_frame::Readable>);

impl crate::Planes for Mapped {
    fn plane(&self, index: usize) -> (&[u8], usize) {
        (
            self.0.plane_data(index as u32).unwrap_or_default(),
            self.0.plane_stride()[index] as usize,
        )
    }
}

/// The pixels of a sample, left where they are unless `copy`.
fn pixels_of(buffer: gst::Buffer, info: &gst_video::VideoInfo, copy: bool) -> Option<PlanePixels> {
    use gst_video::{VideoColorMatrix, VideoColorRange, VideoFormat};
    let layout = match info.format() {
        VideoFormat::Bgra | VideoFormat::Bgrx => PlaneLayout::Bgra,
        VideoFormat::Nv12 => PlaneLayout::Nv12,
        VideoFormat::I420 => PlaneLayout::I420,
        _ => return None,
    };
    let colorimetry = info.colorimetry();
    let colors = Colors {
        matrix: match colorimetry.matrix() {
            VideoColorMatrix::Bt709 => Matrix::Bt709,
            VideoColorMatrix::Bt2020 => Matrix::Bt2020,
            VideoColorMatrix::Bt601 => Matrix::Bt601,
            // A file that doesn't say is taken for what its size suggests.
            _ if info.height() > 576 => Matrix::Bt709,
            _ => Matrix::Bt601,
        },
        full_range: colorimetry.range() == VideoColorRange::Range0_255,
    };
    let mapped = Mapped(gst_video::VideoFrame::from_buffer_readable(buffer, info).ok()?);
    let planes: Box<dyn crate::Planes> = if copy {
        Box::new(crate::frame::Copied(
            (0..layout.count())
                .map(|index| {
                    let (bytes, stride) = crate::Planes::plane(&mapped, index);
                    (bytes.to_vec(), stride)
                })
                .collect(),
        ))
    } else {
        Box::new(mapped)
    };
    Some(PlanePixels {
        layout,
        colors,
        planes,
    })
}

/// The widest a picture with a filter gets: the filter works in memory.
const FILTERED_WIDTH: u32 = 1920;

/// Makes a sample the newest frame.
fn publish(shared: &Shared, sample: &gst::SampleRef, copy: bool) {
    let started = Instant::now();
    let (Some(buffer), Some(caps)) = (sample.buffer_owned(), sample.caps()) else {
        return;
    };
    let Ok(info) = gst_video::VideoInfo::from_caps(caps) else {
        return;
    };
    let Some(pixels) = pixels_of(buffer, &info, copy) else {
        return;
    };
    *lock(&shared.raw) = Some(Raw::Sample(sample.to_owned()));
    let fps = info.fps();
    let fps = (fps.denom() > 0 && fps.numer() > 0)
        .then(|| f64::from(fps.numer()) / f64::from(fps.denom()));
    let size = (info.width(), info.height());
    show(shared, FramePixels::Planes(pixels), size, fps, started);
}

/// Makes these pixels the newest frame, with the filter on them.
fn show(
    shared: &Shared,
    pixels: FramePixels,
    size: (u32, u32),
    fps: Option<f64>,
    started: Instant,
) {
    let filter = *lock(&shared.filter);
    let mut frame = VideoFrame {
        width: size.0,
        height: size.1,
        pixels,
        sequence: 0,
        ready_at: started,
    };
    if !filter.is_none()
        && let Some((width, height, bgra)) = frame.to_bgra(FILTERED_WIDTH)
    {
        let (width, height, bgra) = crate::filtered(width, height, &bgra, &filter);
        frame.width = width;
        frame.height = height;
        frame.pixels = FramePixels::Bgra(bgra);
    }
    frame.sequence = shared.frames.fetch_add(1, Ordering::Relaxed) + 1;
    frame.ready_at = Instant::now();
    *lock(&shared.latest) = Some(Arc::new(frame));
    *lock(&shared.size) = Some(size);
    if fps.is_some() {
        *lock(&shared.fps) = fps;
    }
    shared
        .last_cost_micros
        .store(started.elapsed().as_micros() as u64, Ordering::Relaxed);
}

/// Where a file's video ends: on the graphics card if this computer can,
/// or else in memory.
fn file_sink(shared: &Arc<Shared>) -> gst::Element {
    #[cfg(windows)]
    if crate::card::is_on() {
        let to = shared.clone();
        let sink = crate::card::sink(move |pixels, size, fps| {
            let started = Instant::now();
            *lock(&to.raw) = Some(Raw::Card(pixels.clone(), size));
            show(&to, FramePixels::Card(pixels), size, fps, started);
        });
        if let Some(sink) = sink {
            shared.on_card.store(true, Ordering::Relaxed);
            return sink;
        }
    }
    frame_sink(shared, false).upcast()
}

/// Sends the pictures `decode` makes to `next`. Screens on Windows come as
/// pictures on the graphics card, which are copied to memory on the way.
/// Only those: the copier refuses some formats that cameras send.
fn connect_decoded(pipeline: &gst::Pipeline, decode: &gst::Element, next: &gst::Element) {
    let pipeline = pipeline.downgrade();
    let next = next.downgrade();
    decode.connect_pad_added(move |_, pad| {
        let (Some(pipeline), Some(next)) = (pipeline.upgrade(), next.upgrade()) else {
            return;
        };
        let Some(input) = next.static_pad("sink").filter(|i| !i.is_linked()) else {
            return;
        };
        let on_card = pad
            .current_caps()
            .unwrap_or_else(|| pad.query_caps(None))
            .features(0)
            .is_some_and(|f| f.contains("memory:D3D11Memory"));
        let input = if on_card {
            let Ok(download) = gst::ElementFactory::make("d3d11download").build() else {
                return;
            };
            if pipeline.add(&download).is_err()
                || download.link(&next).is_err()
                || download.sync_state_with_parent().is_err()
            {
                return;
            }
            download.static_pad("sink")
        } else {
            Some(input)
        };
        if let Some(input) = input {
            let _ = pad.link(&input);
        }
    });
}

/// Restarts the stream where it was after the audio device failed and was
/// replaced: the failure stopped the stream, and a flushing seek to the
/// same place starts it again.
fn resume_after_device_loss(pipeline: &gst::Element) {
    let position = pipeline
        .query_position::<gst::ClockTime>()
        .unwrap_or(gst::ClockTime::ZERO);
    let (_, current, pending) = pipeline.state(gst::ClockTime::ZERO);
    let was_playing = current == gst::State::Playing || pending == gst::State::Playing;
    let _ = pipeline.set_state(gst::State::Paused);
    let _ = pipeline.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, position);
    if was_playing {
        let _ = pipeline.set_state(gst::State::Playing);
    }
}

/// Which part of the file plays, and whether it starts over.
#[derive(Clone, Copy)]
struct Range {
    looping: bool,
    start: gst::ClockTime,
    end: Option<gst::ClockTime>,
}

fn watch_bus(
    bus: &gst::Bus,
    pipeline: &gst::glib::WeakRef<gst::Element>,
    shared: &Shared,
    audio: Option<&DeviceSink>,
    sync: Option<&Mixer>,
    range: Range,
) {
    use gst::MessageView;
    // When the audio device fails, other elements report errors too (the
    // stream stopped under them), sometimes before the device's own error
    // arrives. Errors wait this long before they count, and errors just
    // after a recovery are the same failure echoing.
    const SETTLE: Duration = Duration::from_millis(400);
    let mut pending_error: Option<(Instant, String)> = None;
    let mut recovered_at: Option<Instant> = None;
    let mut offset = None;
    let mut started = range.start == gst::ClockTime::ZERO;
    while !shared.stop.load(Ordering::SeqCst) {
        // Sound through the mixer reaches the device this much later (it
        // changes with the device); show each frame that much later too.
        // playbin owns its sinks' offsets, so this goes through its
        // audio-to-video offset, which delays video when positive.
        if let Some(mixer) = sync
            && let Some(pipeline) = pipeline.upgrade()
        {
            let delay = mixer.video_hold_back();
            if offset != Some(delay) {
                pipeline.set_property("av-offset", delay);
                offset = Some(delay);
            }
        }
        if let Some((since, text)) = &pending_error
            && since.elapsed() >= SETTLE
        {
            shared.set_state(PlayerState::Failed(format!(
                "could not play the file: {text}"
            )));
            pending_error = None;
        }
        if let Some(end) = range.end
            && started
            && shared.state() == PlayerState::Playing
            && let Some(pipeline) = pipeline.upgrade()
            && pipeline
                .query_position::<gst::ClockTime>()
                .is_some_and(|at| at >= end)
        {
            if range.looping {
                let _ = pipeline.seek_simple(
                    gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
                    range.start,
                );
            } else {
                let _ = pipeline.set_state(gst::State::Paused);
                shared.set_state(PlayerState::Ended);
            }
        }
        let poll = if range.end.is_some() { 15 } else { 100 };
        let Some(message) = bus.timed_pop(gst::ClockTime::from_mseconds(poll)) else {
            continue;
        };
        match message.view() {
            MessageView::Error(_)
                if let Some(audio) = audio
                    && audio.owns(message.src())
                    && let Some(pipeline) = pipeline.upgrade()
                    && audio.fall_back_to_default().is_ok() =>
            {
                pending_error = None;
                recovered_at = Some(Instant::now());
                resume_after_device_loss(&pipeline);
            }
            MessageView::Error(_) if recovered_at.is_some_and(|at| at.elapsed() < SETTLE * 3) => {}
            MessageView::Error(error) => {
                pending_error.get_or_insert_with(|| (Instant::now(), error.error().to_string()));
            }
            MessageView::Eos(_) => {
                if range.looping {
                    if let Some(pipeline) = pipeline.upgrade() {
                        let _ = pipeline.seek_simple(
                            gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT,
                            range.start,
                        );
                    }
                } else {
                    shared.set_state(PlayerState::Ended);
                }
            }
            MessageView::StateChanged(change) => {
                let from_pipeline = pipeline
                    .upgrade()
                    .is_some_and(|p| message.src() == Some(p.upcast_ref::<gst::Object>()));
                if from_pipeline {
                    match (change.current(), shared.state()) {
                        (gst::State::Playing, PlayerState::Loading | PlayerState::Paused) => {
                            shared.set_state(PlayerState::Playing)
                        }
                        // A flushing seek (looping back to the start) briefly
                        // drops the pipeline to Paused with Playing pending.
                        // Only a settled Paused is a real pause.
                        (gst::State::Paused, PlayerState::Playing)
                            if change.pending() == gst::State::VoidPending =>
                        {
                            shared.set_state(PlayerState::Paused)
                        }
                        _ => {}
                    }
                }
            }
            // Opened and waiting at the start of the file: jump to the
            // start point, then play.
            MessageView::AsyncDone(_) if !started => {
                started = true;
                if let Some(pipeline) = pipeline.upgrade() {
                    let _ = pipeline.seek_simple(
                        gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
                        range.start,
                    );
                    let _ = pipeline.set_state(gst::State::Playing);
                }
            }
            // The audio device moved and its clock went with it.
            MessageView::ClockLost(_) => {
                if let Some(pipeline) = pipeline.upgrade() {
                    restart_clock(&pipeline);
                }
            }
            MessageView::Qos(qos) => {
                let (_, dropped) = qos.stats();
                if let gst::GenericFormattedValue::Buffers(Some(dropped)) = dropped {
                    shared.dropped.store(*dropped, Ordering::Relaxed);
                }
            }
            _ => {}
        }
    }
}

impl Player for GstPlayer {
    fn play(&self) {
        let _ = self.pipeline.set_state(gst::State::Playing);
    }

    fn pause(&self) {
        let _ = self.pipeline.set_state(gst::State::Paused);
    }

    fn state(&self) -> PlayerState {
        self.shared.state()
    }

    fn set_audio(&self, output: &AudioOutput) {
        let AudioPath::Device(audio) = &self.audio else {
            return;
        };
        audio.set_level(output.volume, output.muted);
        if let Err(error) = audio.switch(output.device.as_deref()) {
            self.shared
                .set_state(PlayerState::Failed(error.to_string()));
        }
    }

    fn position(&self) -> Option<Duration> {
        self.pipeline
            .query_position::<gst::ClockTime>()
            .map(|t| Duration::from_nanos(t.nseconds()))
    }

    fn duration(&self) -> Option<Duration> {
        self.pipeline
            .query_duration::<gst::ClockTime>()
            .map(|t| Duration::from_nanos(t.nseconds()))
    }

    fn seek(&self, position: Duration) {
        let _ = self.pipeline.seek_simple(
            gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
            gst::ClockTime::from_nseconds(position.as_nanos() as u64),
        );
        // A video that had ended plays on from there.
        if self.shared.state() == PlayerState::Ended {
            self.shared.set_state(PlayerState::Loading);
            let _ = self.pipeline.set_state(gst::State::Playing);
            self.shared.set_state(PlayerState::Playing);
        }
    }

    fn set_fade(&self, level: f64) {
        if let AudioPath::Mixer(_, trim) = &self.audio {
            trim.set_fade(level);
        }
    }

    fn set_filter(&self, filter: PictureFilter) {
        *lock(&self.shared.filter) = filter;
        // Playing, the next frame shows it; paused, there is none.
        if self.shared.state() != PlayerState::Playing {
            let last = lock(&self.shared.raw).clone();
            match last {
                Some(Raw::Sample(last)) => publish(&self.shared, &last, true),
                #[cfg(windows)]
                Some(Raw::Card(last, size)) => show(
                    &self.shared,
                    FramePixels::Card(last),
                    size,
                    None,
                    Instant::now(),
                ),
                None => {}
            }
        }
    }

    fn set_trim(&self, trim_db: i32) {
        if let AudioPath::Mixer(_, trim) = &self.audio {
            trim.set_db(trim_db);
        }
    }

    fn audio_device_missing(&self) -> bool {
        match &self.audio {
            AudioPath::Device(audio) => audio.device_missing(),
            AudioPath::Mixer(..) | AudioPath::Silent => false,
        }
    }

    fn latest_frame(&self) -> Option<Arc<VideoFrame>> {
        self.shared
            .latest
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn on_card(&self) -> bool {
        self.shared.on_card.load(Ordering::Relaxed)
    }

    fn stats(&self) -> PlayerStats {
        PlayerStats {
            backend: "GStreamer",
            frames: self.shared.frames.load(Ordering::Relaxed),
            file_fps: *self.shared.fps.lock().unwrap_or_else(|e| e.into_inner()),
            decoder_drops: None,
            on_card: self.shared.on_card.load(Ordering::Relaxed),
            output_drops: Some(self.shared.dropped.load(Ordering::Relaxed) as i64),
            last_frame_cost: Duration::from_micros(
                self.shared.last_cost_micros.load(Ordering::Relaxed),
            ),
            video_size: *self.shared.size.lock().unwrap_or_else(|e| e.into_inner()),
            hardware_decoding: self.decoder(),
        }
    }
}

impl Drop for GstPlayer {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        let _ = self.pipeline.set_state(gst::State::Null);
        if let Some(thread) = self.bus_thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
impl GstPlayer {
    fn device(&self) -> &DeviceSink {
        match &self.audio {
            AudioPath::Device(device) => device,
            AudioPath::Mixer(..) | AudioPath::Silent => panic!("plays into the mixer"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::Meter;

    const CLIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/160x90-1s-tone.mp4");

    fn fake_sink(name: &str) -> gst::Element {
        gst::ElementFactory::make("fakesink")
            .name(name)
            .property("sync", true)
            .build()
            .expect("fakesink")
    }

    fn frames(player: &GstPlayer) -> u64 {
        player.shared.frames.load(Ordering::Relaxed)
    }

    fn wait(what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < deadline, "no {what} after 10 seconds");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Moving the sound to another device mid-play keeps the video going
    /// and the new device receiving sound.
    #[test]
    fn sound_moves_to_another_device_while_playing() {
        init().expect("GStreamer starts");
        let media = MediaRef::looping(CLIP);
        let first = fake_sink("first");
        let audio = DeviceSink::for_test(first.clone()).expect("audio output");
        let output = AudioOutput {
            device: Some("test-a".into()),
            volume: 0.5,
            muted: false,
        };
        let player = GstPlayer::open_with(&media, &output, audio).expect("opens");
        wait("first frames", || frames(&player) > 5);
        let (gain, _) = player.device().level();
        assert!(
            (gain - 0.125).abs() < 1e-6,
            "volume 0.5 as heard is gain 0.125"
        );

        let second = fake_sink("second");
        player
            .device()
            .switch_to_test_sink(second.clone())
            .expect("switches");
        wait("the old device leaving", || first.parent().is_none());
        let bin = player.device().element();
        assert_eq!(
            second.parent().as_ref(),
            Some(bin.upcast_ref::<gst::Object>())
        );

        // Video keeps moving after the switch, including through a loop.
        let before = frames(&player);
        wait("video after the switch", || frames(&player) > before + 40);
        assert_eq!(player.state(), PlayerState::Playing);
        // The new device has been given sound.
        let last: Option<gst::Sample> = second.property("last-sample");
        assert!(last.is_some(), "the new device received sound");

        player.set_audio(&AudioOutput {
            device: Some("test-b".into()),
            volume: 1.0,
            muted: true,
        });
        let (gain, muted) = player.device().level();
        assert!((gain - 1.0).abs() < 1e-6);
        assert!(muted);
    }

    /// An unplugged device makes its element fail mid-stream. The video
    /// must keep going, with the sound moved to the system default.
    #[test]
    fn video_keeps_playing_when_the_audio_device_fails() {
        init().expect("GStreamer starts");
        let media = MediaRef::looping(CLIP);
        let failing = gst_app::AppSink::builder().sync(true).build();
        let received = Arc::new(AtomicU64::new(0));
        let count = received.clone();
        failing.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let _ = sink.pull_sample();
                    if count.fetch_add(1, Ordering::SeqCst) < 5 {
                        return Ok(gst::FlowSuccess::Ok);
                    }
                    // What WASAPI does when the device is unplugged.
                    gst::element_error!(sink, gst::ResourceError::Write, ["device unplugged"]);
                    Err(gst::FlowError::Error)
                })
                .build(),
        );
        let failing: gst::Element = failing.upcast();
        let audio = DeviceSink::for_test(failing.clone()).expect("audio output");
        let player = GstPlayer::open_with(&media, &AudioOutput::default(), audio).expect("opens");
        wait("the device failing", || received.load(Ordering::SeqCst) > 5);
        wait("the failed device leaving", || failing.parent().is_none());
        let before = frames(&player);
        wait("video after the failure", || frames(&player) > before + 40);
        assert_eq!(player.state(), PlayerState::Playing);
        assert!(player.audio_device_missing());
    }

    /// A video's sound goes through the mixer: it reaches the device, shows
    /// on the Video strip's meter, follows the strip's mute, and the video
    /// is held back by the mixer's delay.
    #[test]
    fn video_sound_goes_through_the_mixer() {
        init().expect("GStreamer starts");
        let device = DeviceSink::for_test(fake_sink("mixer-device")).expect("device");
        let mixer = Mixer::start_with(device, &AudioOutput::default()).expect("mixer starts");
        let media = MediaRef::looping(CLIP);
        let player = GstPlayer::open(&media, &AudioRoute::Mixer(mixer.clone())).expect("opens");
        wait("first frames", || frames(&player) > 5);
        wait("sound on the Video strip", || {
            mixer
                .peak(Meter::Strip(SourceKind::Video))
                .is_some_and(|db| db > -40.0)
        });
        wait("sound on Main", || {
            mixer.peak(Meter::Mix(0)).is_some_and(|db| db > -40.0)
        });
        assert!(
            mixer
                .peak(Meter::Strip(SourceKind::Web))
                .is_some_and(|db| db < -90.0)
        );

        let delay = mixer.delay();
        assert!(delay > Duration::ZERO, "the mixer reports its delay");
        wait("video waiting for the sound", || {
            player.video_sink.property::<i64>("ts-offset") == mixer.video_hold_back()
        });

        mixer.set_strip(
            SourceKind::Video,
            crate::StripLevel {
                volume: 1.0,
                muted: true,
            },
        );
        wait("the Video strip going quiet", || {
            mixer
                .peak(Meter::Strip(SourceKind::Video))
                .is_some_and(|db| db < -90.0)
        });

        // Taking the video away leaves the mixer running.
        drop(player);
        std::thread::sleep(Duration::from_millis(300));
        mixer.inner_peaks_clear();
        wait("the mixer still running", || {
            mixer.peak(Meter::Mix(0)).is_some()
        });
    }

    /// Strips reach other mixes only when sent there, and the operator's
    /// sound delay changes how far video is held back.
    #[test]
    fn sends_and_sound_delay() {
        init().expect("GStreamer starts");
        let device = DeviceSink::for_test(fake_sink("sends-device")).expect("device");
        let mixer = Mixer::start_with(device, &AudioOutput::default()).expect("mixer starts");
        let media = MediaRef::looping(CLIP);
        let player = GstPlayer::open(&media, &AudioRoute::Mixer(mixer.clone())).expect("opens");
        wait("sound on Main", || {
            mixer.peak(Meter::Mix(0)).is_some_and(|db| db > -40.0)
        });
        wait("nothing on Mix 2 yet", || {
            mixer.peak(Meter::Mix(1)).is_some_and(|db| db < -90.0)
        });
        mixer.set_send(SourceKind::Video, 1, true);
        wait("sound on Mix 2 once sent", || {
            mixer.peak(Meter::Mix(1)).is_some_and(|db| db > -40.0)
        });
        mixer.set_send(SourceKind::Video, 0, false);
        wait("Main quiet once not sent", || {
            mixer.peak(Meter::Mix(0)).is_some_and(|db| db < -90.0)
        });

        mixer.set_sound_delay(20);
        let expected = mixer.delay().as_nanos() as i64 - 20_000_000;
        assert_eq!(mixer.video_hold_back(), expected);
        wait("video following the sound delay", || {
            player.video_sink.property::<i64>("ts-offset") == mixer.video_hold_back()
        });
    }

    /// Effects work before the fader, on the strip or mix they are set for,
    /// and stop when they are off.
    #[test]
    fn effects_change_a_strip_and_a_mix() {
        use lucerna_core::effects::Effects;
        init().expect("GStreamer starts");
        let device = DeviceSink::for_test(fake_sink("effects-device")).expect("device");
        let mixer = Mixer::start_with(device, &AudioOutput::default()).expect("mixer starts");
        let media = MediaRef::looping(CLIP);
        let _player = GstPlayer::open(&media, &AudioRoute::Mixer(mixer.clone())).expect("opens");
        let (strip, main) = (Meter::Strip(SourceKind::Video), Meter::Mix(0));
        wait("sound on Main", || {
            mixer.peak(main).is_some_and(|db| db > -40.0)
        });
        let settle = || std::thread::sleep(Duration::from_millis(400));
        let before = loudest(&mixer, main);
        let mut effects = Effects::default();
        effects.limiter.on = true;
        effects.limiter.ceiling = before as f32 - 6.0;
        mixer.set_effects(main, effects);
        settle();
        let (on_strip, on_main) = (loudest(&mixer, strip), loudest(&mixer, main));
        assert!(
            (on_strip - before).abs() < 1.0,
            "the strip stays: {on_strip}"
        );
        assert!(
            (on_main - before + 6.0).abs() < 0.5,
            "{before} -> {on_main}"
        );
        assert!(mixer.turned_down(main) > 0.0);
        assert_eq!(mixer.turned_down(strip), 0.0);
        effects.limiter.ceiling = before as f32 - 12.0;
        mixer.set_effects(strip, effects);
        mixer.set_effects(main, Effects::default());
        settle();
        let on_main = loudest(&mixer, main);
        assert!(
            (on_main - before + 12.0).abs() < 0.5,
            "{before} -> {on_main}"
        );
        mixer.set_effects(strip, Effects::default());
        wait("the sound as it was, once the effects are off", || {
            (loudest(&mixer, main) - before).abs() < 1.0
        });
        assert_eq!(mixer.turned_down(strip), 0.0);
    }

    /// An item's trim lowers its sound on its strip, from the start and
    /// while playing.
    #[test]
    fn trim_sets_the_items_own_level() {
        init().expect("GStreamer starts");
        let device = DeviceSink::for_test(fake_sink("trim-device")).expect("device");
        let mixer = Mixer::start_with(device, &AudioOutput::default()).expect("mixer starts");
        let media = MediaRef {
            looping: true,
            trim_db: -6,
            ..MediaRef::once(CLIP)
        };
        let player = GstPlayer::open(&media, &AudioRoute::Mixer(mixer.clone())).expect("opens");
        let AudioPath::Mixer(_, trim) = &player.audio else {
            panic!("plays into the mixer");
        };
        let gain = trim.gain().expect("trim attached");
        assert!((gain - 0.501).abs() < 0.01, "−6 dB is about half: {gain}");
        wait("sound on the Video strip", || {
            mixer
                .peak(Meter::Strip(SourceKind::Video))
                .is_some_and(|db| db > -60.0)
        });
        let loud = loudest(&mixer, Meter::Strip(SourceKind::Video));
        player.set_trim(-18);
        std::thread::sleep(Duration::from_millis(300));
        let quiet = loudest(&mixer, Meter::Strip(SourceKind::Video));
        let drop = loud - quiet;
        assert!(
            (drop - 12.0).abs() < 2.0,
            "12 dB quieter, got {drop:.1} dB ({loud:.1} -> {quiet:.1})"
        );
    }

    /// The loudest peak a meter shows while the clip, a second long, plays
    /// once from start to end.
    fn loudest(mixer: &Mixer, meter: Meter) -> f64 {
        let deadline = Instant::now() + Duration::from_millis(1500);
        let mut most = f64::NEG_INFINITY;
        while Instant::now() < deadline {
            if let Some(db) = mixer.peak(meter) {
                most = most.max(db);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        most
    }

    /// A live picture shows, and a filter changes how it looks.
    #[test]
    fn a_live_source_shows_and_takes_a_filter() {
        init().expect("GStreamer starts");
        let source = gst::ElementFactory::make("videotestsrc")
            .property("is-live", true)
            .build()
            .expect("videotestsrc");
        let size = gst::Caps::builder("video/x-raw")
            .field("width", 640)
            .field("height", 360)
            .build();
        let player = GstPlayer::open_live(source, Some(size)).expect("opens");
        wait("pictures", || frames(&player) > 3);
        assert_eq!(player.latest_frame().unwrap().width, 640);
        player.set_filter(PictureFilter {
            blur: 100,
            ..PictureFilter::default()
        });
        wait("a blurred picture", || {
            player.latest_frame().is_some_and(|f| f.width < 200)
        });
        assert_eq!(player.state(), PlayerState::Playing);
    }

    /// Pictures on the graphics card, as Windows screens send them, show too.
    #[test]
    fn a_source_on_the_graphics_card_shows() {
        init().expect("GStreamer starts");
        // Only Windows with a graphics card has this.
        let Ok(source) = gst::parse::bin_from_description(
            "videotestsrc is-live=true ! video/x-raw,format=BGRA ! d3d11upload",
            true,
        ) else {
            return;
        };
        let player = GstPlayer::open_live(source.upcast(), None).expect("opens");
        wait("pictures", || frames(&player) > 3);
    }

    /// Frames that stay on the graphics card, as another device of the app
    /// would read them. The clip's pixels must be the same either way.
    #[cfg(windows)]
    #[test]
    fn frames_stay_on_the_graphics_card() {
        init().expect("GStreamer starts");
        let sink = |name| DeviceSink::for_test(fake_sink(name)).expect("sink");
        let media = MediaRef::looping(CLIP);
        let player =
            GstPlayer::open_with(&media, &AudioOutput::default(), sink("card")).expect("opens");
        assert!(player.stats().on_card, "this computer has a graphics card");
        wait("frames on the card", || frames(&player) > 10);
        let frame = player.latest_frame().expect("a frame");
        assert!(matches!(frame.pixels, FramePixels::Card(_)));
        let (width, height, bgra) = frame.to_bgra(u32::MAX).expect("the texture is read");
        assert_eq!((width, height), (160, 90));
        let bright = bgra.as_chunks::<4>().0.iter();
        let bright = bright.filter(|p| p[..3].iter().any(|c| *c > 60)).count();
        assert!(bright > 1000, "only {bright} pixels aren't dark");
        player.set_filter(PictureFilter {
            blur: 100,
            ..PictureFilter::default()
        });
        wait("a blurred frame", || {
            player.latest_frame().is_some_and(|f| f.width < 100)
        });
    }

    /// A start and an end point play only that part, and the end is
    /// reported.
    #[test]
    fn a_part_of_a_file_plays_and_ends() {
        let media = MediaRef {
            start_ms: 400,
            end_ms: 700,
            ..MediaRef::once(CLIP)
        };
        init().expect("GStreamer starts");
        let player = GstPlayer::open_with(
            &media,
            &AudioOutput::default(),
            DeviceSink::for_test(fake_sink("part")).expect("sink"),
        )
        .expect("opens");
        let started = Instant::now();
        wait("end", || player.state() == PlayerState::Ended);
        assert!(player.position().unwrap() >= Duration::from_millis(690));
        assert!(started.elapsed() < Duration::from_millis(2500));
        assert!(player.duration().unwrap() >= Duration::from_millis(900));
    }
}
