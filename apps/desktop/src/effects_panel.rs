//! The Sound screen's right side: the equalizer, compressor and limiter of
//! one strip or mix, while that add-on is on.

use std::{cell::Cell, rc::Rc};

use gpui::{
    Bounds, Context, DispatchPhase, Div, FontWeight, HitboxBehavior, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, Stateful, canvas, div, point,
    prelude::*, px,
};
use lucerna_core::effects::{Band, Compressor, Effects, Equalizer, Limiter};
use lucerna_media::effects::response;
use lucerna_storage::settings::Settings;

use crate::{
    designer::line,
    language::{t, tf},
    metronome::add_on,
    operator::OperatorWindow,
    present::info,
    scrollbar::Scrolls,
    sound_screen::Channel,
    theme,
    ui::{heading, icon_button, push_button, switch},
};

const PANEL: f32 = 360.0;
const CURVE_HEIGHT: f32 = 170.0;
/// How much of a gain the curve's picture has room for, up and down.
const CURVE_GAIN: f32 = 18.0;
/// A handle on the curve is grabbed this close to it.
const REACH: f32 = 14.0;

/// What of the panel is open and being dragged.
#[derive(Default)]
pub(crate) struct EffectsPanel {
    /// Whose effects it shows.
    pub(crate) channel: Option<Channel>,
    /// The band whose numbers show.
    band: usize,
    /// Whether that band's handle is being dragged.
    dragging: Rc<Cell<bool>>,
}

/// The effects of a strip or mix.
pub(crate) fn effects_of(channel: Channel, settings: &Settings) -> Effects {
    use lucerna_media::SourceKind::{Audio, Click, Video, Web};
    match channel {
        Channel::Source(Video) => settings.strips.video.effects,
        Channel::Source(Audio) => settings.strips.audio.effects,
        Channel::Source(Web) => settings.strips.web.effects,
        Channel::Source(Click) => settings.strips.click.effects,
        Channel::Mix(0) => settings.main_effects,
        Channel::Mix(index) => settings.mix(index - 1).effects,
    }
}

fn effects_mut(channel: Channel, settings: &mut Settings) -> &mut Effects {
    use lucerna_media::SourceKind::{Audio, Click, Video, Web};
    match channel {
        Channel::Source(Video) => &mut settings.strips.video.effects,
        Channel::Source(Audio) => &mut settings.strips.audio.effects,
        Channel::Source(Web) => &mut settings.strips.web.effects,
        Channel::Source(Click) => &mut settings.strips.click.effects,
        Channel::Mix(0) => &mut settings.main_effects,
        Channel::Mix(index) => &mut settings.mix_mut(index - 1).effects,
    }
}

/// Where a pitch is on the curve, from 0 to 1: each octave is as wide as
/// the next.
fn place(frequency: f32) -> f32 {
    (frequency / 20.0).ln() / 1000f32.ln()
}

fn frequency_at(place: f32) -> f32 {
    20.0 * 1000f32.powf(place.clamp(0.0, 1.0))
}

/// Steps that suit a pitch: 5 Hz down low, 500 Hz up high.
fn step_at(frequency: f32) -> f32 {
    match frequency {
        ..200.0 => 5.0,
        ..1000.0 => 20.0,
        ..5000.0 => 100.0,
        _ => 500.0,
    }
}

fn to_step(value: f32, step: f32) -> f32 {
    (value / step).round() * step
}

/// "+3 dB".
fn decibels(value: f32) -> String {
    let sign = match value {
        ..0.0 => "\u{2212}",
        0.0 => "",
        _ => "+",
    };
    format!("{sign}{} dB", value.abs())
}

/// Where a band's handle is within the curve.
fn handle(band: &Band, bounds: Bounds<Pixels>) -> Point<Pixels> {
    at(bounds, band.frequency, band.gain)
}

fn at(bounds: Bounds<Pixels>, frequency: f32, gain: f32) -> Point<Pixels> {
    let gain = gain.clamp(-CURVE_GAIN, CURVE_GAIN);
    bounds.origin
        + point(
            bounds.size.width * place(frequency),
            bounds.size.height * (0.5 - gain / CURVE_GAIN / 2.0),
        )
}

/// The band with its handle at a place on the curve.
fn moved(band: Band, to: Point<Pixels>, bounds: Bounds<Pixels>) -> Band {
    let inside = to - bounds.origin;
    let frequency = frequency_at(inside.x / bounds.size.width);
    let gain = (0.5 - inside.y / bounds.size.height) * 2.0 * CURVE_GAIN;
    Band {
        frequency: to_step(frequency, step_at(frequency)).clamp(20.0, 20_000.0),
        gain: to_step(gain, 0.5).clamp(*Band::GAINS.start(), *Band::GAINS.end()),
        ..band
    }
}

/// The band whose handle is nearest, if one is near enough to grab.
fn grabbed(equalizer: &Equalizer, from: Point<Pixels>, bounds: Bounds<Pixels>) -> Option<usize> {
    let far = |band: &Band| (handle(band, bounds) - from).magnitude() as f32;
    let bands = equalizer.bands.iter().enumerate();
    bands
        .map(|(i, band)| (i, far(band)))
        .filter(|(_, far)| *far <= REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

impl OperatorWindow {
    /// Changes the effects of a strip or mix, and saves them.
    fn change_effects(
        &mut self,
        channel: Channel,
        change: impl FnOnce(&mut Effects),
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    let effects = effects_mut(channel, s);
                    change(effects);
                    *effects = effects.within_limits();
                },
                cx,
            )
        });
        cx.notify();
    }

    /// A number of the effects, changed with − and + or by typing.
    fn effect_number(
        &self,
        id: &str,
        (channel, value, step): (Channel, f32, f32),
        shown: String,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Effects, f32) + 'static,
    ) -> Div {
        let id = format!("effect-{id}-{}", channel.number());
        self.stepper(id, (value, step), shown, cx, move |this, value, cx| {
            this.change_effects(channel, |e| set(e, value), cx)
        })
    }

    /// A part's name and switch.
    fn effect_head(
        &self,
        name: &'static str,
        about: &'static str,
        (channel, on): (Channel, bool),
        cx: &mut Context<Self>,
        turn: impl Fn(&mut Effects) + 'static,
    ) -> Div {
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(heading(name))
            .child(info(name, about))
            .child(div().flex_1())
            .child(
                switch(
                    format!("effect-{name}"),
                    if on { t("On") } else { t("Off") },
                    on,
                )
                .on_click(
                    cx.listener(move |this, _, _, cx| this.change_effects(channel, &turn, cx)),
                ),
            )
    }

    /// The settings of the strip or mix whose Effects button was clicked.
    pub(crate) fn effects_panel(
        &self,
        settings: &Settings,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let channel = self.effects.channel.filter(|channel| {
            settings.effects
                && match channel {
                    Channel::Source(kind) => {
                        crate::metronome::sources(settings).any(|k| k == *kind)
                    }
                    Channel::Mix(index) => settings.mix_on(*index),
                }
        })?;
        let effects = effects_of(channel, settings);
        let down = self
            .media
            .read(cx)
            .mixer()
            .map_or(0.0, |m| m.turned_down(channel.meter()));
        Some(
            div()
                .id("effects-panel")
                .w(px(PANEL))
                .flex_none()
                .h_full()
                .flex()
                .flex_col()
                .bg(theme::deep_navy())
                .border_l_1()
                .border_color(theme::line())
                .scrolls("effects-panel")
                .child(
                    part()
                        .flex_row()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tf("Effects on {}", &[&channel.name(settings)])),
                        )
                        .child(info(
                            "effects-info",
                            t("They work in this order, before the fader."),
                        ))
                        .child(
                            icon_button("effects-close", "x", t("Close"), false, true).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.effects.channel = None;
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .child(self.equalizer_part(channel, &effects.equalizer, cx))
                .child(self.compressor_part(channel, &effects.compressor, cx))
                .child(self.limiter_part(channel, &effects.limiter, cx))
                .child(
                    part().child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_size(px(12.0))
                            .text_color(theme::mist())
                            .child(t("Turned down now"))
                            .child(info(
                                "effects-down",
                                t("How much the compressor and the limiter are making the \
                                   sound quieter at this moment."),
                            ))
                            .child(div().flex_1())
                            .child(down_bar(down))
                            .child(
                                div()
                                    .w(px(48.0))
                                    .text_right()
                                    .child(format!("{down:.1} dB")),
                            ),
                    ),
                ),
        )
    }

    fn equalizer_part(
        &self,
        channel: Channel,
        equalizer: &Equalizer,
        cx: &mut Context<Self>,
    ) -> Div {
        let picked = self.effects.band.min(3);
        let band = equalizer.bands[picked];
        let mut bands = div().flex().gap_1();
        let names = [t("Low"), t("Low mid"), t("High mid"), t("High")];
        for (i, name) in names.into_iter().enumerate() {
            bands = bands.child(
                push_button(format!("effect-band-{i}"), None, name, i == picked).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.effects.band = i;
                        cx.notify();
                    }),
                ),
            );
        }
        let low_cut = equalizer.low_cut;
        let has_low_cut = low_cut > 0.0;
        part()
            .child(self.effect_head(
                t("Equalizer"),
                t(
                    "Makes low, middle or high sounds louder or quieter. Drag a dot: left and \
                     right picks which sounds, up and down how loud. Double-click a dot to put it \
                     back in the middle.",
                ),
                (channel, equalizer.on),
                cx,
                |e| e.equalizer.on ^= true,
            ))
            .child(self.curve(channel, *equalizer, cx))
            .child(bands)
            .child(line(
                t("Frequency"),
                self.effect_number(
                    &format!("frequency-{picked}"),
                    (channel, band.frequency, step_at(band.frequency)),
                    format!("{} Hz", band.frequency),
                    cx,
                    move |e, value| e.equalizer.bands[picked].frequency = value.round(),
                ),
            ))
            .child(line(
                t("Level"),
                self.effect_number(
                    &format!("gain-{picked}"),
                    (channel, band.gain, 0.5),
                    decibels(band.gain),
                    cx,
                    move |e, value| e.equalizer.bands[picked].gain = value,
                ),
            ))
            // The outer bands reach to the end: they have no width.
            .when(picked == 1 || picked == 2, |d| {
                d.child(line(
                    t("Narrowness (Q)"),
                    self.effect_number(
                        &format!("sharpness-{picked}"),
                        (channel, band.sharpness, 0.1),
                        format!("{:.1}", band.sharpness),
                        cx,
                        move |e, value| {
                            e.equalizer.bands[picked].sharpness = to_step(value, 0.1);
                        },
                    ),
                ))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        switch("effect-low-cut", t("Low cut"), has_low_cut).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.change_effects(
                                    channel,
                                    |e| {
                                        e.equalizer.low_cut = if has_low_cut { 0.0 } else { 80.0 };
                                    },
                                    cx,
                                )
                            },
                        )),
                    )
                    .child(info(
                        "effect-low-cut-info",
                        t("Takes out rumble and handling noise: everything lower than this."),
                    ))
                    .child(div().flex_1())
                    .when(has_low_cut, |d| {
                        d.child(self.effect_number(
                            "low-cut",
                            (channel, low_cut, 5.0),
                            format!("{low_cut} Hz"),
                            cx,
                            |e, value| e.equalizer.low_cut = value.round().max(20.0),
                        ))
                    }),
            )
            .child(
                div().flex().child(
                    push_button(
                        "effect-flat",
                        Some("rotate-ccw"),
                        t("Reset equalizer"),
                        false,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_effects(
                            channel,
                            |e| {
                                e.equalizer = Equalizer {
                                    on: e.equalizer.on,
                                    ..Equalizer::default()
                                }
                            },
                            cx,
                        )
                    })),
                ),
            )
    }

    /// The equalizer's curve, with a dot to drag for each band.
    fn curve(&self, channel: Channel, equalizer: Equalizer, cx: &mut Context<Self>) -> Div {
        let picked = self.effects.band.min(3);
        let color = if equalizer.on {
            theme::warm_gold()
        } else {
            theme::slate()
        };
        let settings = self.settings.clone();
        let dragging = self.effects.dragging.clone();
        let me = cx.entity().downgrade();
        let mut grid = div()
            .relative()
            .w_full()
            .h(px(CURVE_HEIGHT))
            .rounded_sm()
            .border_1()
            .border_color(theme::line())
            .bg(theme::midnight_navy());
        for (frequency, name) in [(100.0, "100"), (1000.0, "1k"), (10_000.0, "10k")] {
            grid = grid.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(gpui::relative(place(frequency)))
                    .border_l_1()
                    .border_color(theme::line())
                    .pl(px(3.0))
                    .flex()
                    .items_end()
                    .text_size(px(10.0))
                    .text_color(theme::slate())
                    .child(name),
            );
        }
        for gain in [-12.0, 0.0, 12.0] {
            grid = grid.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(gpui::relative(0.5 - gain / CURVE_GAIN / 2.0))
                    .border_t_1()
                    .border_color(theme::line())
                    .pl(px(3.0))
                    .text_size(px(10.0))
                    .text_color(theme::slate())
                    .child(decibels(gain)),
            );
        }
        grid.child(
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |bounds, hitbox, window, _| {
                    window.set_cursor_style(gpui::CursorStyle::PointingHand, &hitbox);
                    let mut path = PathBuilder::stroke(px(2.0));
                    let points = f32::from(bounds.size.width / 2.0).max(1.0) as usize;
                    for i in 0..=points {
                        let frequency = frequency_at(i as f32 / points as f32);
                        let gain = response(&equalizer, frequency.into()) as f32;
                        let to = at(bounds, frequency, gain);
                        if i == 0 {
                            path.move_to(to);
                        } else {
                            path.line_to(to);
                        }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                    for (i, band) in equalizer.bands.iter().enumerate() {
                        let half = px(if i == picked { 7.0 } else { 5.0 });
                        let middle = handle(band, bounds);
                        window.paint_quad(gpui::quad(
                            Bounds::centered_at(middle, gpui::size(half * 2.0, half * 2.0)),
                            half,
                            if i == picked { color } else { theme::raised() },
                            px(2.0),
                            color,
                            gpui::BorderStyle::Solid,
                        ));
                    }
                    // The band moves at once and is saved when let go.
                    let preview = {
                        let settings = settings.clone();
                        move |i: usize, band: Band, cx: &mut gpui::App| {
                            settings.update(cx, |s, cx| {
                                s.preview(|s| effects_mut(channel, s).equalizer.bands[i] = band, cx)
                            });
                        }
                    };
                    let let_go = {
                        let dragging = dragging.clone();
                        move |cx: &mut gpui::App| {
                            dragging.set(false);
                            settings.update(cx, |s, cx| {
                                s.save();
                                cx.notify();
                            });
                        }
                    };
                    let (down, set, save) = (dragging.clone(), preview.clone(), let_go.clone());
                    window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble
                            || e.button != MouseButton::Left
                            || !hitbox.is_hovered(window)
                        {
                            return;
                        }
                        let Some(i) = grabbed(&equalizer, e.position, bounds) else {
                            return;
                        };
                        cx.stop_propagation();
                        let _ = me.update(cx, |this, cx| {
                            this.effects.band = i;
                            cx.notify();
                        });
                        if e.click_count >= 2 {
                            let band = equalizer.bands[i];
                            set(i, Band { gain: 0.0, ..band }, cx);
                            save(cx);
                        } else {
                            down.set(true);
                        }
                    });
                    let (moving, save) = (dragging.clone(), let_go.clone());
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase != DispatchPhase::Bubble || !moving.get() {
                            return;
                        }
                        if e.pressed_button == Some(MouseButton::Left) {
                            let band = moved(equalizer.bands[picked], e.position, bounds);
                            preview(picked, band, cx);
                        } else {
                            // The button came up outside the window.
                            save(cx);
                        }
                    });
                    window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble
                            && e.button == MouseButton::Left
                            && dragging.get()
                        {
                            let_go(cx);
                        }
                    });
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }

    fn compressor_part(&self, channel: Channel, c: &Compressor, cx: &mut Context<Self>) -> Div {
        part()
            .child(self.effect_head(
                t("Compressor"),
                t(
                    "Makes loud moments quieter, so speech and music stay more even. Then raise \
                     everything with Gain after.",
                ),
                (channel, c.on),
                cx,
                |e| e.compressor.on ^= true,
            ))
            .child(line(
                t("Starts at (threshold)"),
                self.effect_number(
                    "threshold",
                    (channel, c.threshold, 1.0),
                    decibels(c.threshold),
                    cx,
                    |e, value| {
                        // Typed without its minus, it still means below 0.
                        e.compressor.threshold = -value.abs();
                    },
                ),
            ))
            .child(line(
                t("Strength (ratio)"),
                self.effect_number(
                    "ratio",
                    (channel, c.ratio, 0.5),
                    format!("{} : 1", c.ratio),
                    cx,
                    |e, value| e.compressor.ratio = value,
                ),
            ))
            .child(line(
                t("Turns down within (attack)"),
                self.effect_number(
                    "attack",
                    (channel, c.attack, if c.attack < 20.0 { 1.0 } else { 5.0 }),
                    format!("{} ms", c.attack),
                    cx,
                    |e, value| e.compressor.attack = value,
                ),
            ))
            .child(line(
                t("Lets go within (release)"),
                self.effect_number(
                    "release",
                    (channel, c.release, 20.0),
                    format!("{} ms", c.release),
                    cx,
                    |e, value| e.compressor.release = value,
                ),
            ))
            .child(line(
                t("Gain after"),
                self.effect_number(
                    "gain",
                    (channel, c.gain, 0.5),
                    decibels(c.gain),
                    cx,
                    |e, value| e.compressor.gain = value,
                ),
            ))
    }

    fn limiter_part(&self, channel: Channel, limiter: &Limiter, cx: &mut Context<Self>) -> Div {
        part()
            .child(self.effect_head(
                t("Limiter"),
                t("Lets nothing get louder than this. On Main or a recording it stops distortion."),
                (channel, limiter.on),
                cx,
                |e| e.limiter.on ^= true,
            ))
            .child(line(
                t("Never louder than"),
                self.effect_number(
                    "ceiling",
                    (channel, limiter.ceiling, 0.5),
                    decibels(limiter.ceiling),
                    cx,
                    |e, value| e.limiter.ceiling = -value.abs(),
                ),
            ))
    }

    /// The card of the audio effects in the add-ons.
    pub(crate) fn effects_card(&self, cx: &mut Context<Self>) -> Div {
        let on = self.settings.read(cx).get().effects;
        add_on(
            "sliders-horizontal",
            t("Audio effects"),
            t(
                "An equalizer, a compressor and a limiter for each strip and mix. It adds an \
                 Effects button to each of them on the Sound screen.",
            ),
            switch("add-on-effects", if on { t("On") } else { t("Off") }, on).on_click(
                cx.listener(|this, _, _, cx| {
                    if this.may_set_up(cx) {
                        this.settings
                            .update(cx, |s, cx| s.update(|s| s.effects ^= true, cx));
                        cx.notify();
                    }
                }),
            ),
        )
    }
}

/// A part of the panel.
fn part() -> Div {
    div()
        .flex_none()
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .border_b_1()
        .border_color(theme::line())
}

/// How much is turned down, to 20 dB.
fn down_bar(down: f64) -> Div {
    div()
        .w(px(110.0))
        .h(px(8.0))
        .rounded_sm()
        .overflow_hidden()
        .bg(theme::midnight_navy())
        .child(
            div()
                .h_full()
                .w(gpui::relative((down / 20.0).clamp(0.0, 1.0) as f32))
                .bg(theme::warm_gold()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    fn picture() -> Bounds<Pixels> {
        Bounds::new(point(px(100.0), px(50.0)), size(px(300.0), px(180.0)))
    }

    #[test]
    fn dots_follow_the_pointer_in_even_steps() {
        let bounds = picture();
        let band = Equalizer::default().bands[1];
        let on_1000 = moved(band, at(bounds, 1000.0, 6.0), bounds);
        assert_eq!((on_1000.frequency, on_1000.gain), (1000.0, 6.0));
        assert_eq!(on_1000.sharpness, band.sharpness);
        // Far outside, it stops at its limits.
        let corner = moved(band, point(px(0.0), px(9000.0)), bounds);
        assert_eq!((corner.frequency, corner.gain), (20.0, -15.0));
        let steps = moved(band, at(bounds, 3333.0, 1.3), bounds);
        assert_eq!((steps.frequency, steps.gain), (3300.0, 1.5));
    }

    #[test]
    fn only_a_dot_close_by_is_grabbed() {
        let (bounds, equalizer) = (picture(), Equalizer::default());
        let on = |i: usize| handle(&equalizer.bands[i], bounds);
        assert_eq!(grabbed(&equalizer, on(2), bounds), Some(2));
        let beside = on(2) + point(px(6.0), px(6.0));
        assert_eq!(grabbed(&equalizer, beside, bounds), Some(2));
        let away = on(2) + point(px(0.0), px(40.0));
        assert_eq!(grabbed(&equalizer, away, bounds), None);
    }

    #[test]
    fn levels_have_signs() {
        assert_eq!(decibels(-3.5), "\u{2212}3.5 dB");
        assert_eq!(decibels(0.0), "0 dB");
        assert_eq!(decibels(12.0), "+12 dB");
    }
}
