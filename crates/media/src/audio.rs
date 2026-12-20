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
    }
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

/// Makes the sink element for `device`: the chosen device if it is still
/// there, otherwise the system default. The flag says whether the chosen
/// device was missing.
fn make_sink(device: Option<&str>) -> Result<(gst::Element, bool), OpenError> {
    if let Some(id) = device {
        let found = monitor()?
            .into_iter()
            .find(|candidate| device_id(candidate) == id)
            .and_then(|candidate| candidate.create_element(None).ok());
        if let Some(sink) = found {
            return Ok((sink, false));
        }
    }
    let sink = gst::ElementFactory::make("autoaudiosink")
        .build()
        .map_err(|_| OpenError("GStreamer has no audio output (autoaudiosink)".into()))?;
    Ok((sink, device.is_some()))
}

/// The end of an audio chain: converts whatever arrives and plays it to one
/// device. Use [`DeviceSink::element`] as playbin's `audio-sink` or link it
/// after other elements.
pub(crate) struct DeviceSink {
    bin: gst::Bin,
    volume: gst::Element,
    resample: gst::Element,
    sink: Mutex<gst::Element>,
    device: Mutex<Option<String>>,
    missing: Mutex<bool>,
}

impl DeviceSink {
    /// Plays to `device` (an [`AudioDevice::id`]), or the system default
    /// for `None` or a device that isn't there any more.
    pub fn new(device: Option<&str>) -> Result<Self, OpenError> {
        let (sink, missing) = make_sink(device)?;
        Self::with_sink(sink, device, missing)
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
        let bin = gst::Bin::with_name("lucerna-audio-out");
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
            sink: Mutex::new(sink),
            device: Mutex::new(device.map(str::to_string)),
            missing: Mutex::new(missing),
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
        let (sink, _) = make_sink(None)?;
        *self.device.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.missing.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.replace_sink(sink)
    }

    /// Moves the sound to `device` without stopping playback. The old
    /// device's clock goes away with it; the owner must answer the
    /// pipeline's clock-lost message by pausing and playing again.
    pub fn switch(&self, device: Option<&str>) -> Result<(), OpenError> {
        if self
            .device
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_deref()
            == device
        {
            return Ok(());
        }
        let (new_sink, missing) = make_sink(device)?;
        *self.device.lock().unwrap_or_else(|e| e.into_inner()) = device.map(str::to_string);
        *self.missing.lock().unwrap_or_else(|e| e.into_inner()) = missing;
        self.replace_sink(new_sink)
    }

    fn replace_sink(&self, new_sink: gst::Element) -> Result<(), OpenError> {
        let pad = self
            .resample
            .static_pad("src")
            .ok_or_else(|| OpenError("audioresample has no src pad".into()))?;
        let bin = self.bin.clone();
        let resample = self.resample.clone();
        let old_sink = self.sink.lock().unwrap_or_else(|e| e.into_inner()).clone();
        *self.sink.lock().unwrap_or_else(|e| e.into_inner()) = new_sink.clone();
        // Swap when no buffer is passing through, which is at once if the
        // pipeline isn't running.
        let pending = Mutex::new(Some((old_sink, new_sink)));
        pad.add_probe(gst::PadProbeType::IDLE, move |_, _| {
            let Some((old_sink, new_sink)) =
                pending.lock().unwrap_or_else(|e| e.into_inner()).take()
            else {
                return gst::PadProbeReturn::Remove;
            };
            resample.unlink(&old_sink);
            // Leaving PAUSED posts clock-lost if the pipeline used this
            // device's clock; the owner restarts the clock on that message.
            let _ = old_sink.set_state(gst::State::Null);
            let _ = bin.remove(&old_sink);
            if bin.add(&new_sink).is_ok() && resample.link(&new_sink).is_ok() {
                let _ = new_sink.sync_state_with_parent();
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
        self.replace_sink(sink)
    }
}

/// Turns the operator's volume (0 to 1, as heard) into GStreamer's linear
/// gain. Loudness is roughly the cube root of gain, the same curve mpv's
/// volume uses, so both engines sound alike at the same setting.
pub(crate) fn linear_gain(volume: f64) -> f64 {
    volume.clamp(0.0, 1.0).powi(3)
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
