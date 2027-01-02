//! The metronome's click: made here, beat by beat, and played into its own
//! strip of the mixer.

use std::{
    f32::consts::TAU,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

use crate::{
    OpenError,
    mixer::{Mixer, MixerInput, SourceKind, Trim},
};

/// Samples a second.
const RATE: u32 = 48_000;

/// How often the next bit of sound is made.
const STEP: Duration = Duration::from_millis(10);

/// How long one click is, in samples: 40 ms.
const LENGTH: usize = RATE as usize / 25;

/// What the metronome clicks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Beat {
    /// Beats a minute.
    pub tempo: u32,
    /// Beats in a bar.
    pub bar: u32,
    /// Whether the first beat of a bar sounds higher.
    pub accent: bool,
    /// Clicks in a beat: 1 is only the beat, 2 is eighths and so on.
    pub split: u32,
}

/// How a click sounds.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Tone {
    First,
    Beat,
    Between,
}

impl Tone {
    /// Its pitch in hertz and how loud it is.
    fn sound(self) -> (f32, f32) {
        match self {
            Tone::First => (1760.0, 0.8),
            Tone::Beat => (1175.0, 0.6),
            Tone::Between => (880.0, 0.25),
        }
    }
}

/// Makes the clicks, sample by sample, so that they are evenly apart
/// however the sound is cut into packets.
struct Clicker {
    /// How far it is to the next click, from 0 to 1.
    phase: f64,
    /// The beat in the bar, from 0.
    beat: u32,
    /// The click in the beat, from 0.
    part: u32,
    /// The click that sounds, and its next sample.
    sounding: Option<(Tone, usize)>,
}

impl Clicker {
    /// The first sample is the first beat.
    fn new() -> Self {
        Self {
            phase: 1.0,
            beat: u32::MAX,
            part: u32::MAX - 1,
            sounding: None,
        }
    }

    fn fill(&mut self, out: &mut [f32], what: Beat) {
        let split = what.split.max(1);
        let step = f64::from(what.tempo * split) / 60.0 / f64::from(RATE);
        for sample in out {
            if self.phase >= 1.0 {
                self.phase -= 1.0;
                self.part = self.part.saturating_add(1);
                if self.part >= split {
                    self.part = 0;
                    self.beat = self.beat.wrapping_add(1);
                    if self.beat >= what.bar.max(1) {
                        self.beat = 0;
                    }
                }
                let tone = match (self.part, self.beat) {
                    (0, 0) if what.accent => Tone::First,
                    (0, _) => Tone::Beat,
                    _ => Tone::Between,
                };
                self.sounding = Some((tone, 0));
            }
            self.phase += step;
            *sample = match &mut self.sounding {
                Some((tone, at)) if *at < LENGTH => {
                    let (pitch, loud) = tone.sound();
                    let time = *at as f32 / RATE as f32;
                    *at += 1;
                    (TAU * pitch * time).sin() * loud * (-time * 120.0).exp()
                }
                _ => 0.0,
            };
        }
    }
}

/// A metronome that clicks. Dropping it stops it.
pub struct Click {
    beat: Arc<Mutex<Beat>>,
    now: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Click {
    /// Starts clicking into the metronome's strip of `mixer`.
    pub fn start(mixer: &Mixer, beat: Beat) -> Result<Self, OpenError> {
        let input = mixer.connect(SourceKind::Click, RATE, 1, &Trim::new(0))?;
        let beat = Arc::new(Mutex::new(beat));
        let now = Arc::new(AtomicU32::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::Builder::new()
            .name("metronome".into())
            .spawn({
                let (beat, now, stop) = (beat.clone(), now.clone(), stop.clone());
                move || run(&input, &beat, &now, &stop)
            })
            .map_err(|e| OpenError(format!("could not start the metronome ({e})")))?;
        Ok(Self {
            beat,
            now,
            stop,
            thread: Some(thread),
        })
    }

    /// Changes the tempo and the rest from the next click on.
    pub fn set(&self, beat: Beat) {
        *self.beat.lock().unwrap_or_else(|e| e.into_inner()) = beat;
    }

    /// The beat in the bar that sounds, from 0.
    pub fn now(&self) -> u32 {
        self.now.load(Ordering::Relaxed)
    }
}

impl Drop for Click {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Gives the mixer as much sound as its clock has gone on.
fn run(input: &MixerInput, beat: &Mutex<Beat>, now: &AtomicU32, stop: &AtomicBool) {
    let mut clicker = Clicker::new();
    let mut made: Option<u64> = None;
    let mut packet = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(STEP);
        let Some(time) = input.running_time() else {
            continue;
        };
        let due = (time.as_nanos() * u128::from(RATE) / 1_000_000_000) as u64;
        let before = *made.get_or_insert(due);
        made = Some(due);
        // The mixer started again, or the computer slept: go on from here.
        if due < before || due - before > u64::from(RATE) / 2 {
            continue;
        }
        packet.clear();
        packet.resize((due - before) as usize, 0.0);
        let what = *beat.lock().unwrap_or_else(|e| e.into_inner());
        clicker.fill(&mut packet, what);
        now.store(clicker.beat, Ordering::Relaxed);
        input.push_planar(&[&packet]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOUR: Beat = Beat {
        tempo: 120,
        bar: 4,
        accent: true,
        split: 1,
    };

    /// Where clicks start, and how, when the sound is cut into `packet`s.
    fn clicks(what: Beat, seconds: usize, packet: usize) -> Vec<(usize, Tone)> {
        let mut clicker = Clicker::new();
        let mut found = Vec::new();
        let mut at = 0;
        while at < seconds * RATE as usize {
            let mut out = vec![0.0; packet];
            clicker.fill(&mut out, what);
            at += packet;
            if let Some((tone, sample)) = clicker.sounding
                && sample <= packet
            {
                found.push((at - sample, tone));
            }
        }
        found
    }

    #[test]
    fn beats_are_evenly_apart_and_the_first_is_accented() {
        let found = clicks(FOUR, 4, 480);
        let tones: Vec<Tone> = found.iter().map(|c| c.1).collect();
        assert_eq!(found[0].0, 0);
        assert_eq!(
            &tones[..5],
            &[Tone::First, Tone::Beat, Tone::Beat, Tone::Beat, Tone::First]
        );
        for pair in found.windows(2) {
            let apart = pair[1].0 - pair[0].0;
            assert!((23_999..=24_001).contains(&apart), "{apart}");
        }
    }

    #[test]
    fn eighths_click_between_the_beats() {
        let found = clicks(
            Beat {
                split: 2,
                bar: 3,
                ..FOUR
            },
            2,
            480,
        );
        let tones: Vec<Tone> = found.iter().map(|c| c.1).take(7).collect();
        assert_eq!(
            tones,
            [
                Tone::First,
                Tone::Between,
                Tone::Beat,
                Tone::Between,
                Tone::Beat,
                Tone::Between,
                Tone::First
            ]
        );
        assert_eq!(found[1].0 / 100, 120);
    }

    #[test]
    fn a_click_is_heard_and_then_silent() {
        let mut out = vec![0.0; 20_000];
        Clicker::new().fill(&mut out, FOUR);
        assert!(out[..500].iter().any(|s| s.abs() > 0.5));
        assert!(out[LENGTH..].iter().all(|s| *s == 0.0));
    }

    #[test]
    fn the_strip_gets_the_click_and_main_only_when_sent() {
        let quiet = crate::AudioOutput {
            volume: 0.0,
            ..Default::default()
        };
        // Without a sound device the mixer may not start; then there is
        // nothing to hear either.
        let Ok(mixer) = Mixer::start(&quiet) else {
            return;
        };
        mixer.set_send(SourceKind::Click, 0, false);
        let click = Click::start(&mixer, FOUR).expect("starts");
        let strip = crate::Meter::Strip(SourceKind::Click);
        let heard = |meter| {
            (0..40).any(|_| {
                std::thread::sleep(Duration::from_millis(50));
                mixer.peak(meter).is_some_and(|peak| peak > -20.0)
            })
        };
        // A busy computer can take a while to get going.
        let mut runs = heard(strip);
        for _ in 0..5 {
            if runs {
                break;
            }
            // As above: a mixer that doesn't run has no levels at all.
            if mixer.peak(crate::Meter::Mix(0)).is_none() {
                return;
            }
            runs = heard(strip);
        }
        assert!(runs, "the strip never got the click");
        assert!(!heard(crate::Meter::Mix(0)));
        mixer.set_send(SourceKind::Click, 0, true);
        assert!(heard(crate::Meter::Mix(0)));
        drop(click);
    }
}
