//! Sound from the computer's audio inputs, for what listens to it: the
//! timecode and the captions.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;

use crate::{AudioDevice, OpenError};

/// How long to wait before an input is tried again.
const AGAIN: Duration = Duration::from_secs(5);

/// The computer's audio inputs. Asking takes a moment: call it off the UI
/// thread.
pub fn sound_inputs() -> Result<Vec<AudioDevice>, OpenError> {
    let inputs = devices()?;
    Ok(inputs.iter().map(crate::audio::describe).collect())
}

fn devices() -> Result<Vec<gst::Device>, OpenError> {
    crate::gst::init()?;
    let mut devices = crate::gst::devices("Audio/Source")
        .ok_or_else(|| OpenError("could not list the audio inputs".into()))?;
    // What the computer plays itself is listed too on some systems.
    devices.retain(|d| {
        let plays = |p: gst::Structure| {
            p.get::<bool>("wasapi2.device.loopback").unwrap_or(false)
                || p.get::<String>("device.class")
                    .is_ok_and(|c| c == "monitor")
        };
        !d.device_class().contains("Monitor") && !d.properties().is_some_and(plays)
    });
    Ok(devices)
}

/// What an input gives.
pub(crate) enum Input<'a> {
    /// A stretch of sound, that ended just now.
    Sound(&'a gst::Sample),
    /// Why nothing can be heard, or that it can be again.
    Problem(Option<String>),
}

/// Listens to an audio input until it is dropped.
pub(crate) struct Listener {
    over: Arc<AtomicBool>,
}

impl Listener {
    /// Listens to the input with this id, and looks for it again while it
    /// isn't there. The sound is 32-bit floating point with interleaved
    /// channels, and otherwise as the input has it, or as `caps` say.
    pub(crate) fn start(
        input: String,
        caps: fn() -> gst::Caps,
        tell: impl Fn(Input) + Send + Sync + 'static,
    ) -> Self {
        let find = move || {
            devices()?
                .iter()
                .find(|d| crate::audio::device_id(d) == input)
                .ok_or_else(|| OpenError("This input isn\u{2019}t connected".into()))?
                .create_element(None)
                .map_err(|e| OpenError(e.to_string()))
        };
        Self::listen(find, caps, tell)
    }

    pub(crate) fn listen(
        source: impl Fn() -> Result<gst::Element, OpenError> + Send + 'static,
        caps: fn() -> gst::Caps,
        tell: impl Fn(Input) + Send + Sync + 'static,
    ) -> Self {
        let over = Arc::new(AtomicBool::new(false));
        let (ends, tell) = (over.clone(), Arc::new(tell));
        std::thread::spawn(move || {
            let ended = || ends.load(Ordering::Relaxed);
            while !ended() {
                let problem = source()
                    .and_then(|source| run(source, &caps(), tell.clone(), &ended))
                    .err();
                if ended() {
                    return;
                }
                if let Some(OpenError(problem)) = problem {
                    tell(Input::Problem(Some(problem)));
                }
                let again = Instant::now() + AGAIN;
                while !ended() && Instant::now() < again {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
        Self { over }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
    }
}

/// Sound as a timecode wants it: every channel, at the input's own rate.
pub(crate) fn any_sound() -> gst::Caps {
    gst::Caps::builder("audio/x-raw")
        .field("format", "F32LE")
        .field("layout", "interleaved")
        .build()
}

/// Listens until `ended`, or until the input fails.
fn run(
    source: gst::Element,
    caps: &gst::Caps,
    tell: Arc<impl Fn(Input) + Send + Sync + 'static>,
    ended: &impl Fn() -> bool,
) -> Result<(), OpenError> {
    let wrong = |e: gst::glib::BoolError| OpenError(e.to_string());
    // Small steps: a code is only as fresh as the sound it came with.
    if source.has_property_with_type("latency-time", i64::static_type()) {
        source.set_property("latency-time", 10_000i64);
    }
    let pipeline = gst::Pipeline::new();
    let convert = gst::ElementFactory::make("audioconvert")
        .build()
        .map_err(wrong)?;
    let resample = gst::ElementFactory::make("audioresample")
        .build()
        .map_err(wrong)?;
    let sink = gst_app::AppSink::builder().caps(caps).sync(false).build();
    let works = AtomicBool::new(false);
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                if !works.swap(true, Ordering::Relaxed) {
                    tell(Input::Problem(None));
                }
                tell(Input::Sound(&sample));
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    let sink = sink.upcast::<gst::Element>();
    pipeline
        .add_many([&source, &convert, &resample, &sink])
        .map_err(wrong)?;
    gst::Element::link_many([&source, &convert, &resample, &sink]).map_err(wrong)?;
    let bus = pipeline
        .bus()
        .ok_or_else(|| OpenError("the input has no bus".into()))?;
    let failed = |said: &gst::Message| match said.view() {
        gst::MessageView::Error(e) => OpenError(e.error().to_string()),
        _ => OpenError("The input stopped".into()),
    };
    let kinds = [gst::MessageType::Error, gst::MessageType::Eos];
    let mut result = Ok(());
    if pipeline.set_state(gst::State::Playing).is_err() {
        let said = bus.timed_pop_filtered(gst::ClockTime::ZERO, &kinds);
        result = Err(
            said.map_or(OpenError("The input can\u{2019}t be opened".into()), |m| {
                failed(&m)
            }),
        );
    }
    while result.is_ok() && !ended() {
        if let Some(said) = bus.timed_pop_filtered(gst::ClockTime::from_mseconds(100), &kinds) {
            result = Err(failed(&said));
        }
    }
    let _ = pipeline.set_state(gst::State::Null);
    result
}
