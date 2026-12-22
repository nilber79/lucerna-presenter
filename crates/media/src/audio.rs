//! Audio output devices through GStreamer (M4 part B).
//!
//! GStreamer's device monitor lists the computer's outputs on Windows
//! (WASAPI), macOS (Core Audio) and Linux (PipeWire or PulseAudio). A
//! [`DeviceSink`] is the end of an audio chain: it plays to one device and
//! can move to another while sound is playing.

use std::sync::Mutex;

use gstreamer as gst;
use gstreamer::prelude::*;

use crate::{AudioDevice, OpenError};

/// Device properties that may name a device the same way every time, tried
/// in order. Which ones exist depends on the system's audio layer (WASAPI,
/// Core Audio, PipeWire, PulseAudio) and isn't checked on every system yet;
/// the display name is the last resort, so a saved choice still finds its
/// device by name.
const ID_PROPERTIES: [&str; 5] = [
    "device.id",
    "device.strid",
    "unique-id",
    "node.name",
    "udev.id",
];

/// The computer's audio outputs, as GStreamer lists them now.
pub fn output_devices() -> Result<Vec<AudioDevice>, OpenError> {
    Ok(monitor()?
        .iter()
        .filter(|d| !follows_default(d))
        .map(describe)
        .collect())
}

/// Windows lists a "Default Audio Render Device" entry that follows
/// whatever the system default is (it names the real device it points to
/// in `device.actual-id`). Lucerna's own "System default" choice covers
/// it, so it isn't listed twice.
fn follows_default(device: &gst::Device) -> bool {
    device.properties().is_some_and(|props| {
        props.get::<bool>("device.default").unwrap_or(false) && props.has_field("device.actual-id")
    })
}

fn describe(device: &gst::Device) -> AudioDevice {
    AudioDevice {
        id: device_id(device),
        name: device.display_name().to_string(),
        channels: device_channels(device),
    }
}

/// How many output channels a device takes: the most its caps allow, or 2
/// when the caps don't say.
fn device_channels(device: &gst::Device) -> u32 {
    let Some(caps) = device.caps() else {
        return 2;
    };
    caps.iter()
        .filter_map(|structure| {
            let value = structure.value("channels").ok()?;
            if let Ok(fixed) = value.get::<i32>() {
                return Some(fixed);
            }
            if let Ok(range) = value.get::<gst::IntRange<i32>>() {
                return Some(range.max());
            }
            if let Ok(list) = value.get::<gst::List>() {
                return list.iter().filter_map(|v| v.get::<i32>().ok()).max();
            }
            None
        })
        .max()
        .map_or(2, |most| most.max(1) as u32)
}

fn monitor() -> Result<Vec<gst::Device>, OpenError> {
    crate::gst::init()?;
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Audio/Sink"), None);
    monitor
        .start()
        .map_err(|_| OpenError("could not list audio devices".into()))?;
    let devices = monitor.devices().into_iter().collect();
    monitor.stop();
    Ok(devices)
}

fn device_id(device: &gst::Device) -> String {
    device
        .properties()
        .and_then(|props| {
            ID_PROPERTIES
                .iter()
                .find_map(|key| props.get::<String>(*key).ok())
                .filter(|id| !id.is_empty())
        })
        .unwrap_or_else(|| device.display_name().to_string())
}

/// A sink element and what was found when making it.
struct MadeSink {
    element: gst::Element,
    /// The chosen device wasn't there, so this is the system default.
    missing: bool,
    /// How many channels the device takes.
    channels: u32,
}

/// Makes the sink element for `device`: the chosen device if it is still
/// there, otherwise the system default.
fn make_sink(device: Option<&str>) -> Result<MadeSink, OpenError> {
    if let Some(id) = device {
        let found = monitor()?
            .into_iter()
            .find(|candidate| device_id(candidate) == id)
            .and_then(|candidate| {
                let channels = device_channels(&candidate);
                candidate
                    .create_element(None)
                    .ok()
                    .map(|element| (element, channels))
            });
        if let Some((element, channels)) = found {
            return Ok(MadeSink {
                element,
                missing: false,
                channels,
            });
        }
    }
    let element = gst::ElementFactory::make("autoaudiosink")
        .build()
        .map_err(|_| OpenError("GStreamer has no audio output (autoaudiosink)".into()))?;
    Ok(MadeSink {
        element,
        missing: device.is_some(),
        channels: 2,
    })
}

/// The elements that place stereo sound on one pair of a device's channels
/// (`pair` 1 is channels 3–4, 2 is 5–6 and so on), silence on the others:
/// stereo in, `channels` out, mapped by a mix matrix. Empty for pair 0 or a
/// pair the device doesn't have; sound then goes to the device as usual.
fn pair_elements(pair: u32, channels: u32) -> Result<Vec<gst::Element>, OpenError> {
    let first = pair as usize * 2;
    let channels = channels as usize;
    if pair == 0 || first + 2 > channels {
        return Ok(Vec::new());
    }
    let caps = |count: usize| {
        gst::Caps::builder("audio/x-raw")
            .field("channels", count as i32)
            .build()
    };
    let stereo = gst::ElementFactory::make("capsfilter")
        .property("caps", caps(2))
        .build()
        .map_err(|_| OpenError("GStreamer has no capsfilter".into()))?;
    // One row per output channel, one column per input channel (left,
    // right): output `first` takes left, `first + 1` takes right.
    let matrix = gst::Array::new((0..channels).map(|out| {
        gst::Array::new((0..2).map(|input| {
            let gain: f32 = if out == first + input { 1.0 } else { 0.0 };
            gain.to_send_value()
        }))
        .to_send_value()
    }));
    let place = gst::ElementFactory::make("audioconvert")
        .property("mix-matrix", matrix)
        .build()
        .map_err(|_| OpenError("GStreamer has no audioconvert".into()))?;
    let wide = gst::ElementFactory::make("capsfilter")
        .property("caps", caps(channels))
        .build()
        .map_err(|_| OpenError("GStreamer has no capsfilter".into()))?;
    Ok(vec![stereo, place, wide])
}

/// The end of an audio chain: converts whatever arrives and plays it to one
/// device. Use [`DeviceSink::element`] as playbin's `audio-sink` or link it
/// after other elements.
pub(crate) struct DeviceSink {
    bin: gst::Bin,
    volume: gst::Element,
    resample: gst::Element,
    /// What follows the resampler: the pair elements, if any, then the
    /// device element.
    tail: Mutex<Vec<gst::Element>>,
    device: Mutex<Option<String>>,
    /// The channel pair asked for (0 is channels 1–2).
    pair: Mutex<u32>,
    missing: Mutex<bool>,
    /// Plays to no device: sound is taken at the right pace and dropped.
    off: Mutex<bool>,
}

/// A sink that takes sound at playing pace and drops it, for an output
/// that is switched off.
fn silent_sink() -> Result<gst::Element, OpenError> {
    gst::ElementFactory::make("fakesink")
        .property("sync", true)
        .build()
        .map_err(|_| OpenError("GStreamer has no fakesink".into()))
}

impl DeviceSink {
    /// An output that is switched off until [`DeviceSink::switch`] turns
    /// it on.
    pub fn new_off() -> Result<Self, OpenError> {
        crate::gst::init()?;
        let sink = Self::with_sink(silent_sink()?, None, false)?;
        *sink.off.lock().unwrap_or_else(|e| e.into_inner()) = true;
        Ok(sink)
    }

    /// Whether this output is switched off.
    pub fn is_off(&self) -> bool {
        *self.off.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Switches the output off: sound to it is dropped.
    pub fn turn_off(&self) -> Result<(), OpenError> {
        if self.is_off() {
            return Ok(());
        }
        *self.off.lock().unwrap_or_else(|e| e.into_inner()) = true;
        *self.device.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.missing.lock().unwrap_or_else(|e| e.into_inner()) = false;
        self.replace_tail(vec![silent_sink()?])
    }

    /// Plays to `device` (an [`AudioDevice::id`]), or the system default
    /// for `None` or a device that isn't there any more.
    pub fn new(device: Option<&str>) -> Result<Self, OpenError> {
        crate::gst::init()?;
        let made = make_sink(device)?;
        Self::with_sink(made.element, device, made.missing)
    }

    fn with_sink(
        sink: gst::Element,
        device: Option<&str>,
        missing: bool,
    ) -> Result<Self, OpenError> {
        let make = |name: &str| {
            gst::ElementFactory::make(name)
                .build()
                .map_err(|_| OpenError(format!("GStreamer has no {name}")))
        };
        let convert = make("audioconvert")?;
        // Our own volume element: playbin's volume can end up on the device
        // element itself (WASAPI's has one), which is then lost when the
        // sound moves to another device.
        let volume = make("volume")?;
        let resample = make("audioresample")?;
        let bin = gst::Bin::new();
        bin.add_many([&convert, &volume, &resample, &sink])
            .and_then(|()| gst::Element::link_many([&convert, &volume, &resample, &sink]))
            .map_err(|_| OpenError("could not build the audio output".into()))?;
        let pad = convert
            .static_pad("sink")
            .ok_or_else(|| OpenError("audioconvert has no sink pad".into()))?;
        let ghost = gst::GhostPad::with_target(&pad)
            .map_err(|_| OpenError("could not build the audio output".into()))?;
        bin.add_pad(&ghost)
            .map_err(|_| OpenError("could not build the audio output".into()))?;
        Ok(Self {
            bin,
            volume,
            resample,
            tail: Mutex::new(vec![sink]),
            device: Mutex::new(device.map(str::to_string)),
            pair: Mutex::new(0),
            missing: Mutex::new(missing),
            off: Mutex::new(false),
        })
    }

    /// Sets the volume (0 to 1, as heard) and mute at once.
    pub fn set_level(&self, volume: f64, muted: bool) {
        self.volume.set_property("volume", linear_gain(volume));
        self.volume.set_property("mute", muted);
    }

    #[cfg(test)]
    pub fn level(&self) -> (f64, bool) {
        (self.volume.property("volume"), self.volume.property("mute"))
    }

    /// The element to put in a pipeline.
    pub fn element(&self) -> gst::Element {
        self.bin.clone().upcast()
    }

    /// Whether the chosen device wasn't found, so sound goes to the
    /// system default instead.
    pub fn device_missing(&self) -> bool {
        *self.missing.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether a bus message came from inside this output, for example the
    /// device element reporting that it can't write any more.
    pub fn owns(&self, source: Option<&gst::Object>) -> bool {
        source.is_some_and(|source| {
            source == self.bin.upcast_ref::<gst::Object>() || source.has_as_ancestor(&self.bin)
        })
    }

    /// The device stopped working (unplugged, turned off): play on the
    /// system default instead. The chosen device is marked missing; when it
    /// is connected again, [`DeviceSink::switch`] moves back to it.
    pub fn fall_back_to_default(&self) -> Result<(), OpenError> {
        let made = make_sink(None)?;
        *self.device.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.missing.lock().unwrap_or_else(|e| e.into_inner()) = true;
        // The default device's channels are unknown: plain stereo there.
        self.replace_tail(vec![made.element])
    }

    /// Moves the sound to `device` without stopping playback. The old
    /// device's clock goes away with it; the owner must answer the
    /// pipeline's clock-lost message by pausing and playing again.
    pub fn switch(&self, device: Option<&str>) -> Result<(), OpenError> {
        self.switch_pair(device, 0)
    }

    /// Like [`DeviceSink::switch`], and puts the sound on one pair of the
    /// device's channels: `pair` 0 is channels 1–2, 1 is 3–4 and so on. A
    /// pair the device doesn't have (or the system default, standing in for
    /// a missing device) plays as plain stereo.
    pub fn switch_pair(&self, device: Option<&str>, pair: u32) -> Result<(), OpenError> {
        if !self.is_off()
            && self
                .device
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_deref()
                == device
            && *self.pair.lock().unwrap_or_else(|e| e.into_inner()) == pair
        {
            return Ok(());
        }
        *self.off.lock().unwrap_or_else(|e| e.into_inner()) = false;
        let made = make_sink(device)?;
        *self.device.lock().unwrap_or_else(|e| e.into_inner()) = device.map(str::to_string);
        *self.missing.lock().unwrap_or_else(|e| e.into_inner()) = made.missing;
        *self.pair.lock().unwrap_or_else(|e| e.into_inner()) = pair;
        let pair = if made.missing { 0 } else { pair };
        let mut tail = pair_elements(pair, made.channels)?;
        tail.push(made.element);
        self.replace_tail(tail)
    }

    /// Replaces everything after the resampler with `new_tail`, linked in
    /// order, without stopping playback.
    fn replace_tail(&self, new_tail: Vec<gst::Element>) -> Result<(), OpenError> {
        let pad = self
            .resample
            .static_pad("src")
            .ok_or_else(|| OpenError("audioresample has no src pad".into()))?;
        let bin = self.bin.clone();
        let resample = self.resample.clone();
        let old_tail = std::mem::replace(
            &mut *self.tail.lock().unwrap_or_else(|e| e.into_inner()),
            new_tail.clone(),
        );
        // Swap when no buffer is passing through, which is at once if the
        // pipeline isn't running.
        let pending = Mutex::new(Some((old_tail, new_tail)));
        pad.add_probe(gst::PadProbeType::IDLE, move |_, _| {
            let Some((old_tail, new_tail)) =
                pending.lock().unwrap_or_else(|e| e.into_inner()).take()
            else {
                return gst::PadProbeReturn::Remove;
            };
            if let Some(first) = old_tail.first() {
                resample.unlink(first);
            }
            // Leaving PAUSED posts clock-lost if the pipeline used this
            // device's clock; the owner restarts the clock on that message.
            for element in &old_tail {
                let _ = element.set_state(gst::State::Null);
                let _ = bin.remove(element);
            }
            let mut chain = vec![resample.clone()];
            chain.extend(new_tail.iter().cloned());
            if bin.add_many(&new_tail).is_ok() && gst::Element::link_many(&chain).is_ok() {
                for element in new_tail.iter().rev() {
                    let _ = element.sync_state_with_parent();
                }
            }
            gst::PadProbeReturn::Remove
        });
        Ok(())
    }

    #[cfg(test)]
    pub fn for_test(sink: gst::Element) -> Result<Self, OpenError> {
        Self::with_sink(sink, Some("test-a"), false)
    }

    #[cfg(test)]
    pub fn switch_to_test_sink(&self, sink: gst::Element) -> Result<(), OpenError> {
        *self.device.lock().unwrap_or_else(|e| e.into_inner()) = Some("test-b".into());
        self.replace_tail(vec![sink])
    }

    /// Moves to a test sink that takes `channels` channels, on `pair`.
    #[cfg(test)]
    pub fn switch_to_test_device(
        &self,
        sink: gst::Element,
        channels: u32,
        pair: u32,
    ) -> Result<(), OpenError> {
        *self.device.lock().unwrap_or_else(|e| e.into_inner()) = Some("test-wide".into());
        *self.pair.lock().unwrap_or_else(|e| e.into_inner()) = pair;
        let mut tail = pair_elements(pair, channels)?;
        tail.push(sink);
        self.replace_tail(tail)
    }
}

/// The most a fader gives: +10 dB, as heard (its cube is the gain).
pub const MAX_VOLUME: f64 = 1.467_799_267_622_069_5;

/// Turns the operator's volume (0 to 1 for 0 dB, as heard) into GStreamer's linear
/// gain. Loudness is roughly the cube root of gain, the same curve mpv's
/// volume uses, so both engines sound alike at the same setting.
pub(crate) fn linear_gain(volume: f64) -> f64 {
    volume.clamp(0.0, MAX_VOLUME).powi(3)
}

/// Restarts the pipeline's clock after the device that gave it went away.
/// Only a playing pipeline needs it; a paused one picks a clock when it
/// plays again.
pub(crate) fn restart_clock(pipeline: &gst::Element) {
    let (_, current, pending) = pipeline.state(gst::ClockTime::ZERO);
    if current == gst::State::Playing || pending == gst::State::Playing {
        let _ = pipeline.set_state(gst::State::Paused);
        let _ = pipeline.set_state(gst::State::Playing);
    }
}

/// Plays sound that arrives as raw samples, such as a web page's sound
/// from Chromium, to the chosen device.
#[cfg(all(feature = "web", not(target_os = "macos")))]
pub(crate) struct PacketPlayer {
    pipeline: gst::Pipeline,
    src: gstreamer_app::AppSrc,
    sink: std::sync::Arc<DeviceSink>,
    channels: usize,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    bus_thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(all(feature = "web", not(target_os = "macos")))]
impl PacketPlayer {
    /// Starts a stream of `channels` channels at `rate` samples a second.
    pub fn start(
        rate: u32,
        channels: usize,
        output: &crate::AudioOutput,
    ) -> Result<Self, OpenError> {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };

        crate::gst::init()?;
        if rate == 0 || channels == 0 {
            return Err(OpenError(format!(
                "unusable sound format ({rate} Hz, {channels} channels)"
            )));
        }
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
        let src = gstreamer_app::AppSrc::builder()
            .caps(&caps)
            .is_live(true)
            .do_timestamp(true)
            .format(gst::Format::Time)
            .build();
        let sink = Arc::new(DeviceSink::new(output.device.as_deref())?);
        sink.set_level(output.volume, output.muted);
        let pipeline = gst::Pipeline::with_name("lucerna-page-sound");
        let out = sink.element();
        pipeline
            .add_many([src.upcast_ref(), &out])
            .and_then(|()| gst::Element::link_many([src.upcast_ref(), &out]))
            .map_err(|_| OpenError("could not build the page sound chain".into()))?;

        let stop = Arc::new(AtomicBool::new(false));
        let bus = pipeline
            .bus()
            .ok_or_else(|| OpenError("GStreamer pipeline has no bus".into()))?;
        let weak = pipeline.downgrade();
        let thread_stop = stop.clone();
        let thread_sink = sink.clone();
        let bus_thread = std::thread::Builder::new()
            .name("page-sound-bus".into())
            .spawn(move || {
                while !thread_stop.load(Ordering::SeqCst) {
                    let Some(message) = bus.timed_pop(gst::ClockTime::from_mseconds(250)) else {
                        continue;
                    };
                    let Some(pipeline) = weak.upgrade() else {
                        break;
                    };
                    match message.view() {
                        gst::MessageView::ClockLost(_) => restart_clock(pipeline.upcast_ref()),
                        // The device went away: carry on with the system
                        // default. A live stream just starts again.
                        gst::MessageView::Error(_)
                            if thread_sink.owns(message.src())
                                && thread_sink.fall_back_to_default().is_ok() =>
                        {
                            let _ = pipeline.set_state(gst::State::Null);
                            let _ = pipeline.set_state(gst::State::Playing);
                        }
                        _ => {}
                    }
                }
            })
            .map_err(|error| OpenError(format!("could not start a thread: {error}")))?;

        pipeline
            .set_state(gst::State::Playing)
            .map_err(|_| OpenError("could not play the page's sound".into()))?;
        Ok(Self {
            pipeline,
            src,
            sink,
            channels,
            stop,
            bus_thread: Some(bus_thread),
        })
    }

    /// How many channels each packet must have.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Plays one packet: one slice of samples per channel, all the same
    /// length.
    pub fn push(&self, planes: &[&[f32]]) {
        if planes.len() != self.channels {
            return;
        }
        let frames = planes.iter().map(|p| p.len()).min().unwrap_or(0);
        if frames == 0 {
            return;
        }
        // Chromium gives one slice per channel; GStreamer wants them
        // interleaved (left, right, left, right, ...).
        let mut bytes = Vec::with_capacity(frames * self.channels * 4);
        for frame in 0..frames {
            for plane in planes {
                bytes.extend_from_slice(&plane[frame].to_ne_bytes());
            }
        }
        let _ = self.src.push_buffer(gst::Buffer::from_mut_slice(bytes));
    }

    /// Applies a new device, volume or mute.
    pub fn set_output(&self, output: &crate::AudioOutput) -> Result<(), OpenError> {
        self.sink.set_level(output.volume, output.muted);
        self.sink.switch(output.device.as_deref())
    }
}

#[cfg(all(feature = "web", not(target_os = "macos")))]
impl Drop for PacketPlayer {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = self.pipeline.set_state(gst::State::Null);
        if let Some(thread) = self.bus_thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// Loudness of each channel in the samples an 8-channel sink got.
    fn channel_energy(sink: &gstreamer_app::AppSink) -> Vec<f32> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut energy = vec![0.0f32; 8];
        let mut samples = 0;
        while samples < 4_800 {
            assert!(Instant::now() < deadline, "no sound on the wide device");
            let Some(sample) = sink.try_pull_sample(gst::ClockTime::from_mseconds(500)) else {
                continue;
            };
            let caps = sample.caps().expect("caps");
            let channels = caps
                .structure(0)
                .and_then(|s| s.get::<i32>("channels").ok());
            assert_eq!(channels, Some(8), "the device gets all its channels");
            let buffer = sample.buffer().expect("buffer");
            let map = buffer.map_readable().expect("readable");
            for frame in map.as_chunks::<32>().0 {
                for (channel, bytes) in frame.as_chunks::<4>().0.iter().enumerate() {
                    let value = f32::from_ne_bytes(*bytes);
                    energy[channel] += value.abs();
                }
                samples += 1;
            }
        }
        energy
    }

    /// Stereo sound moved, while playing, onto channels 3–4 of a device
    /// with eight outputs plays there and nowhere else.
    #[test]
    fn stereo_goes_to_the_chosen_channel_pair() {
        crate::gst::init().expect("GStreamer starts");
        let pipeline = gst::Pipeline::new();
        let source = gst::ElementFactory::make("audiotestsrc")
            .property("is-live", true)
            .build()
            .expect("audiotestsrc");
        let stereo = gst::ElementFactory::make("capsfilter")
            .property(
                "caps",
                gst::Caps::builder("audio/x-raw")
                    .field("channels", 2)
                    .field("rate", 48_000)
                    .build(),
            )
            .build()
            .expect("capsfilter");
        let first = gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build()
            .expect("fakesink");
        let output = DeviceSink::for_test(first).expect("output");
        let out = output.element();
        pipeline.add_many([&source, &stereo, &out]).expect("add");
        gst::Element::link_many([&source, &stereo, &out]).expect("link");
        pipeline.set_state(gst::State::Playing).expect("plays");
        std::thread::sleep(Duration::from_millis(200));

        let wide = gstreamer_app::AppSink::builder()
            .caps(
                &gst::Caps::builder("audio/x-raw")
                    .field(
                        "format",
                        if cfg!(target_endian = "little") {
                            "F32LE"
                        } else {
                            "F32BE"
                        },
                    )
                    .field("layout", "interleaved")
                    .field("channels", 8)
                    // 7.1, as a Windows device lists its channels.
                    .field("channel-mask", gst::Bitmask::new(0x63f))
                    .build(),
            )
            .sync(false)
            .build();
        output
            .switch_to_test_device(wide.clone().upcast(), 8, 1)
            .expect("moves to the wide device");
        let energy = channel_energy(&wide);
        let _ = pipeline.set_state(gst::State::Null);

        for (channel, level) in energy.iter().enumerate() {
            if channel == 2 || channel == 3 {
                assert!(*level > 100.0, "channel {} silent: {energy:?}", channel + 1);
            } else {
                assert!(
                    *level < 0.001,
                    "channel {} not silent: {energy:?}",
                    channel + 1
                );
            }
        }
    }

    /// Pair 0, and a pair the device doesn't have, add nothing.
    #[test]
    fn pair_elements_only_for_a_real_pair() {
        crate::gst::init().expect("GStreamer starts");
        assert!(pair_elements(0, 8).expect("ok").is_empty());
        assert!(pair_elements(1, 2).expect("ok").is_empty());
        assert!(pair_elements(4, 8).expect("ok").is_empty());
        assert_eq!(pair_elements(3, 8).expect("ok").len(), 3);
    }
}
