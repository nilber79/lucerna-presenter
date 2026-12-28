//! Listens for LTC, a timecode that comes as sound, on an audio input.

use std::{
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use gstreamer as gst;
use lucerna_core::{Timecode, timecode::LtcReader};

use crate::sound_in::{Input, Listener, any_sound};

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
    _listener: Listener,
}

impl TimecodeListener {
    /// Listens to the input with this id, and looks for it again while it
    /// isn't there.
    pub fn start(input: String, tell: impl Fn(Heard) + Send + Sync + 'static) -> Self {
        Self {
            _listener: Listener::start(input, any_sound, hears(tell)),
        }
    }
}

/// Tells the codes there are in the sound.
fn hears(tell: impl Fn(Heard) + Send + Sync + 'static) -> impl Fn(Input) + Send + Sync + 'static {
    let readers: Mutex<Vec<LtcReader>> = Mutex::new(Vec::new());
    move |input| match input {
        Input::Problem(problem) => tell(Heard::Problem(problem)),
        Input::Sound(sample) => {
            let now = Instant::now();
            let mut readers = readers.lock().unwrap_or_else(PoisonError::into_inner);
            for (code, ago) in read(sample, &mut readers) {
                let at = now.checked_sub(ago).unwrap_or(now);
                tell(Heard::Code(code, at));
            }
        }
    }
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
    use gstreamer::prelude::*;
    use gstreamer_app as gst_app;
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
        let listener = Listener::listen(
            source,
            any_sound,
            hears(move |heard| {
                let _ = tell.send(heard);
            }),
        );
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
