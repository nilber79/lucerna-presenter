//! What a strip or mix of the mixer does to its sound besides its level.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

/// An equalizer, then a compressor, then a limiter; each only while it is
/// on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    /// Makes parts of the sound louder or quieter by their pitch.
    pub equalizer: Equalizer,
    /// Makes what is loud quieter.
    pub compressor: Compressor,
    /// Lets nothing be louder than a set level.
    pub limiter: Limiter,
}

impl Effects {
    /// Whether any of them is on.
    pub fn is_on(&self) -> bool {
        self.equalizer.on || self.compressor.on || self.limiter.on
    }

    /// The same with every number within its limits: a settings file can be
    /// changed by hand.
    pub fn within_limits(mut self) -> Self {
        fn keep(value: &mut f32, limits: RangeInclusive<f32>, usual: f32) {
            *value = if value.is_finite() {
                value.clamp(*limits.start(), *limits.end())
            } else {
                usual
            };
        }
        let usual = Self::default();
        let equalizer = &mut self.equalizer;
        if equalizer.low_cut != 0.0 {
            keep(&mut equalizer.low_cut, Equalizer::LOW_CUTS, 80.0);
        }
        for (band, usual) in equalizer.bands.iter_mut().zip(usual.equalizer.bands) {
            keep(&mut band.frequency, Band::FREQUENCIES, usual.frequency);
            keep(&mut band.gain, Band::GAINS, 0.0);
            keep(&mut band.sharpness, Band::SHARPNESSES, usual.sharpness);
        }
        let (c, u) = (&mut self.compressor, usual.compressor);
        keep(&mut c.threshold, Compressor::THRESHOLDS, u.threshold);
        keep(&mut c.ratio, Compressor::RATIOS, u.ratio);
        keep(&mut c.attack, Compressor::ATTACKS, u.attack);
        keep(&mut c.release, Compressor::RELEASES, u.release);
        keep(&mut c.gain, Compressor::GAINS, u.gain);
        let ceiling = &mut self.limiter.ceiling;
        keep(ceiling, Limiter::CEILINGS, usual.limiter.ceiling);
        self
    }
}

/// An equalizer with four bands: the lowest and the highest work on
/// everything below or above them, the two between on what is around them.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Equalizer {
    /// Whether it does anything.
    pub on: bool,
    /// Takes out everything below this, in Hz; 0 is off.
    pub low_cut: f32,
    /// The bands, from low to high.
    pub bands: [Band; 4],
}

impl Equalizer {
    /// Where the low cut can be.
    pub const LOW_CUTS: RangeInclusive<f32> = 20.0..=400.0;
}

impl Default for Equalizer {
    fn default() -> Self {
        let band = |frequency, sharpness| Band {
            frequency,
            gain: 0.0,
            sharpness,
        };
        Self {
            on: false,
            low_cut: 0.0,
            bands: [
                band(100.0, 0.7),
                band(400.0, 1.0),
                band(2500.0, 1.0),
                band(8000.0, 0.7),
            ],
        }
    }
}

/// One band of an equalizer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Band {
    /// Where it works, in Hz.
    pub frequency: f32,
    /// How much louder or quieter, in dB.
    pub gain: f32,
    /// How narrow it is (Q).
    pub sharpness: f32,
}

impl Band {
    /// Where a band can be.
    pub const FREQUENCIES: RangeInclusive<f32> = 20.0..=20_000.0;
    /// How much a band can do.
    pub const GAINS: RangeInclusive<f32> = -15.0..=15.0;
    /// How narrow a band can be.
    pub const SHARPNESSES: RangeInclusive<f32> = 0.3..=10.0;
}

/// Makes what is loud quieter, so that everything is more even.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Compressor {
    /// Whether it does anything.
    pub on: bool,
    /// It works on what is louder than this, in dB.
    pub threshold: f32,
    /// So many dB above that become one.
    pub ratio: f32,
    /// How fast it turns down, in ms.
    pub attack: f32,
    /// How fast it lets go, in ms.
    pub release: f32,
    /// How much louder everything is made afterwards, in dB.
    pub gain: f32,
}

impl Compressor {
    /// Where it can start.
    pub const THRESHOLDS: RangeInclusive<f32> = -60.0..=0.0;
    /// How hard it can work.
    pub const RATIOS: RangeInclusive<f32> = 1.0..=20.0;
    /// How fast it can turn down.
    pub const ATTACKS: RangeInclusive<f32> = 1.0..=200.0;
    /// How fast it can let go.
    pub const RELEASES: RangeInclusive<f32> = 20.0..=2000.0;
    /// How much louder it can make everything.
    pub const GAINS: RangeInclusive<f32> = 0.0..=24.0;
}

impl Default for Compressor {
    fn default() -> Self {
        Self {
            on: false,
            threshold: -20.0,
            ratio: 3.0,
            attack: 10.0,
            release: 200.0,
            gain: 0.0,
        }
    }
}

/// Lets nothing be louder than a set level.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limiter {
    /// Whether it does anything.
    pub on: bool,
    /// The loudest there can be, in dB.
    pub ceiling: f32,
}

impl Limiter {
    /// How loud it can let through.
    pub const CEILINGS: RangeInclusive<f32> = -30.0..=0.0;
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            on: false,
            ceiling: -1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_from_a_file_are_kept_within_limits() {
        let usual = Effects::default();
        assert_eq!(usual.within_limits(), usual);
        let mut wild = usual;
        wild.equalizer.low_cut = 5000.0;
        wild.equalizer.bands[1].frequency = f32::NAN;
        wild.equalizer.bands[3].gain = -99.0;
        wild.compressor.ratio = 0.0;
        wild.limiter.ceiling = 20.0;
        let kept = wild.within_limits();
        assert_eq!(kept.equalizer.low_cut, 400.0);
        assert_eq!(kept.equalizer.bands[1].frequency, 400.0);
        assert_eq!(kept.equalizer.bands[3].gain, -15.0);
        assert_eq!(kept.compressor.ratio, 1.0);
        assert_eq!(kept.limiter.ceiling, 0.0);
    }
}
