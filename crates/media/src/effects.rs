//! The mixer's equalizer, compressor and limiter: arithmetic on samples,
//! without any part of GStreamer, so they sound the same on every system.
//!
//! Changes glide to their new values, so turning a knob or switching
//! something on never clicks. "Off" is a value like any other: an equalizer
//! that changes nothing, a compressor that never turns down.

use std::{
    f64::consts::TAU,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
};

use lucerna_core::effects::{Band, Compressor, Effects, Equalizer};

/// The mixer's samples in a second.
const RATE: f64 = 48_000.0;

/// Values glide in steps of this many samples, a bit more than a
/// thousandth of a second.
const BLOCK: usize = 64;

/// How much of the way to a new value goes in one step: most of it within
/// 20 thousandths of a second.
const GLIDE: f64 = 0.12;

/// Where the low cut waits while it is off. Nobody hears anything there.
const NO_LOW_CUT: f64 = 5.0;

/// The bend of the compressor, in dB: it starts softly.
const KNEE: f64 = 6.0;

/// How fast the limiter lets go, in ms.
const LIMITER_RELEASE: f64 = 120.0;

/// How fast a compressor that was switched off lets go, in ms.
const OFF_RELEASE: f32 = 50.0;

/// Two filters of these sharpnesses together cut 24 dB per octave without
/// a bump.
const LOW_CUT: [f64; 2] = [0.541_196_1, 1.306_563];

/// A filter's numbers (from Robert Bristow-Johnson's "Audio EQ Cookbook").
#[derive(Clone, Copy, Debug)]
struct Filter {
    b: [f64; 3],
    a: [f64; 2],
}

/// What a filter does to the sound.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    LowCut,
    LowShelf,
    Bell,
    HighShelf,
}

/// The shapes of an equalizer's bands.
const BANDS: [Shape; 4] = [Shape::LowShelf, Shape::Bell, Shape::Bell, Shape::HighShelf];

impl Filter {
    fn new(shape: Shape, frequency: f64, gain: f64, sharpness: f64) -> Self {
        let w = TAU * frequency.min(RATE * 0.49) / RATE;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * sharpness);
        let a = 10f64.powf(gain / 40.0);
        let side = 2.0 * a.sqrt() * alpha;
        let (b, a) = match shape {
            Shape::LowCut => (
                [(1.0 + cos) / 2.0, -1.0 - cos, (1.0 + cos) / 2.0],
                [1.0 + alpha, -2.0 * cos, 1.0 - alpha],
            ),
            Shape::Bell => (
                [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a],
                [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a],
            ),
            Shape::LowShelf => (
                [
                    a * ((a + 1.0) - (a - 1.0) * cos + side),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - side),
                ],
                [
                    (a + 1.0) + (a - 1.0) * cos + side,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - side,
                ],
            ),
            Shape::HighShelf => (
                [
                    a * ((a + 1.0) + (a - 1.0) * cos + side),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - side),
                ],
                [
                    (a + 1.0) - (a - 1.0) * cos + side,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - side,
                ],
            ),
        };
        Self {
            b: b.map(|b| b / a[0]),
            a: [a[1] / a[0], a[2] / a[0]],
        }
    }

    /// How much louder it makes a tone, in dB.
    fn response(&self, frequency: f64) -> f64 {
        let w = TAU * frequency / RATE;
        let size = |n: [f64; 3]| {
            let real = n[0] + n[1] * w.cos() + n[2] * (2.0 * w).cos();
            let other = n[1] * w.sin() + n[2] * (2.0 * w).sin();
            real * real + other * other
        };
        10.0 * (size(self.b) / size([1.0, self.a[0], self.a[1]])).log10()
    }

    fn run(&self, memory: &mut [f64; 2], x: f64) -> f64 {
        let y = self.b[0] * x + memory[0];
        memory[0] = self.b[1] * x - self.a[0] * y + memory[1];
        memory[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// How much louder an equalizer makes a tone, in dB, whether it is on or
/// not.
pub fn response(equalizer: &Equalizer, frequency: f64) -> f64 {
    let low_cut = f64::from(equalizer.low_cut);
    let cut = LOW_CUT
        .iter()
        .filter(|_| low_cut > 0.0)
        .map(|q| Filter::new(Shape::LowCut, low_cut, 0.0, *q));
    let bands = equalizer.bands.iter().zip(BANDS).map(|(band, shape)| {
        let Band {
            frequency,
            gain,
            sharpness,
        } = *band;
        Filter::new(shape, frequency.into(), gain.into(), sharpness.into())
    });
    cut.chain(bands).map(|f| f.response(frequency)).sum()
}

/// How many dB a compressor turns something this loud down.
pub fn turned_down(compressor: &Compressor, loudness: f64) -> f64 {
    let over = loudness - f64::from(compressor.threshold);
    let keeps = 1.0 - 1.0 / f64::from(compressor.ratio);
    if over <= -KNEE / 2.0 {
        0.0
    } else if over < KNEE / 2.0 {
        keeps * (over + KNEE / 2.0).powi(2) / (2.0 * KNEE)
    } else {
        keeps * over
    }
}

/// The numbers that glide.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Values {
    /// Logarithms, as we hear pitch.
    low_cut: f64,
    frequencies: [f64; 4],
    gains: [f64; 4],
    sharpnesses: [f64; 4],
    /// Of the compressor, after it.
    makeup: f64,
}

impl Values {
    fn of(effects: &Effects) -> Self {
        let equalizer = &effects.equalizer;
        let bands = equalizer.bands;
        let has_cut = equalizer.on && equalizer.low_cut > 0.0;
        Self {
            low_cut: if has_cut {
                f64::from(equalizer.low_cut).ln()
            } else {
                NO_LOW_CUT.ln()
            },
            frequencies: bands.map(|b| f64::from(b.frequency).ln()),
            gains: bands.map(|b| if equalizer.on { b.gain.into() } else { 0.0 }),
            sharpnesses: bands.map(|b| b.sharpness.into()),
            makeup: if effects.compressor.on {
                effects.compressor.gain.into()
            } else {
                0.0
            },
        }
    }

    /// Goes a part of the way to `goal`. Says whether it was there already.
    fn glide(&mut self, goal: &Self) -> bool {
        if self == goal {
            return true;
        }
        let step = |now: &mut f64, goal: f64| {
            *now += (goal - *now) * GLIDE;
            if (goal - *now).abs() < 0.0005 {
                *now = goal;
            }
        };
        step(&mut self.low_cut, goal.low_cut);
        step(&mut self.makeup, goal.makeup);
        for i in 0..4 {
            step(&mut self.frequencies[i], goal.frequencies[i]);
            step(&mut self.gains[i], goal.gains[i]);
            step(&mut self.sharpnesses[i], goal.sharpnesses[i]);
        }
        false
    }

    /// The filters, without those that change nothing.
    fn filters(&self) -> [Option<Filter>; 6] {
        let cut = |i: usize| {
            let on = self.low_cut > NO_LOW_CUT.ln();
            on.then(|| Filter::new(Shape::LowCut, self.low_cut.exp(), 0.0, LOW_CUT[i]))
        };
        let band = |i: usize| {
            let (at, q) = (self.frequencies[i].exp(), self.sharpnesses[i]);
            (self.gains[i] != 0.0).then(|| Filter::new(BANDS[i], at, self.gains[i], q))
        };
        [cut(0), cut(1), band(0), band(1), band(2), band(3)]
    }
}

fn gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// What the settings and the sound have in common: what is wanted, and how
/// much is being turned down.
#[derive(Debug, Default)]
pub(crate) struct Wanted {
    effects: Mutex<Effects>,
    /// Counts the changes, so the sound needn't wait for the lock.
    changes: AtomicU32,
    /// In thousandths of a dB.
    down: AtomicU32,
}

impl Wanted {
    /// Changes what is to be done.
    pub fn set(&self, effects: Effects) {
        let effects = effects.within_limits();
        let mut now = self.effects.lock().unwrap_or_else(PoisonError::into_inner);
        if *now != effects {
            *now = effects;
            self.changes.fetch_add(1, Ordering::Release);
        }
    }

    /// How many dB the compressor and the limiter turn down now.
    pub fn down(&self) -> f64 {
        f64::from(self.down.load(Ordering::Relaxed)) / 1000.0
    }
}

/// Does it to the sound of one strip or mix.
pub(crate) struct Processor {
    wanted: Arc<Wanted>,
    seen: u32,
    effects: Effects,
    goal: Values,
    now: Values,
    filters: [Option<Filter>; 6],
    /// What each filter remembers of each channel.
    memory: [[[f64; 2]; 2]; 6],
    /// How many dB the compressor turns down.
    compressed: f64,
    /// How much the limiter leaves: 1 is everything.
    limited: f64,
}

impl Processor {
    pub fn new(wanted: Arc<Wanted>) -> Self {
        let effects = Effects::default();
        let values = Values::of(&effects);
        Self {
            wanted,
            seen: 0,
            effects,
            goal: values,
            now: values,
            filters: values.filters(),
            memory: Default::default(),
            compressed: 0.0,
            limited: 1.0,
        }
    }

    /// Whether it leaves the sound as it is.
    fn rests(&self) -> bool {
        !self.effects.is_on()
            && self.now == self.goal
            && self.compressed == 0.0
            && self.limited == 1.0
    }

    /// Whether there is anything to do for the next sound.
    pub fn is_needed(&mut self) -> bool {
        let changes = self.wanted.changes.load(Ordering::Acquire);
        if changes != self.seen {
            let effects = self.wanted.effects.lock();
            self.effects = *effects.unwrap_or_else(PoisonError::into_inner);
            self.seen = changes;
            self.goal = Values::of(&self.effects);
        }
        !self.rests()
    }

    /// Works on samples: left and right in turns.
    pub fn run(&mut self, sound: &mut [[f32; 2]]) {
        let Effects {
            compressor,
            limiter,
            ..
        } = self.effects;
        // How much of a difference is left after one sample.
        let left = |ms: f32| (-1.0 / (f64::from(ms) / 1000.0 * RATE)).exp();
        let (attack, release) = if compressor.on {
            (left(compressor.attack), left(compressor.release))
        } else {
            (0.0, left(OFF_RELEASE))
        };
        let lets_go = left(LIMITER_RELEASE as f32);
        let ceiling = if limiter.on {
            gain(limiter.ceiling.into())
        } else {
            f64::INFINITY
        };
        let mut most = 0f64;
        for block in sound.chunks_mut(BLOCK) {
            let makeup = gain(self.now.makeup);
            if !self.now.glide(&self.goal) {
                self.filters = self.now.filters();
            }
            let makeup_step = (gain(self.now.makeup) - makeup) / block.len() as f64;
            for (i, both) in block.iter_mut().enumerate() {
                let mut out = both.map(f64::from);
                for (filter, memory) in self.filters.iter().zip(&mut self.memory) {
                    if let Some(filter) = filter {
                        for (x, memory) in out.iter_mut().zip(memory) {
                            *x = filter.run(memory, *x);
                        }
                    }
                }
                // Both channels are turned down alike, or the sound would
                // wander from side to side.
                let loudest = |out: &[f64; 2]| out[0].abs().max(out[1].abs());
                let wanted = if compressor.on {
                    let loudness = 20.0 * loudest(&out).max(1e-6).log10();
                    turned_down(&compressor, loudness)
                } else {
                    0.0
                };
                let left = if wanted > self.compressed {
                    attack
                } else {
                    release
                };
                self.compressed = wanted + (self.compressed - wanted) * left;
                if self.compressed < 0.001 {
                    self.compressed = 0.0;
                }
                let change = if self.compressed > 0.0 {
                    gain(-self.compressed)
                } else {
                    1.0
                } * (makeup + makeup_step * (i + 1) as f64);
                out = out.map(|x| x * change);
                // At once, so that nothing gets through.
                let room = ceiling / loudest(&out).max(1e-9);
                self.limited = (1.0 - (1.0 - self.limited) * lets_go).min(room).min(1.0);
                if self.limited > 0.999_99 {
                    self.limited = 1.0;
                }
                *both = out.map(|x| (x * self.limited) as f32);
                let down = self.compressed - 20.0 * self.limited.log10();
                most = most.max(down);
            }
            for (filter, memory) in self.filters.iter().zip(&mut self.memory) {
                for memory in memory.iter_mut().flatten() {
                    // Tiny numbers make processors slow; a broken one would
                    // stay forever.
                    if filter.is_none() || !memory.is_finite() || memory.abs() < 1e-20 {
                        *memory = 0.0;
                    }
                }
            }
        }
        if !self.compressed.is_finite() || !self.limited.is_finite() {
            (self.compressed, self.limited) = (0.0, 1.0);
        }
        let down = if self.rests() { 0.0 } else { most };
        let down = (down * 1000.0) as u32;
        self.wanted.down.store(down, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frequency: f64, loudness: f64, seconds: f64) -> Vec<[f32; 2]> {
        (0..(RATE * seconds) as usize)
            .map(|i| {
                let x = (TAU * frequency * i as f64 / RATE).sin() * gain(loudness);
                [x as f32, (x / 2.0) as f32]
            })
            .collect()
    }

    /// How loud a tone in a channel is in dB, once everything has settled.
    fn loudness(sound: &[[f32; 2]], channel: usize) -> f64 {
        let end = &sound[sound.len() * 3 / 4..];
        let squares = end.iter().map(|s| f64::from(s[channel]).powi(2));
        10.0 * (2.0 * squares.sum::<f64>() / end.len() as f64).log10()
    }

    fn after(effects: Effects, frequency: f64, level: f64) -> (Vec<[f32; 2]>, f64) {
        let wanted = Arc::<Wanted>::default();
        wanted.set(effects);
        let mut processor = Processor::new(wanted.clone());
        let mut sound = tone(frequency, level, 1.0);
        for part in sound.chunks_mut(480) {
            if processor.is_needed() {
                processor.run(part);
            }
        }
        (sound, wanted.down())
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.15
    }

    #[test]
    fn nothing_on_changes_nothing() {
        let (sound, down) = after(Effects::default(), 440.0, -6.0);
        assert_eq!(sound, tone(440.0, -6.0, 1.0));
        assert_eq!(down, 0.0);
    }

    #[test]
    fn the_equalizer_does_what_its_curve_says() {
        let mut effects = Effects::default();
        effects.equalizer.on = true;
        effects.equalizer.low_cut = 80.0;
        effects.equalizer.bands[0].gain = -4.0;
        effects.equalizer.bands[1].gain = 6.0;
        effects.equalizer.bands[2].gain = -9.0;
        effects.equalizer.bands[3].gain = 3.0;
        for frequency in [50.0, 100.0, 400.0, 1000.0, 2500.0, 12_000.0] {
            let expected = response(&effects.equalizer, frequency);
            let (sound, _) = after(effects, frequency, -20.0);
            let got = loudness(&sound, 0) + 20.0;
            assert!(near(got, expected), "{frequency}: {got}, not {expected}");
            // The quieter channel gets the same.
            assert!(near(loudness(&sound, 1) + 26.02, expected));
        }
    }

    #[test]
    fn curves_go_where_the_bands_are() {
        let mut equalizer = Equalizer::default();
        assert!(near(response(&equalizer, 1000.0), 0.0));
        equalizer.bands[1].gain = 6.0;
        assert!(near(response(&equalizer, 400.0), 6.0));
        assert!(response(&equalizer, 8000.0).abs() < 0.2);
        equalizer.bands[3].gain = -10.0;
        assert!(near(response(&equalizer, 20_000.0), -10.0));
        equalizer.low_cut = 100.0;
        // Half the strength at the cut, 24 dB less an octave below.
        equalizer.bands = Equalizer::default().bands;
        assert!(near(response(&equalizer, 100.0), -3.0));
        assert!((response(&equalizer, 25.0) + 48.0).abs() < 1.0);
    }

    #[test]
    fn the_compressor_evens_out() {
        let mut effects = Effects::default();
        effects.compressor.on = true;
        effects.compressor.ratio = 4.0;
        effects.compressor.release = 2000.0;
        // 12 dB above the threshold become 3.
        let (sound, down) = after(effects, 1000.0, -8.0);
        assert!(
            (loudness(&sound, 0) + 17.0).abs() < 0.8,
            "{}",
            loudness(&sound, 0)
        );
        assert!((down - 9.0).abs() < 0.8, "{down}");
        // Quiet sound stays, and both get the gain.
        effects.compressor.gain = 6.0;
        let (sound, down) = after(effects, 1000.0, -40.0);
        assert!(near(loudness(&sound, 0), -34.0));
        assert_eq!(down, 0.0);
    }

    #[test]
    fn nothing_gets_past_the_limiter() {
        let mut effects = Effects::default();
        effects.limiter.on = true;
        effects.limiter.ceiling = -6.0;
        let (sound, down) = after(effects, 300.0, 6.0);
        let most = sound.iter().flatten().fold(0f32, |a, b| a.max(b.abs()));
        assert!(f64::from(most) <= gain(-6.0) + 1e-6);
        assert!(down > 11.0 && down < 12.1, "{down}");
    }

    #[test]
    fn switching_does_not_click() {
        let wanted = Arc::<Wanted>::default();
        let mut processor = Processor::new(wanted.clone());
        let mut effects = Effects::default();
        effects.equalizer.on = true;
        effects.equalizer.low_cut = 200.0;
        effects.equalizer.bands[1].gain = 15.0;
        effects.compressor.on = true;
        effects.compressor.gain = 12.0;
        let mut sound = tone(400.0, -30.0, 2.0);
        for (i, part) in sound.chunks_mut(480).enumerate() {
            match i {
                50 => wanted.set(effects),
                120 => wanted.set(Effects::default()),
                _ => {}
            }
            if processor.is_needed() {
                processor.run(part);
            }
        }
        // A click is a jump much larger than the loudest tone makes.
        let steepest = |sound: &[[f32; 2]]| {
            let jumps = sound.windows(2).map(|w| (w[1][0] - w[0][0]).abs());
            jumps.fold(0f32, f32::max)
        };
        let loud = &sound[480 * 100..480 * 118];
        let all = [&sound[..480 * 100], &sound[480 * 118..]].map(steepest);
        // The compressor takes a moment to turn down.
        assert!(all.iter().all(|s| *s <= steepest(loud) * 1.5));
        assert!(!processor.is_needed(), "it rests again");
        assert_eq!(sound[90_000..], tone(400.0, -30.0, 2.0)[90_000..]);
    }

    #[test]
    fn broken_sound_does_not_stay() {
        let wanted = Arc::<Wanted>::default();
        let mut effects = Effects::default();
        effects.equalizer.on = true;
        effects.equalizer.bands[1].gain = 3.0;
        effects.compressor.on = true;
        effects.limiter.on = true;
        wanted.set(effects);
        let mut processor = Processor::new(wanted);
        assert!(processor.is_needed());
        processor.run(&mut [[f32::NAN, f32::INFINITY]; 100]);
        let mut sound = tone(400.0, -30.0, 0.2);
        processor.run(&mut sound);
        assert!(sound[5000..].iter().flatten().all(|x| x.is_finite()));
        assert!(loudness(&sound, 0) > -32.0);
    }
}
