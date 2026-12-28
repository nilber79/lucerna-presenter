//! Timecode: the clock that recorders, playback computers and lighting
//! desks share, as they send it over an audio cable (LTC).

/// A moment of a timecode: hours, minutes, seconds and frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timecode {
    /// 0 to 23.
    pub hours: u8,
    /// 0 to 59.
    pub minutes: u8,
    /// 0 to 59.
    pub seconds: u8,
    /// Which picture of that second, from 0.
    pub frames: u8,
    /// How many pictures a second counts: 24, 25 or 30.
    pub rate: u8,
}

/// The pictures in a second when nothing said how many.
pub const USUAL_RATE: u8 = 30;

impl Timecode {
    /// Milliseconds since 00:00:00:00, as the code counts them.
    pub fn ms(self) -> u32 {
        let [h, m, s, f] = [self.hours, self.minutes, self.seconds, self.frames].map(u32::from);
        (h * 3600 + m * 60 + s) * 1000 + frames_ms(f, self.rate)
    }

    /// The moment `ms` after 00:00:00:00.
    pub fn at(ms: u32, rate: u8) -> Self {
        let rate = rate.max(1);
        let seconds = ms / 1000;
        let frames = ms % 1000 * u32::from(rate) / 1000;
        Self {
            hours: (seconds / 3600 % 24) as u8,
            minutes: (seconds / 60 % 60) as u8,
            seconds: (seconds % 60) as u8,
            frames: (frames as u8).min(rate - 1),
            rate,
        }
    }

    /// Whether there is such a moment.
    fn is_real(self) -> bool {
        self.hours < 24 && self.minutes < 60 && self.seconds < 60 && self.frames < self.rate
    }
}

/// Rounded up, so that [`Timecode::at`] finds the same picture again.
fn frames_ms(frames: u32, rate: u8) -> u32 {
    (frames * 1000).div_ceil(rate.max(1).into())
}

impl std::fmt::Display for Timecode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:02}:{:02}:{:02}:{:02}",
            self.hours, self.minutes, self.seconds, self.frames
        )
    }
}

/// Reads "1:02:03:12", "1:02:03.5" or "1:02:03" as milliseconds. Desks
/// write some codes with a ";" or "." before the frames.
pub fn parse_timecode(text: &str, rate: u8) -> Option<u32> {
    let text = text.trim().replace(';', ":");
    let parts: Vec<&str> = text.split(':').map(str::trim).collect();
    let whole = |text: &str| text.parse::<u8>().ok();
    let (last, ms) = match (parts.len(), parts.get(2)?.split_once('.')) {
        (4, None) => {
            let frames = whole(parts[3]).filter(|f| *f < rate.max(30))?;
            (parts[2], frames_ms(frames.into(), rate))
        }
        (3, Some((seconds, part))) => {
            let part: f32 = format!("0.{part}").parse().ok()?;
            (seconds, (part * 1000.0).round() as u32)
        }
        (3, None) => (parts[2], 0),
        _ => return None,
    };
    let code = Timecode {
        hours: whole(parts[0])?,
        minutes: whole(parts[1])?,
        seconds: whole(last)?,
        frames: 0,
        rate: 30,
    };
    code.is_real().then(|| code.ms() + ms)
}

/// Follows a timecode from one look at it to the next, to find what comes
/// due in between.
#[derive(Debug, Clone, Copy, Default)]
pub struct Passing {
    before: Option<u32>,
}

/// The stretch of timecode since the last look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Passed {
    /// Milliseconds; what comes here was due already.
    pub after: Option<u32>,
    /// Milliseconds; what comes here is due now.
    pub until: u32,
    /// The code began here or jumped here.
    pub fresh: bool,
}

impl Passed {
    /// Whether something at `ms` came due.
    pub fn has(&self, ms: u32) -> bool {
        self.after.is_none_or(|after| after < ms) && ms <= self.until
    }
}

impl Passing {
    /// Farther than this from one look to the next is a jump.
    const JUMP: u32 = 1500;
    /// A code is known a few pictures after it began.
    const HEAD: u32 = 250;
    /// Back by less than this is only a clock put right.
    const BACK: u32 = 400;

    /// Whether the code ran at the last look.
    pub fn is_running(&self) -> bool {
        self.before.is_some()
    }

    /// The code is at `now`, or doesn't run.
    pub fn look(&mut self, now: Option<u32>) -> Option<Passed> {
        let before = std::mem::replace(&mut self.before, now);
        let until = now?;
        if let Some(before) = before {
            if (before..=before.saturating_add(Self::JUMP)).contains(&until) {
                return Some(Passed {
                    after: Some(before),
                    until,
                    fresh: false,
                });
            }
            if until < before && before - until < Self::BACK {
                self.before = Some(before);
                return Some(Passed {
                    after: Some(before),
                    until: before,
                    fresh: false,
                });
            }
        }
        Some(Passed {
            after: until.checked_sub(Self::HEAD),
            until,
            fresh: true,
        })
    }
}

/// How long the last slide of an item belongs to a timecode that starts
/// after it.
const TAIL: u32 = 60_000;

/// Which of these the timecode has come to: each is where an item begins,
/// and how long after that its last slide comes on. The code comes to an
/// item when it passes its beginning, or begins or jumps into the middle.
pub fn come_to(items: &[Option<(u32, u32)>], passed: Passed) -> Option<usize> {
    let begun = items.iter().enumerate().filter_map(|(i, item)| {
        let (start, last) = (*item)?;
        (start <= passed.until).then_some((i, start, start.saturating_add(last)))
    });
    // The first of those that begin latest.
    let (i, start, last) = begun.reduce(|best, one| if one.1 > best.1 { one } else { best })?;
    let inside = passed.fresh && passed.until <= last.saturating_add(TAIL);
    (inside || passed.has(start)).then_some(i)
}

/// Where the sync word is found once its last bit is in.
const SYNC: u16 = 0b0011_1111_1111_1101;
/// The bits of a picture.
const BITS: f32 = 80.0;
/// So many times the usual speed is still read, either way.
const SPEED: f32 = 1.2;

/// Reads LTC from one channel of sound: a square wave that changes sides at
/// the start of each bit, and once more in the middle of a 1.
#[derive(Debug, Clone)]
pub struct LtcReader {
    /// Samples in a second.
    sound_rate: f32,
    /// The loudest lately, up and down, which fades.
    top: f32,
    bottom: f32,
    /// Which side the wave is on.
    high: bool,
    /// Samples since it changed sides.
    since: f32,
    /// The sample before.
    before: f32,
    /// How long a bit takes, in samples. 0 while not known.
    bit: f32,
    /// Whether half a 1 was heard.
    half: bool,
    /// The bits, the newest at the top.
    bits: u128,
    /// How many bits came in a row.
    count: u32,
    /// Samples since the last sync word, as the time a picture takes.
    picture: f32,
}

impl LtcReader {
    /// Reads sound with so many samples a second.
    pub fn new(sound_rate: u32) -> Self {
        Self {
            sound_rate: sound_rate as f32,
            top: 0.0,
            bottom: 0.0,
            high: false,
            since: 0.0,
            before: 0.0,
            bit: 0.0,
            half: false,
            bits: 0,
            count: 0,
            picture: 0.0,
        }
    }

    /// Takes the next sample. At the end of each picture it says which one
    /// it was.
    pub fn read(&mut self, sample: f32) -> Option<Timecode> {
        let sample = if sample.is_finite() { sample } else { 0.0 };
        self.since += 1.0;
        self.picture += 1.0;
        // Fades to a third in a few bits, so a quieter code is found soon.
        let fade = 1.0 - 400.0 / self.sound_rate;
        let middle = (self.top + self.bottom) / 2.0;
        self.top = sample.max(middle + (self.top - middle) * fade);
        self.bottom = sample.min(middle + (self.bottom - middle) * fade);
        let middle = (self.top + self.bottom) / 2.0;
        let reach = (self.top - self.bottom) / 8.0;
        // Quieter than this is noise.
        let changed = reach > 0.0005
            && if self.high {
                sample < middle - reach
            } else {
                sample > middle + reach
            };
        let before = self.before;
        self.before = sample;
        if !changed {
            return None;
        }
        self.high = !self.high;
        // Where between the two samples it crossed over.
        let edge = if self.high {
            middle + reach
        } else {
            middle - reach
        };
        let late = if sample == before {
            0.0
        } else {
            ((sample - edge) / (sample - before)).clamp(0.0, 1.0)
        };
        let length = self.since - late;
        self.since = late;
        self.edge(length)
    }

    /// The wave stayed on one side for so many samples.
    fn edge(&mut self, length: f32) -> Option<Timecode> {
        let shortest = self.sound_rate / (30.0 * BITS * SPEED);
        let longest = self.sound_rate / (23.9 * BITS / SPEED);
        if length < shortest * 0.35 || length > longest * 1.3 {
            self.lose();
            return None;
        }
        if self.bit == 0.0 {
            // The first that can only be a whole bit tells the speed.
            if length >= shortest * 0.9 {
                self.bit = length;
            }
            return None;
        }
        let short = length < self.bit * 0.75;
        let took = if short { length * 2.0 } else { length };
        if took < self.bit * 0.6 || took > self.bit * 1.5 {
            self.lose();
            return None;
        }
        self.bit = (self.bit + (took - self.bit) * 0.1).clamp(shortest, longest);
        if short {
            self.half = !self.half;
            if self.half {
                return None;
            }
            self.push(true)
        } else {
            if self.half {
                // Out of step: this began in the middle of a bit.
                self.half = false;
                self.count = 0;
            }
            self.push(false)
        }
    }

    fn lose(&mut self) {
        self.bit = 0.0;
        self.half = false;
        self.count = 0;
    }

    fn push(&mut self, bit: bool) -> Option<Timecode> {
        self.bits = self.bits >> 1 | u128::from(bit) << 79;
        self.count = (self.count + 1).min(1000);
        let sync = (self.bits >> 64) as u16;
        // The word is written with its first bit first.
        if sync != SYNC.reverse_bits() {
            return None;
        }
        let whole = self.count >= 80;
        let took = std::mem::take(&mut self.picture);
        self.count = 0;
        if !whole {
            return None;
        }
        self.code(self.sound_rate / took)
    }

    /// The picture in the last 80 bits, at so many pictures a second.
    fn code(&self, speed: f32) -> Option<Timecode> {
        let number = |from: u32, tens: u32, tens_bits: u32| {
            let ones = (self.bits >> from & 0xF) as u8;
            let tens = (self.bits >> tens) as u8 & ((1 << tens_bits) - 1);
            (ones < 10).then_some(tens * 10 + ones)
        };
        // The first picture after a pause has no length yet.
        let speed = if (20.0..36.0).contains(&speed) {
            speed
        } else {
            self.sound_rate / self.bit / BITS
        };
        let rate = match speed {
            ..24.5 => 24,
            ..27.0 => 25,
            _ => 30,
        };
        let code = Timecode {
            frames: number(0, 8, 2)?,
            seconds: number(16, 24, 3)?,
            minutes: number(32, 40, 3)?,
            hours: number(48, 56, 2)?,
            rate,
        };
        code.is_real().then_some(code)
    }
}

/// LTC as sound, to try things with.
pub fn ltc_sound(from: Timecode, pictures: u32, sound_rate: u32, loudness: f32) -> Vec<f32> {
    let mut sound = Vec::new();
    let rate = u32::from(from.rate);
    let first = from.ms() / 1000 * rate + u32::from(from.frames);
    let half = sound_rate as f64 / f64::from(rate) / 160.0;
    let (mut side, mut halves) = (loudness, 0u64);
    for n in first..first + pictures {
        let of = |value: u32, at: u32, tens: u32| {
            u128::from(value % 10) << at | u128::from(value / 10) << tens
        };
        let seconds = n / rate;
        let bits = of(n % rate, 0, 8)
            | of(seconds % 60, 16, 24)
            | of(seconds / 60 % 60, 32, 40)
            | of(seconds / 3600 % 24, 48, 56)
            | u128::from(SYNC.reverse_bits()) << 64;
        for bit in 0..80 {
            let one = bits >> bit & 1 == 1;
            side = -side;
            for part in 0..2 {
                if part == 1 && one {
                    side = -side;
                }
                halves += 1;
                let until = (halves as f64 * half).round() as usize;
                sound.resize(until, side);
            }
        }
    }
    sound
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(hours: u8, minutes: u8, seconds: u8, frames: u8, rate: u8) -> Timecode {
        Timecode {
            hours,
            minutes,
            seconds,
            frames,
            rate,
        }
    }

    #[test]
    fn codes_are_written_and_read() {
        for rate in [24, 25, 30] {
            for frames in 0..rate {
                let there = code(1, 2, 3, frames, rate);
                assert_eq!(Timecode::at(there.ms(), rate), there);
                assert_eq!(parse_timecode(&there.to_string(), rate), Some(there.ms()));
            }
        }
        assert_eq!(code(1, 2, 3, 4, 25).to_string(), "01:02:03:04");
        assert_eq!(parse_timecode("1:00:00", 30), Some(3_600_000));
        assert_eq!(parse_timecode("0:01:02.5", 30), Some(62_500));
        assert_eq!(parse_timecode("01:00:10;15", 30), Some(3_610_500));
        for wrong in [
            "",
            "1:02",
            "1:02.5",
            "1:61:00",
            "24:00:00",
            "1:2:3:4:5",
            "a:b:c",
        ] {
            assert_eq!(parse_timecode(wrong, 30), None, "{wrong}");
        }
    }

    #[test]
    fn everything_is_passed_once() {
        let mut passing = Passing::default();
        assert_eq!(passing.look(None), None);
        // Heard a little after its first picture.
        let first = passing.look(Some(3_600_080)).unwrap();
        assert!(first.fresh && first.has(3_600_000) && !first.has(3_599_000));
        let next = passing.look(Some(3_600_180)).unwrap();
        assert!(!next.fresh && !next.has(3_600_000) && !next.has(3_600_080));
        assert!(next.has(3_600_180) && next.has(3_600_100));
        // A step back while the clock is put right repeats nothing.
        let back = passing.look(Some(3_600_170)).unwrap();
        assert!(!back.has(3_600_170) && !back.has(3_600_180));
        assert!(passing.look(Some(3_600_200)).unwrap().has(3_600_190));
        // A jump doesn't do what lies between.
        let jump = passing.look(Some(3_700_000)).unwrap();
        assert!(jump.fresh && !jump.has(3_650_000));
        assert!(Passing::default().look(Some(10)).unwrap().has(0));
    }

    #[test]
    fn a_code_finds_its_item() {
        let hour = 3_600_000;
        let items = [
            Some((hour, 120_000)),
            None,
            Some((2 * hour, 60_000)),
            Some((2 * hour, 0)),
        ];
        let to = |after, until, fresh| {
            let after = Some(after);
            come_to(
                &items,
                Passed {
                    after,
                    until,
                    fresh,
                },
            )
        };
        assert_eq!(to(hour - 50, hour + 20, false), Some(0));
        // The operator may have gone on: nothing until something is due.
        assert_eq!(to(hour + 20, hour + 50, false), None);
        // Begun in the middle, and long after the end.
        assert_eq!(to(hour + 60_000, hour + 60_100, true), Some(0));
        assert_eq!(to(hour + 600_000, hour + 600_100, true), None);
        // Of two at the same time, the first.
        assert_eq!(to(2 * hour - 50, 2 * hour, false), Some(2));
        assert_eq!(to(0, 100, true), None);
    }

    fn heard(sound: impl IntoIterator<Item = f32>, rate: u32) -> Vec<Timecode> {
        let mut reader = LtcReader::new(rate);
        sound.into_iter().filter_map(|s| reader.read(s)).collect()
    }

    /// Every picture is read, in order, but the first two and the last: its
    /// end is only heard when another follows.
    fn check(codes: &[Timecode], from: Timecode, pictures: usize) {
        assert!(codes.len() >= pictures - 3, "only {} read", codes.len());
        let count = |c: &Timecode| c.ms() / 1000 * u32::from(c.rate) + u32::from(c.frames);
        for pair in codes.windows(2) {
            assert_eq!(count(&pair[1]), count(&pair[0]) + 1, "{pair:?}");
        }
        let last = codes.last().unwrap();
        assert_eq!(count(last), count(&from) + pictures as u32 - 2);
    }

    #[test]
    fn ltc_is_read_at_every_rate() {
        for rate in [24, 25, 30] {
            for sound_rate in [44_100, 48_000, 96_000] {
                let from = code(1, 59, 58, 20, rate);
                let sound = ltc_sound(from, 90, sound_rate, 0.5);
                check(&heard(sound, sound_rate), from, 90);
            }
        }
    }

    #[test]
    fn ltc_is_read_from_a_bad_cable() {
        let from = code(10, 0, 0, 0, 30);
        let sound = ltc_sound(from, 90, 48_000, 0.05);
        // Turned over, dull, off center, with hum and hiss.
        let (mut dull, mut seed) = (0f32, 1u32);
        let bad = sound.iter().enumerate().map(|(i, s)| {
            dull += (-s - dull) * 0.35;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = seed as f32 / u32::MAX as f32 - 0.5;
            let hum = (i as f32 / 48_000.0 * 60.0 * std::f32::consts::TAU).sin();
            dull + 0.1 + hum * 0.004 + hiss * 0.006
        });
        check(&heard(bad, 48_000), from, 90);
    }

    #[test]
    fn a_little_faster_or_slower_is_read() {
        let from = code(0, 0, 10, 0, 30);
        for sound_rate in [44_000, 48_048, 52_000] {
            let sound = ltc_sound(from, 60, sound_rate, 0.8);
            check(&heard(sound, 48_000), from, 60);
        }
    }

    #[test]
    fn other_sound_is_no_code() {
        let music = (0..480_000).map(|i| {
            let t = i as f32 / 48_000.0;
            (t * 15_000.0).sin() * 0.5 + (t * 2800.0).sin() * 0.3
        });
        assert_eq!(heard(music, 48_000), []);
        let mut seed = 7u32;
        let noise = std::iter::from_fn(move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            Some(seed as f32 / u32::MAX as f32 - 0.5)
        });
        assert_eq!(heard(noise.take(480_000), 48_000), []);
        assert_eq!(heard([f32::NAN; 1000], 48_000), []);
    }

    #[test]
    fn it_finds_the_code_again_after_a_jump() {
        let (one, two) = (code(1, 0, 0, 0, 25), code(2, 0, 0, 0, 25));
        let mut sound = ltc_sound(one, 25, 48_000, 0.8);
        sound.extend([0.0; 10_000]);
        sound.extend(ltc_sound(two, 50, 48_000, 0.1));
        let codes = heard(sound, 48_000);
        let again: Vec<_> = codes.into_iter().filter(|c| c.hours == 2).collect();
        check(&again, two, 50);
    }
}
