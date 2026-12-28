//! Stage lights over DMX: what each light's channels are, and scenes that
//! say how bright and in which color the lights are.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The channels of a universe.
pub const CHANNELS: usize = 512;

/// The scene that isn't in the list: every light off.
pub const ALL_OFF: u32 = u32::MAX;

/// What one channel of a light does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    /// How bright the whole light is.
    Brightness,
    /// How much red.
    Red,
    /// How much green.
    Green,
    /// How much blue.
    Blue,
    /// How much white.
    White,
    /// Always this value: a shutter that has to be open, or 0 for what
    /// isn't used.
    Fixed(u8),
}

use Channel::{Blue, Brightness, Green, Red, White};

/// The usual kinds of lights.
pub const KINDS: [&[Channel]; 6] = [
    &[Brightness],
    &[Red, Green, Blue],
    &[Red, Green, Blue, White],
    &[Brightness, Red, Green, Blue],
    &[Brightness, Red, Green, Blue, White],
    &[Red, Green, Blue, Brightness],
];

/// A light on the network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Light {
    /// A stable id.
    pub id: u32,
    /// The operator's name for it.
    pub name: String,
    /// Which universe it is in.
    pub universe: u16,
    /// Its first channel, from 1.
    pub first: u16,
    /// Its channels, in order.
    pub channels: Vec<Channel>,
}

impl Light {
    /// Its last channel.
    pub fn last(&self) -> u16 {
        self.first + (self.channels.len().max(1) - 1) as u16
    }

    /// Whether it can have a color.
    pub fn has_color(&self) -> bool {
        self.channels
            .iter()
            .any(|c| matches!(c, Red | Green | Blue))
    }

    /// Whether two lights have a channel in common.
    pub fn overlaps(&self, other: &Light) -> bool {
        self.universe == other.universe && self.first <= other.last() && other.first <= self.last()
    }
}

/// How a light shines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shine {
    /// 0 to 100.
    pub level: u8,
    /// Red, green and blue.
    pub color: [u8; 3],
}

impl Shine {
    /// Off, and white when it is turned up.
    pub const OFF: Shine = Shine {
        level: 0,
        color: [0; 3],
    };
    /// All it can.
    pub const FULL: Shine = Shine {
        level: 100,
        color: [255; 3],
    };
}

/// How some lights shine together.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LightScene {
    /// A stable id.
    pub id: u32,
    /// The operator's name for it.
    pub name: String,
    /// How long the lights take to get there, in milliseconds.
    pub fade_ms: u32,
    /// The lights (by id) it sets. The others stay as they are.
    pub lights: BTreeMap<u32, Shine>,
    /// Left out of Present.
    pub hidden: bool,
}

/// The values of every universe that has a light, when they shine like
/// this. A light that isn't in `shines` is off.
pub fn values(lights: &[Light], shines: &BTreeMap<u32, Shine>) -> BTreeMap<u16, [u8; CHANNELS]> {
    let mut all = BTreeMap::new();
    for light in lights {
        let universe = all.entry(light.universe).or_insert([0; CHANNELS]);
        let shine = shines.get(&light.id).unwrap_or(&Shine::OFF);
        for (channel, value) in (light.first..).zip(channels(light, *shine)) {
            if let Some(place) = universe.get_mut(usize::from(channel).wrapping_sub(1)) {
                *place = value;
            }
        }
    }
    all
}

/// What the channels of `light` have to be for it to shine like this.
fn channels(light: &Light, shine: Shine) -> impl Iterator<Item = u8> {
    let level = f32::from(shine.level.min(100)) / 100.0;
    let own_level = light.channels.contains(&Brightness);
    // White does the part that the three colors have in common.
    let white = if light.channels.contains(&White) && light.has_color() {
        shine.color.into_iter().min().unwrap_or(0)
    } else {
        0
    };
    let part = move |value: u8| {
        let level = if own_level { 1.0 } else { level };
        (f32::from(value) * level).round() as u8
    };
    let only_white = !light.has_color();
    light.channels.iter().map(move |channel| match channel {
        Brightness => (255.0 * level).round() as u8,
        Red => part(shine.color[0] - white),
        Green => part(shine.color[1] - white),
        Blue => part(shine.color[2] - white),
        White if only_white => part(255),
        White => part(white),
        Channel::Fixed(value) => *value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(id: u32, first: u16, channels: &[Channel]) -> Light {
        Light {
            id,
            name: String::new(),
            universe: 1,
            first,
            channels: channels.to_vec(),
        }
    }

    #[test]
    fn lights_get_their_channels() {
        let fixed = Channel::Fixed(200);
        let lights = [
            light(1, 1, &[Brightness]),
            light(2, 10, &[Red, Green, Blue]),
            light(3, 20, &[fixed, Brightness, Red, Green, Blue, White]),
            light(4, 511, &[Red, Green, Blue]),
            Light {
                universe: 7,
                ..light(5, 1, &[White])
            },
        ];
        let half = |color| Shine { level: 50, color };
        let shines = [
            (1, half([0, 0, 0])),
            (2, half([255, 100, 0])),
            (3, half([255, 155, 55])),
            (4, Shine::FULL),
        ];
        let all = values(&lights, &shines.into());
        let one = &all[&1];
        assert_eq!(one[0], 128);
        assert_eq!(one[9..12], [128, 50, 0]);
        // A brightness of its own leaves the color whole; white takes over.
        assert_eq!(one[19..25], [200, 128, 200, 100, 0, 55]);
        // What is past the end is left out.
        assert_eq!(one[510..], [255, 255]);
        // Off, but its universe is there.
        assert_eq!(all[&7][0], 0);
        let white = values(&lights, &[(5, half([0, 0, 0]))].into());
        assert_eq!(white[&7][0], 128);
        // A fixed channel stays when the light is off.
        assert_eq!(white[&1][19..21], [200, 0]);
    }

    #[test]
    fn lights_that_share_channels_are_found() {
        let one = light(1, 1, KINDS[3]);
        assert_eq!(one.last(), 4);
        assert!(one.overlaps(&light(2, 4, KINDS[0])));
        assert!(!one.overlaps(&light(2, 5, KINDS[0])));
        let elsewhere = Light {
            universe: 2,
            ..one.clone()
        };
        assert!(!one.overlaps(&elsewhere));
    }
}
