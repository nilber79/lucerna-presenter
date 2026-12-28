//! The mixer inside Lucerna (M5, AUDIO_MANAGER_PROPOSAL.md).
//!
//! Players no longer play to a device themselves. Each hands its sound to
//! the mixer as a [`MixerInput`]; inputs of one kind (all videos, all web
//! pages) meet on that kind's strip, which has a fader, mute and level
//! meter; the strips meet on the Main mix, which plays to the chosen device
//! through the M4 [`DeviceSink`].
//!
//! Each strip and mix can have effects before its fader ([`crate::effects`]).
//!
//! ```text
//! video input ─┐
//!              ├─ Video strip (fader, mute, meter) ─┐
//! video input ─┘                                    ├─ Main mix (meter) ─ device
//! web input ──── Web strip   (fader, mute, meter) ──┘     (fader, mute)
//! ```
//!
//! The mixer runs all the time on the system clock, so sound sources that
//! come and go never stop it, and every player's own pipeline runs on the
//! same clock. Sound takes a little longer to reach the device through the
//! mixer than video takes to reach the screen; [`Mixer::delay`] says how
//! much, and players hold video back by that amount so the two stay in step.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;

use lucerna_core::effects::Effects;

use crate::{
    AudioOutput, OpenError,
    audio::DeviceSink,
    effects::{Processor, Wanted},
};

/// The format every input is converted to before mixing.
const RATE: i32 = 48_000;
const CHANNELS: i32 = 2;

/// How long a strip waits for late sound from its inputs before mixing
/// without it. Inputs arrive in packets of about 10–25 ms.
const INPUT_WAIT: Duration = Duration::from_millis(30);

fn mix_caps() -> gst::Caps {
    gst::Caps::builder("audio/x-raw")
        .field(
            "format",
            if cfg!(target_endian = "little") {
                "F32LE"
            } else {
                "F32BE"
            },
        )
        .field("layout", "interleaved")
        .field("rate", RATE)
        .field("channels", CHANNELS)
        .build()
}

/// The kinds of sound source. Each has one strip, so the mixer looks the
/// same every time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    /// Slide videos and opened videos.
    Video,
    /// Music and sounds played on their own.
    Audio,
    /// Web pages.
    Web,
    /// The metronome.
    Click,
}

impl SourceKind {
    /// Every kind, in mixer order.
    pub const ALL: [SourceKind; 4] = [
        SourceKind::Video,
        SourceKind::Audio,
        SourceKind::Web,
        SourceKind::Click,
    ];

    fn key(self) -> &'static str {
        match self {
            SourceKind::Video => "video",
            SourceKind::Audio => "audio",
            SourceKind::Web => "web",
            SourceKind::Click => "click",
        }
    }

    /// Name for the operator.
    pub fn label(self) -> &'static str {
        match self {
            SourceKind::Video => "Video",
            SourceKind::Audio => "Music",
            SourceKind::Web => "Web pages",
            SourceKind::Click => "Metronome",
        }
    }
}

/// A strip's fader and mute.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StripLevel {
    /// From 0 (silent) through 1 (0 dB) to `MAX_VOLUME`, as heard.
    pub volume: f64,
    /// Silences the strip without losing its fader.
    pub muted: bool,
}

impl Default for StripLevel {
    fn default() -> Self {
        Self {
            volume: 1.0,
            muted: false,
        }
    }
}

/// How many mixes there can be: Main and up to five more. The extra ones
/// are built from the start and switched off until the operator adds them,
/// so adding one never disturbs sound that is already playing.
pub const MIXES: usize = 6;

/// One mix's output: on or off, which device, fader and mute.
#[derive(Debug, Clone, PartialEq)]
pub struct MixOutput {
    /// Whether the mix plays at all. Main is always on.
    pub enabled: bool,
    /// Device, fader and mute.
    pub output: AudioOutput,
    /// Which pair of the device's channels it plays on: 0 is channels
    /// 1–2, 1 is 3–4 and so on. Ignored on a stereo device.
    pub pair: u32,
}

/// A level meter to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meter {
    /// After a strip's fader.
    Strip(SourceKind),
    /// A mix, before its fader (so it shows what is sent to it).
    Mix(usize),
}

impl Meter {
    fn element_name(self) -> String {
        match self {
            Meter::Strip(kind) => format!("level-{}", kind.key()),
            Meter::Mix(index) => format!("level-mix-{index}"),
        }
    }
}

struct Strip {
    mixer: gst::Element,
    fader: gst::Element,
    /// One volume element per mix: the strip's send to that mix.
    sends: Vec<gst::Element>,
}

struct Inner {
    pipeline: gst::Pipeline,
    strips: HashMap<SourceKind, Strip>,
    mixes: Vec<Arc<DeviceSink>>,
    outputs: Mutex<Vec<MixOutput>>,
    /// How much later the operator wants sound than the mixer's own timing
    /// gives, in ns (negative: earlier). Lines sound up with a picture that
    /// takes longer to reach the screen (TV processing and the like).
    sound_delay: AtomicI64,
    next_input: AtomicU64,
    /// What each strip and mix does to its sound, by its meter's name.
    effects: HashMap<String, Arc<Wanted>>,
    /// Peak level of each meter, in dB, from the level elements.
    peaks: Arc<Mutex<HashMap<String, f64>>>,
    stop: Arc<AtomicBool>,
    bus_thread: Mutex<Option<JoinHandle<()>>>,
}

/// The running mixer. Cheap to clone; the mixer stops when the last clone
/// is dropped.
#[derive(Clone)]
pub struct Mixer {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Mixer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mixer").finish_non_exhaustive()
    }
}

fn make(factory: &str) -> Result<gst::Element, OpenError> {
    gst::ElementFactory::make(factory)
        .build()
        .map_err(|_| OpenError(format!("GStreamer has no {factory}")))
}

fn build_error(what: &str) -> OpenError {
    OpenError(format!("could not build the mixer ({what})"))
}

/// A silent live source that keeps a mixer producing sound, at the right
/// pace, while nothing is playing into it.
fn silence() -> Result<(gst::Element, gst::Element), OpenError> {
    let source = gst::ElementFactory::make("audiotestsrc")
        .property_from_str("wave", "silence")
        .property("is-live", true)
        .property("samplesperbuffer", RATE / 100)
        .build()
        .map_err(|_| OpenError("GStreamer has no audiotestsrc".into()))?;
    let caps = gst::ElementFactory::make("capsfilter")
        .property("caps", mix_caps())
        .build()
        .map_err(|_| OpenError("GStreamer has no capsfilter".into()))?;
    Ok((source, caps))
}

fn audiomixer(name: &str) -> Result<gst::Element, OpenError> {
    gst::ElementFactory::make("audiomixer")
        .name(name)
        .property("latency", INPUT_WAIT.as_nanos() as u64)
        .build()
        .map_err(|_| OpenError("GStreamer has no audiomixer".into()))
}

fn level(name: &str) -> Result<gst::Element, OpenError> {
    gst::ElementFactory::make("level")
        .name(name)
        .property("interval", 50_000_000u64)
        .property("post-messages", true)
        .build()
        .map_err(|_| OpenError("GStreamer has no level element".into()))
}

/// A place in the pipeline where effects work on the sound.
fn effects() -> Result<(gst::Element, Arc<Wanted>), OpenError> {
    let element = gst::ElementFactory::make("capsfilter")
        .property("caps", mix_caps())
        .build()
        .map_err(|_| OpenError("GStreamer has no capsfilter".into()))?;
    let wanted = Arc::<Wanted>::default();
    let processor = Mutex::new((Processor::new(wanted.clone()), Vec::new()));
    let pad = element
        .static_pad("src")
        .ok_or_else(|| build_error("effects"))?;
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        let mut processor = processor.lock().unwrap_or_else(|e| e.into_inner());
        let (processor, samples) = &mut *processor;
        if processor.is_needed()
            && let Some(buffer) = info.buffer_mut()
        {
            let buffer = buffer.make_mut();
            // Silence is only marked as such, and would be skipped later.
            buffer.unset_flags(gst::BufferFlags::GAP);
            if let Ok(mut bytes) = buffer.map_writable() {
                let frames = bytes.as_chunks_mut::<8>().0;
                samples.clear();
                samples.extend(frames.iter().map(|[a, b, c, d, e, f, g, h]| {
                    [
                        f32::from_ne_bytes([*a, *b, *c, *d]),
                        f32::from_ne_bytes([*e, *f, *g, *h]),
                    ]
                }));
                processor.run(samples);
                for (frame, [left, right]) in frames.iter_mut().zip(&*samples) {
                    frame[..4].copy_from_slice(&left.to_ne_bytes());
                    frame[4..].copy_from_slice(&right.to_ne_bytes());
                }
            }
        }
        gst::PadProbeReturn::Ok
    });
    Ok((element, wanted))
}

/// Adds a silent source to an audiomixer so it keeps running.
fn keep_running(pipeline: &gst::Pipeline, mixer: &gst::Element) -> Result<(), OpenError> {
    let (quiet, quiet_caps) = silence()?;
    pipeline
        .add_many([&quiet, &quiet_caps])
        .and_then(|()| gst::Element::link_many([&quiet, &quiet_caps, mixer]))
        .map_err(|_| build_error("silence"))
}

impl Mixer {
    /// Builds the mixer and starts it, playing Main to `main`. The other
    /// mixes start switched off.
    pub fn start(main: &AudioOutput) -> Result<Self, OpenError> {
        crate::gst::init()?;
        let device = DeviceSink::new(main.device.as_deref())?;
        Self::start_with(device, main)
    }

    pub(crate) fn start_with(main: DeviceSink, output: &AudioOutput) -> Result<Self, OpenError> {
        crate::gst::init()?;
        let pipeline = gst::Pipeline::with_name("lucerna-mixer");
        // Every player and the mixer share the system clock, so sound from
        // a player arrives at the pace the mixer plays it.
        pipeline.use_clock(Some(&gst::SystemClock::obtain()));

        main.set_level(output.volume, output.muted);
        let mut mixes = vec![Arc::new(main)];
        for _ in 1..MIXES {
            mixes.push(Arc::new(DeviceSink::new_off()?));
        }
        let mut mix_inputs = Vec::new();
        let mut all_effects = HashMap::new();
        for (index, sink) in mixes.iter().enumerate() {
            let mixer = audiomixer(&format!("mix-{index}"))?;
            let meter = level(&format!("level-mix-{index}"))?;
            let device = sink.element();
            let (effects, wanted) = effects()?;
            all_effects.insert(Meter::Mix(index).element_name(), wanted);
            pipeline
                .add_many([&mixer, &effects, &meter, &device])
                .and_then(|()| gst::Element::link_many([&mixer, &effects, &meter, &device]))
                .map_err(|_| build_error("mix"))?;
            keep_running(&pipeline, &mixer)?;
            mix_inputs.push(mixer);
        }

        let mut strips = HashMap::new();
        for kind in SourceKind::ALL {
            let key = kind.key();
            let mixer = audiomixer(&format!("strip-{key}"))?;
            let fader = make("volume")?;
            let meter = level(&format!("level-{key}"))?;
            let tee = make("tee")?;
            let (effects, wanted) = effects()?;
            all_effects.insert(Meter::Strip(kind).element_name(), wanted);
            pipeline
                .add_many([&mixer, &effects, &fader, &meter, &tee])
                .and_then(|()| gst::Element::link_many([&mixer, &effects, &fader, &meter, &tee]))
                .map_err(|_| build_error("strip"))?;
            keep_running(&pipeline, &mixer)?;
            let mut sends = Vec::new();
            for (index, mix) in mix_inputs.iter().enumerate() {
                let queue = make("queue")?;
                let send = make("volume")?;
                // Every strip goes to Main at first, to nothing else.
                send.set_property("mute", index != 0);
                pipeline
                    .add_many([&queue, &send])
                    .and_then(|()| gst::Element::link_many([&tee, &queue, &send, mix]))
                    .map_err(|_| build_error("send"))?;
                sends.push(send);
            }
            strips.insert(
                kind,
                Strip {
                    mixer,
                    fader,
                    sends,
                },
            );
        }

        let outputs = (0..MIXES)
            .map(|index| MixOutput {
                enabled: index == 0,
                output: if index == 0 {
                    output.clone()
                } else {
                    AudioOutput::default()
                },
                pair: 0,
            })
            .collect();
        let peaks = Arc::new(Mutex::new(HashMap::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let bus = pipeline.bus().ok_or_else(|| build_error("no bus"))?;
        let bus_thread = std::thread::Builder::new()
            .name("mixer-bus".into())
            .spawn({
                let pipeline = pipeline.downgrade();
                let mixes = mixes.clone();
                let peaks = peaks.clone();
                let stop = stop.clone();
                move || watch_bus(&bus, &pipeline, &mixes, &peaks, &stop)
            })
            .map_err(|error| OpenError(format!("could not start a thread: {error}")))?;

        pipeline
            .set_state(gst::State::Playing)
            .map_err(|_| OpenError("the mixer could not start playing".into()))?;
        // Wait until it runs, so its delay is known before the first player
        // asks for it.
        let _ = pipeline.state(gst::ClockTime::from_seconds(2));
        Ok(Self {
            inner: Arc::new(Inner {
                pipeline,
                strips,
                mixes,
                outputs: Mutex::new(outputs),
                sound_delay: AtomicI64::new(0),
                next_input: AtomicU64::new(1),
                effects: all_effects,
                peaks,
                stop,
                bus_thread: Mutex::new(Some(bus_thread)),
            }),
        })
    }

    /// Plays Main to another device or channel pair, or changes its fader
    /// and mute.
    pub fn set_main_output(&self, output: &AudioOutput, pair: u32) -> Result<(), OpenError> {
        self.set_mix(
            0,
            &MixOutput {
                enabled: true,
                output: output.clone(),
                pair,
            },
        )
    }

    /// Turns a mix on or off, or changes its device, fader or mute. Main
    /// (index 0) can't be turned off.
    pub fn set_mix(&self, index: usize, mix: &MixOutput) -> Result<(), OpenError> {
        let Some(sink) = self.inner.mixes.get(index) else {
            return Ok(());
        };
        let enabled = mix.enabled || index == 0;
        if let Some(slot) = self
            .inner
            .outputs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(index)
        {
            *slot = MixOutput {
                enabled,
                output: mix.output.clone(),
                pair: mix.pair,
            };
        }
        sink.set_level(mix.output.volume, mix.output.muted);
        if enabled {
            sink.switch_pair(mix.output.device.as_deref(), mix.pair)
        } else {
            sink.turn_off()
        }
    }

    /// Main's device, fader and mute.
    pub fn main_output(&self) -> AudioOutput {
        self.inner
            .outputs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .first()
            .map(|mix| mix.output.clone())
            .unwrap_or_default()
    }

    /// Sets a strip's fader and mute.
    pub fn set_strip(&self, kind: SourceKind, level: StripLevel) {
        if let Some(strip) = self.inner.strips.get(&kind) {
            strip
                .fader
                .set_property("volume", crate::audio::linear_gain(level.volume));
            strip.fader.set_property("mute", level.muted);
        }
    }

    /// Changes the effects of a strip or mix. They work before its fader.
    pub fn set_effects(&self, of: Meter, effects: Effects) {
        if let Some(wanted) = self.inner.effects.get(&of.element_name()) {
            wanted.set(effects);
        }
    }

    /// How many dB the effects of a strip or mix turn it down now.
    pub fn turned_down(&self, of: Meter) -> f64 {
        let wanted = self.inner.effects.get(&of.element_name());
        wanted.map_or(0.0, |wanted| wanted.down())
    }

    /// Sends a strip to a mix, or stops sending it.
    pub fn set_send(&self, kind: SourceKind, mix: usize, on: bool) {
        if let Some(send) = self
            .inner
            .strips
            .get(&kind)
            .and_then(|strip| strip.sends.get(mix))
        {
            send.set_property("mute", !on);
        }
    }

    /// Whether a mix's chosen device wasn't found, so it plays on the
    /// system default instead.
    pub fn device_missing(&self, mix: usize) -> bool {
        self.inner
            .mixes
            .get(mix)
            .is_some_and(|sink| !sink.is_off() && sink.device_missing())
    }

    /// How much later sound reaches Main's device than it would without
    /// the mixer: the time the mixer holds sound to mix it, plus the
    /// device's buffer.
    pub fn delay(&self) -> Duration {
        let mut query = gst::query::Latency::new();
        if self.inner.pipeline.query(&mut query) {
            let (_, min, _) = query.result();
            return Duration::from_nanos(min.nseconds());
        }
        Duration::ZERO
    }

    /// Makes sound later (positive) or earlier (negative) than the mixer's
    /// own timing, to line it up with a picture that takes longer to show.
    pub fn set_sound_delay(&self, delay_ms: i32) {
        self.inner
            .sound_delay
            .store(i64::from(delay_ms) * 1_000_000, Ordering::Relaxed);
    }

    /// How far players hold video back behind their sound, in ns: the
    /// mixer's delay less the operator's sound delay. Negative means sound
    /// is held back instead.
    pub(crate) fn video_hold_back(&self) -> i64 {
        self.delay().as_nanos() as i64 - self.inner.sound_delay.load(Ordering::Relaxed)
    }

    /// How far video is held back behind its sound, in ms (negative: sound
    /// is held back instead), for the operator.
    pub fn video_hold_back_ms(&self) -> f64 {
        self.video_hold_back() as f64 / 1_000_000.0
    }

    /// The newest peak level of a meter in dB (0 is full scale), or `None`
    /// before any sound was measured.
    pub fn peak(&self, meter: Meter) -> Option<f64> {
        self.inner
            .peaks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&meter.element_name())
            .copied()
    }

    #[cfg(test)]
    pub(crate) fn inner_peaks_clear(&self) {
        self.inner
            .peaks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    /// Adds an input to a strip. Sound pushed into it must be 32-bit float
    /// samples, interleaved, at `rate` with `channels` channels; it is
    /// converted to the mixer's format and set to the item's `trim`.
    /// Dropping the input removes it.
    pub(crate) fn connect(
        &self,
        kind: SourceKind,
        rate: u32,
        channels: usize,
        trim: &Trim,
    ) -> Result<MixerInput, OpenError> {
        let strip = self
            .inner
            .strips
            .get(&kind)
            .ok_or_else(|| build_error("no strip"))?;
        if rate == 0 || channels == 0 {
            return Err(OpenError(format!(
                "unusable sound format ({rate} Hz, {channels} channels)"
            )));
        }
        let id = self.inner.next_input.fetch_add(1, Ordering::Relaxed);
        let caps = gst::Caps::builder("audio/x-raw")
            .field(
                "format",
                if cfg!(target_endian = "little") {
                    "F32LE"
                } else {
                    "F32BE"
                },
            )
            .field("layout", "interleaved")
            .field("rate", rate as i32)
            .field("channels", channels as i32)
            .build();
        let src = gst_app::AppSrc::builder()
            .name(format!("input-{id}"))
            .caps(&caps)
            .is_live(true)
            .do_timestamp(true)
            .format(gst::Format::Time)
            // Sound is stamped as it arrives, so it is never early; it can
            // wait in the source's queue, which holds about half a second.
            // Without these the source reports a maximum below its minimum
            // and the mixer can't work out its delay.
            .min_latency(0)
            .max_latency(500_000_000)
            .build();
        let convert = make("audioconvert")?;
        let level = make("volume")?;
        trim.attach(&level);
        let resample = make("audioresample")?;
        let bin = gst::Bin::with_name(&format!("input-bin-{id}"));
        bin.add_many([src.upcast_ref(), &convert, &level, &resample])
            .and_then(|()| gst::Element::link_many([src.upcast_ref(), &convert, &level, &resample]))
            .map_err(|_| build_error("input"))?;
        let out = resample
            .static_pad("src")
            .ok_or_else(|| build_error("input pad"))?;
        let ghost = gst::GhostPad::with_target(&out).map_err(|_| build_error("input pad"))?;
        bin.add_pad(&ghost).map_err(|_| build_error("input pad"))?;
        self.inner
            .pipeline
            .add(&bin)
            .map_err(|_| build_error("input"))?;
        let mixer_pad = strip
            .mixer
            .request_pad_simple("sink_%u")
            .ok_or_else(|| build_error("strip pad"))?;
        ghost
            .link(&mixer_pad)
            .map_err(|_| build_error("input link"))?;
        bin.sync_state_with_parent()
            .map_err(|_| build_error("input start"))?;
        Ok(MixerInput {
            pipeline: self.inner.pipeline.clone(),
            mixer: strip.mixer.clone(),
            mixer_pad,
            bin,
            src,
            channels,
        })
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.pipeline.set_state(gst::State::Null);
        if let Some(thread) = self
            .bus_thread
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = thread.join();
        }
    }
}

fn watch_bus(
    bus: &gst::Bus,
    pipeline: &gst::glib::WeakRef<gst::Pipeline>,
    mixes: &[Arc<DeviceSink>],
    peaks: &Mutex<HashMap<String, f64>>,
    stop: &AtomicBool,
) {
    while !stop.load(Ordering::SeqCst) {
        let Some(message) = bus.timed_pop(gst::ClockTime::from_mseconds(100)) else {
            continue;
        };
        match message.view() {
            gst::MessageView::Element(element) => {
                let Some(structure) = element.structure() else {
                    continue;
                };
                if structure.name() != "level" {
                    continue;
                }
                let Some(source) = message.src().map(|s| s.name().to_string()) else {
                    continue;
                };
                // The loudest channel's peak, in dB.
                let peak = structure
                    .get::<gst::glib::ValueArray>("peak")
                    .ok()
                    .and_then(|values| {
                        values
                            .iter()
                            .filter_map(|v| v.get::<f64>().ok())
                            .reduce(f64::max)
                    });
                if let Some(peak) = peak {
                    peaks
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(source, peak);
                }
            }
            // A mix's device went away: that mix carries on with the
            // system default. The mixer is live, so it simply starts again.
            gst::MessageView::Error(_)
                if mixes
                    .iter()
                    .any(|mix| mix.owns(message.src()) && mix.fall_back_to_default().is_ok()) =>
            {
                if let Some(pipeline) = pipeline.upgrade() {
                    let _ = pipeline.set_state(gst::State::Ready);
                    let _ = pipeline.set_state(gst::State::Playing);
                }
            }
            gst::MessageView::Error(error) => {
                eprintln!("Mixer: {}", error.error());
            }
            _ => {}
        }
    }
}

/// One item's own sound level (its trim), shared between the player that
/// owns the item and the mixer input its sound goes through. The input may
/// come later than the player (a web page's sound starts when the page
/// first plays something), so the level is kept here and applied when it
/// does.
#[derive(Clone, Default)]
pub(crate) struct Trim {
    inner: Arc<Mutex<TrimState>>,
}

#[derive(Default)]
struct TrimState {
    db: i32,
    /// How far a fade has turned it down: 0 is not at all.
    faded: f64,
    element: Option<gst::Element>,
}

impl TrimState {
    fn apply(&self) {
        if let Some(element) = &self.element {
            element.set_property("volume", db_gain(self.db) * (1.0 - self.faded));
        }
    }
}

/// Linear gain for a level in dB.
fn db_gain(db: i32) -> f64 {
    10f64.powf(f64::from(db) / 20.0)
}

impl Trim {
    /// A trim set to `db`.
    pub fn new(db: i32) -> Self {
        let trim = Self::default();
        trim.set_db(db);
        trim
    }

    /// Changes the level, at once if the sound is already flowing.
    pub fn set_db(&self, db: i32) {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        state.db = db;
        state.apply();
    }

    /// Turns the item down for a fade: 1 is as set, 0 silent.
    pub fn set_fade(&self, level: f64) {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        state.faded = 1.0 - level.clamp(0.0, 1.0);
        state.apply();
    }

    fn attach(&self, element: &gst::Element) {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        state.element = Some(element.clone());
        state.apply();
    }

    #[cfg(test)]
    pub fn gain(&self) -> Option<f64> {
        let state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        state.element.as_ref().map(|e| e.property::<f64>("volume"))
    }
}

/// One source's way into the mixer. Dropping it takes it out.
#[cfg_attr(
    not(feature = "web"),
    allow(dead_code, reason = "channels are only checked for web page sound")
)]
pub(crate) struct MixerInput {
    pipeline: gst::Pipeline,
    mixer: gst::Element,
    mixer_pad: gst::Pad,
    bin: gst::Bin,
    src: gst_app::AppSrc,
    channels: usize,
}

#[cfg_attr(
    not(feature = "web"),
    allow(dead_code, reason = "planar packets come only from web pages")
)]
impl MixerInput {
    /// How long the mixer has been running, by its own clock.
    pub fn running_time(&self) -> Option<Duration> {
        self.pipeline.current_running_time().map(Duration::from)
    }

    /// How many channels each push must have.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Pushes interleaved samples, already in this input's format. The
    /// buffer's own timestamps are dropped: the mixer stamps sound with its
    /// arrival time, which is when the player played it.
    pub fn push_buffer(&self, buffer: &gst::BufferRef) {
        let Ok(map) = buffer.map_readable() else {
            return;
        };
        let _ = self
            .src
            .push_buffer(gst::Buffer::from_slice(map.as_slice().to_vec()));
    }

    /// Pushes one packet given as one slice per channel (Chromium's way).
    pub fn push_planar(&self, planes: &[&[f32]]) {
        if planes.len() != self.channels {
            return;
        }
        let frames = planes.iter().map(|p| p.len()).min().unwrap_or(0);
        if frames == 0 {
            return;
        }
        let mut bytes = Vec::with_capacity(frames * self.channels * 4);
        for frame in 0..frames {
            for plane in planes {
                bytes.extend_from_slice(&plane[frame].to_ne_bytes());
            }
        }
        let _ = self.src.push_buffer(gst::Buffer::from_mut_slice(bytes));
    }
}

impl Drop for MixerInput {
    fn drop(&mut self) {
        let _ = self.bin.set_state(gst::State::Null);
        if let Some(ghost) = self.bin.static_pad("src") {
            let _ = ghost.unlink(&self.mixer_pad);
        }
        self.mixer.release_request_pad(&self.mixer_pad);
        let _ = self.pipeline.remove(&self.bin);
    }
}

/// The sink a player puts in its own pipeline to send its sound to the
/// mixer: converts to the mixer's format and hands each buffer over at the
/// moment the player plays it.
pub(crate) fn player_sink(input: MixerInput) -> Result<gst::Element, OpenError> {
    let convert = make("audioconvert")?;
    let resample = make("audioresample")?;
    let caps = gst::ElementFactory::make("capsfilter")
        .property("caps", mix_caps())
        .build()
        .map_err(|_| OpenError("GStreamer has no capsfilter".into()))?;
    let sink = gst_app::AppSink::builder().sync(true).build();
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                if let Some(buffer) = sample.buffer() {
                    input.push_buffer(buffer);
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    let bin = gst::Bin::new();
    bin.add_many([&convert, &resample, &caps, sink.upcast_ref()])
        .and_then(|()| gst::Element::link_many([&convert, &resample, &caps, sink.upcast_ref()]))
        .map_err(|_| build_error("player sink"))?;
    let pad = convert
        .static_pad("sink")
        .ok_or_else(|| build_error("player sink pad"))?;
    let ghost = gst::GhostPad::with_target(&pad).map_err(|_| build_error("player sink pad"))?;
    bin.add_pad(&ghost)
        .map_err(|_| build_error("player sink pad"))?;
    Ok(bin.upcast())
}

/// The mixer's input format, for players that convert to it themselves.
pub(crate) fn input_format() -> (u32, usize) {
    (RATE as u32, CHANNELS as usize)
}
