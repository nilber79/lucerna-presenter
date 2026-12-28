//! Snow, rain, confetti and other small things that move over or behind a
//! slide. Where each one is follows from the time alone, so every screen
//! shows the same picture and nothing has to be kept between frames.

use serde::{Deserialize, Serialize};

use crate::Color;

/// What moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectKind {
    /// Flakes that drift down.
    #[default]
    Snow,
    /// Streaks that fall fast.
    Rain,
    /// Colored paper that flutters down.
    Confetti,
    /// Sparks that rise and go out.
    Embers,
    /// Clear bubbles that rise.
    Bubbles,
    /// Large soft spots that drift slowly.
    LightSpots,
    /// Points that twinkle and stay in place.
    Stars,
}

impl EffectKind {
    /// Every kind, in the order menus have them.
    pub const ALL: [EffectKind; 7] = [
        EffectKind::Snow,
        EffectKind::Rain,
        EffectKind::Confetti,
        EffectKind::Embers,
        EffectKind::Bubbles,
        EffectKind::LightSpots,
        EffectKind::Stars,
    ];

    /// How many there are at an amount of 1, over a whole slide.
    fn most(self) -> f32 {
        match self {
            EffectKind::Snow => 400.0,
            EffectKind::Rain => 400.0,
            EffectKind::Confetti => 300.0,
            EffectKind::Embers => 240.0,
            EffectKind::Bubbles => 90.0,
            EffectKind::LightSpots => 60.0,
            EffectKind::Stars => 400.0,
        }
    }

    /// The color it has unless another was picked. Confetti has several.
    pub fn color(self) -> Option<Color> {
        Some(match self {
            EffectKind::Snow | EffectKind::Bubbles | EffectKind::Stars => Color::WHITE,
            EffectKind::Rain => Color::rgb(176, 204, 236),
            EffectKind::Embers => Color::rgb(255, 146, 46),
            EffectKind::LightSpots => Color::rgb(255, 206, 128),
            EffectKind::Confetti => return None,
        })
    }
}

/// The colors of confetti.
const PAPER: [Color; 6] = [
    Color::rgb(245, 166, 35),
    Color::rgb(232, 76, 90),
    Color::rgb(74, 158, 255),
    Color::rgb(76, 200, 132),
    Color::rgb(178, 112, 240),
    Color::rgb(250, 222, 90),
];

/// An effect on a slide or overlay, and how it is set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effect {
    /// What moves.
    pub kind: EffectKind,
    /// How many there are, from 0 to 1.
    pub amount: f32,
    /// How large they are; 1 is their usual size.
    pub size: f32,
    /// How fast they move; 1 is their usual speed.
    pub speed: f32,
    /// How solid they are, from 0 to 1.
    pub opacity: f32,
    /// Their color, if not their usual one.
    pub color: Option<Color>,
}

impl Effect {
    /// One as it starts out.
    pub fn new(kind: EffectKind) -> Self {
        Effect {
            kind,
            amount: 0.4,
            size: 1.0,
            speed: 1.0,
            opacity: 1.0,
            color: None,
        }
    }
}

/// One of the small things: a rounded box, as shares of the height of the
/// effect's box, measured from its top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Particle {
    /// Its middle, across.
    pub x: f32,
    /// Its middle, down.
    pub y: f32,
    /// How wide it is.
    pub width: f32,
    /// How high it is.
    pub height: f32,
    /// How round its corners are.
    pub corner: f32,
    /// How soft its edge is.
    pub blur: f32,
    /// If it is only a ring: how thick that is.
    pub ring: Option<f32>,
    /// Its color, and how solid it is.
    pub color: Color,
}

/// A number from 0 to 1 that is always the same for the same `n` and `salt`.
fn chance(n: u32, salt: u32) -> f32 {
    let mut h = n
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add(salt.wrapping_mul(0x85EB_CA6B));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    h as f32 / u32::MAX as f32
}

/// A swing from -1 to 1 that takes `period` seconds, started at `phase`.
fn swing(seconds: f64, period: f32, phase: f32) -> f32 {
    let turn = (seconds / f64::from(period) + f64::from(phase)).fract();
    (turn * std::f64::consts::TAU).sin() as f32
}

impl Effect {
    /// Everything there is at a time, in a box `aspect` times as wide as it
    /// is high, on a slide `whole` times as high as the box.
    pub fn particles(&self, seconds: f64, aspect: f32, whole: f32) -> Vec<Particle> {
        let aspect = aspect.clamp(0.01, 100.0);
        // As many for the same room, in a small box as on the whole slide.
        let room = (aspect / (16.0 / 9.0)) / (whole * whole).max(1.0);
        let many = self.kind.most() * self.amount.clamp(0.0, 1.0) * room.min(3.0);
        let seconds = seconds * f64::from(self.speed.clamp(0.0, 10.0));
        (0..many.ceil() as u32)
            .filter_map(|n| self.particle(n, seconds, aspect, whole.max(1.0)))
            .collect()
    }

    fn particle(&self, n: u32, seconds: f64, aspect: f32, whole: f32) -> Option<Particle> {
        // How near it is: near ones are larger and faster.
        let near = chance(n, 1);
        let scale = self.size.clamp(0.1, 10.0) * whole;
        // Falls `rate` heights in a second and starts over at the top, at
        // another place each time. Gives how far it is, across and down.
        let falls = |rate: f32, margin: f32| {
            let gone = seconds * f64::from(rate * whole) / f64::from(1.0 + 2.0 * margin)
                + f64::from(chance(n, 2));
            let round = gone.floor() as i64 as u32;
            let x = chance(n.wrapping_add(round.wrapping_mul(7919)), 3);
            let down = gone.fract() as f32 * (1.0 + 2.0 * margin) - margin;
            (x * aspect, down)
        };
        let dot = |x: f32, y: f32, across: f32, blur: f32, solid: f32, color: Color| Particle {
            x,
            y,
            width: across,
            height: across,
            corner: across / 2.0,
            blur,
            ring: None,
            color: Color {
                a: (solid.clamp(0.0, 1.0) * self.opacity.clamp(0.0, 1.0) * f32::from(color.a))
                    .round() as u8,
                ..color
            },
        };
        let own = self.color.or(self.kind.color());
        let color = own.unwrap_or(PAPER[(chance(n, 4) * 5.99) as usize]);
        let made = match self.kind {
            EffectKind::Snow => {
                let across = (0.004 + 0.013 * near * near) * scale;
                let (x, y) = falls(0.05 + 0.1 * near, across);
                let sway = swing(seconds, 4.0 + 4.0 * chance(n, 5), chance(n, 6));
                let x = x + sway * 0.02 * whole;
                dot(x, y, across, across * 0.18, 0.45 + 0.5 * near, color)
            }
            EffectKind::Rain => {
                let long = (0.04 + 0.06 * near) * scale;
                let (x, y) = falls(1.1 + 0.9 * near, long);
                let wide = (0.0014 + 0.0016 * near) * scale;
                Particle {
                    height: long,
                    ..dot(x, y, wide, 0.0, 0.3 + 0.4 * near, color)
                }
            }
            EffectKind::Confetti => {
                let across = (0.014 + 0.018 * near) * scale;
                let (x, y) = falls(0.12 + 0.12 * near, across);
                let sway = swing(seconds, 2.0 + 2.0 * chance(n, 5), chance(n, 6));
                // Paper that turns over looks narrow, then wide again.
                let turned = swing(seconds, 0.9 + 1.3 * chance(n, 7), chance(n, 8));
                let light = 0.75 + 0.25 * turned;
                let shade = |c: u8| (f32::from(c) * light) as u8;
                Particle {
                    height: across * 0.65 * turned.abs().max(0.12),
                    // Some of it is round.
                    corner: if n.is_multiple_of(3) { across } else { 0.0 },
                    ..dot(
                        x + sway * 0.03 * whole,
                        y,
                        across,
                        0.0,
                        1.0,
                        Color {
                            r: shade(color.r),
                            g: shade(color.g),
                            b: shade(color.b),
                            a: color.a,
                        },
                    )
                }
            }
            EffectKind::Embers => {
                let across = (0.005 + 0.009 * near) * scale;
                let (x, down) = falls(0.08 + 0.14 * near, across);
                let sway = swing(seconds, 3.0 + 3.0 * chance(n, 5), chance(n, 6));
                let flicker = 0.75 + 0.25 * swing(seconds, 0.4 + 0.8 * chance(n, 7), chance(n, 8));
                // They go out on their way up, each at another height.
                let left = 1.0 - down / (0.45 + 0.6 * chance(n, 9));
                let y = 1.0 - down;
                let solid = (left * 2.2).clamp(0.0, 1.0) * flicker;
                dot(
                    x + sway * 0.03 * whole,
                    y,
                    across,
                    across * 0.3,
                    solid,
                    color,
                )
            }
            EffectKind::Bubbles => {
                let across = (0.02 + 0.06 * near * near) * scale;
                let (x, down) = falls(0.05 + 0.07 * near, across);
                let sway = swing(seconds, 3.0 + 3.0 * chance(n, 5), chance(n, 6));
                Particle {
                    ring: Some((across * 0.05).max(0.0015 * whole)),
                    ..dot(
                        x + sway * 0.015 * whole,
                        1.0 - down,
                        across,
                        0.0,
                        0.3 + 0.35 * near,
                        color,
                    )
                }
            }
            EffectKind::LightSpots => {
                let across = (0.06 + 0.16 * near) * scale;
                let x = chance(n, 3) * aspect
                    + swing(seconds, 24.0 + 20.0 * chance(n, 5), chance(n, 6)) * 0.12 * whole;
                let y = chance(n, 9)
                    + swing(seconds, 20.0 + 20.0 * chance(n, 7), chance(n, 8)) * 0.1 * whole;
                let glow = 0.5 + 0.5 * swing(seconds, 5.0 + 7.0 * chance(n, 10), chance(n, 11));
                dot(x, y, across, across * 0.12, 0.04 + 0.2 * glow, color)
            }
            EffectKind::Stars => {
                let across = (0.0028 + 0.0062 * near.powi(3)) * scale;
                let twinkle = 0.5 + 0.5 * swing(seconds, 2.0 + 5.0 * chance(n, 5), chance(n, 6));
                dot(
                    chance(n, 3) * aspect,
                    chance(n, 9),
                    across,
                    across * 0.2,
                    0.15 + 0.85 * twinkle * (0.4 + 0.6 * near),
                    color,
                )
            }
        };
        (made.color.a > 0).then_some(made)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_stays_near_its_box_however_long_it_runs() {
        for kind in EffectKind::ALL {
            let effect = Effect {
                amount: 1.0,
                ..Effect::new(kind)
            };
            for seconds in [0.0, 1.7, 3600.0, 1_000_000.0] {
                let all = effect.particles(seconds, 16.0 / 9.0, 1.0);
                assert!(all.len() > 20, "{kind:?} at {seconds}");
                for p in &all {
                    assert!((-0.2..=1.98).contains(&p.x), "{kind:?} {p:?}");
                    assert!((-0.2..=1.2).contains(&p.y), "{kind:?} {p:?}");
                    assert!(p.width > 0.0 && p.height > 0.0);
                }
            }
        }
    }

    #[test]
    fn they_move_smoothly_and_the_amount_counts() {
        let snow = Effect::new(EffectKind::Snow);
        let (a, b) = (
            snow.particles(100.0, 1.78, 1.0),
            snow.particles(100.0 + 1.0 / 60.0, 1.78, 1.0),
        );
        let near = |(a, b): &(&Particle, &Particle)| (a.y - b.y).abs() < 0.01;
        let calm = a.iter().zip(&b).filter(near).count();
        assert!(calm + 3 >= a.len(), "{calm} of {}", a.len());
        let none = Effect {
            amount: 0.0,
            ..snow
        };
        assert!(none.particles(1.0, 1.78, 1.0).is_empty());
        // A quarter of the slide has a quarter of the flakes, as large.
        let part = snow.particles(1.0, 1.78, 2.0);
        assert!((part.len() * 4).abs_diff(a.len()) <= 4);
    }
}
