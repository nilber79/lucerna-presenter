//! Listens for LTC, a timecode that comes as sound, on an audio input.

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use lucerna_core::{Timecode, timecode::LtcReader};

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

/// What came of listening.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// This picture ended at this moment.
    Code(Timecode, Instant),
    /// Why nothing can be heard, or that it can be again.
    Problem(Option<String>),
}

/// Listens to an audio input, on all its channels, until it is dropped.
pub struct TimecodeListener {
    over: Arc<AtomicBool>,
}

impl TimecodeListener {
    /// Listens to the input with this id, and looks for it again while it
    /// isn't there.
    pub fn start(input: String, tell: impl Fn(Heard) + Send + Sync + 'static) -> Self {
        let find = move || {
            devices()?
                .iter()
                .find(|d| crate::audio::device_id(d) == input)
                .ok_or_else(|| OpenError("This input isn\u{2019}t connected".into()))?
                .create_element(None)
                .map_err(|e| OpenError(e.to_string()))
        };
        Self::listen(find, tell)
    }

    fn listen(
        source: impl Fn() -> Result<gst::Element, OpenError> + Send + 'static,
        tell: impl Fn(Heard) + Send + Sync + 'static,
    ) -> Self {
        let over = Arc::new(AtomicBool::new(false));
        let (ends, tell) = (over.clone(), Arc::new(tell));
        std::thread::spawn(move || {
            let ended = || ends.load(Ordering::Relaxed);
            while !ended() {
                let problem = source()
                    .and_then(|source| run(source, tell.clone(), &ended))
                    .err();
                if ended() {
                    return;
                }
                if let Some(OpenError(problem)) = problem {
                    tell(Heard::Problem(Some(problem)));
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

impl Drop for TimecodeListener {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
    }
}

/// Listens until `ended`, or until the input fails.
fn run(
    source: gst::Element,
    tell: Arc<impl Fn(Heard) + Send + Sync + 'static>,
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
    let caps = gst::Caps::builder("audio/x-raw")
        .field("format", "F32LE")
        .field("layout", "interleaved")
        .build();
    let sink = gst_app::AppSink::builder().caps(&caps).sync(false).build();
    let readers: Mutex<Vec<LtcReader>> = Mutex::new(Vec::new());
    let works = AtomicBool::new(false);
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let now = Instant::now();
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                if !works.swap(true, Ordering::Relaxed) {
                    tell(Heard::Problem(None));
                }
                let mut readers = readers.lock().unwrap_or_else(PoisonError::into_inner);
                for (code, ago) in read(&sample, &mut readers) {
                    let at = now.checked_sub(ago).unwrap_or(now);
                    tell(Heard::Code(code, at));
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    let sink = sink.upcast::<gst::Element>();
    pipeline
        .add_many([&source, &convert, &sink])
        .map_err(wrong)?;
    gst::Element::link_many([&source, &convert, &sink]).map_err(wrong)?;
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

/// The codes in a stretch of sound, with how long before its end each was.
/// Every channel has a reader; the first that finds one counts.
fn read(sample: &gst::Sample, readers: &mut Vec<LtcReader>) -> Vec<(Timecode, Duration)> {
    let format = sample.caps().and_then(|c| c.structure(0));
    let number = |name| format.and_then(|f| f.get::<i32>(name).ok()).unwrap_or(0) as u32;
    let (rate, channels) = (number("rate"), number("channels") as usize);
    let Some(map) = sample.buffer().and_then(|b| b.map_readable().ok()) else {
        return Vec::new();
    };
    if rate == 0 || channels == 0 {
        return Vec::new();
    }
    if readers.len() != channels {
        *readers = vec![LtcReader::new(rate); channels];
    }
    let samples = map.as_chunks::<4>().0;
    let length = samples.len() / channels;
    let mut found = Vec::new();
    for (channel, reader) in readers.iter_mut().enumerate() {
        let own = samples.iter().skip(channel).step_by(channels);
        let codes = own.enumerate().filter_map(|(i, bytes)| {
            let code = reader.read(f32::from_le_bytes(*bytes))?;
            let ago = (length - i) as f64 / f64::from(rate);
            Some((code, Duration::from_secs_f64(ago)))
        });
        let codes: Vec<_> = codes.collect();
        if found.is_empty() {
            found = codes;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use lucerna_core::timecode::ltc_sound;
    use std::sync::mpsc;

    /// A live input with code on its second channel only.
    #[test]
    fn a_code_is_heard_on_any_channel() {
        crate::gst::init().expect("GStreamer starts");
        let from = Timecode::at(3_600_000, 25);
        let sound = ltc_sound(from, 50, 48_000, 0.4);
        let source = move || {
            let caps = gst::Caps::builder("audio/x-raw")
                .field("format", "S16LE")
                .field("layout", "interleaved")
                .field("rate", 48_000)
                .field("channels", 2)
                .build();
            let source = gst_app::AppSrc::builder()
                .caps(&caps)
                .format(gst::Format::Time)
                .is_live(true)
                .do_timestamp(true)
                .build();
            for part in sound.chunks(480) {
                let both = part.iter().flat_map(|s| {
                    let s = (s * 32_000.0) as i16;
                    [[0, 0], s.to_le_bytes()].concat()
                });
                let _ = source.push_buffer(gst::Buffer::from_slice(both.collect::<Vec<u8>>()));
            }
            Ok(source.upcast())
        };
        let (tell, told) = mpsc::channel();
        let listener = TimecodeListener::listen(source, move |heard| {
            let _ = tell.send(heard);
        });
        let next = || told.recv_timeout(Duration::from_secs(10)).expect("heard");
        assert_eq!(next(), Heard::Problem(None));
        let codes: Vec<u32> = (0..40)
            .map(|_| match next() {
                Heard::Code(code, _) => code.ms(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert!(codes[0] <= 3_600_120, "{}", codes[0]);
        assert!(codes.windows(2).all(|c| c[1] == c[0] + 40), "{codes:?}");
        drop(listener);
    }

    #[test]
    fn an_input_that_is_not_there_is_a_problem() {
        let (tell, told) = mpsc::channel();
        let _listener = TimecodeListener::start("no such input".into(), move |heard| {
            let _ = tell.send(heard);
        });
        let first = told.recv_timeout(Duration::from_secs(10)).expect("told");
        assert!(matches!(first, Heard::Problem(Some(_))), "{first:?}");
    }
}
