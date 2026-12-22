//! The Sound screen: a mixing desk. One channel strip per kind of source
//! (Video, Web) and one per mix (Main, Mix 2, Mix 3), each with a fader you
//! drag, a level meter and a mute button. Below the desk: the live slide's
//! own trim and the sound timing.

use gpui::{
    App, Context, DispatchPhase, Div, ElementId, FontWeight, HitboxBehavior, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Stateful, canvas, div, prelude::*, px,
};
use lucerna_core::MediaRef;
use lucerna_media::{AudioDevice, MIXES, Meter, SourceKind};
use lucerna_storage::settings::Settings;

use crate::{
    operator::{OperatorWindow, action_button, note, small_label},
    present::tooltip_view,
    theme,
    ui::{float, push_button},
};

/// The fader's travel, top to bottom.
const FADER_HEIGHT: f32 = 200.0;
/// The fader knob's height.
const KNOB: f32 = 16.0;
const STRIP_WIDTH: f32 = 132.0;

/// One strip on the desk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Channel {
    /// Every source of one kind.
    Source(SourceKind),
    /// A mix: 0 is Main.
    Mix(usize),
}

impl Channel {
    /// A number for this strip, for element ids and the fader being dragged.
    pub(crate) fn number(self) -> usize {
        match self {
            Channel::Source(SourceKind::Video) => 0,
            Channel::Source(SourceKind::Web) => 1,
            Channel::Source(SourceKind::Audio) => 2,
            Channel::Mix(index) => 3 + index,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Channel::Source(kind) => kind.label(),
            Channel::Mix(index) => mix_name(index),
        }
    }

    /// Fader position (0–1) and mute.
    pub(crate) fn level(self, s: &Settings) -> (f64, bool) {
        match self {
            Channel::Source(SourceKind::Video) => (s.strips.video.volume, s.strips.video.muted),
            Channel::Source(SourceKind::Audio) => (s.strips.audio.volume, s.strips.audio.muted),
            Channel::Source(SourceKind::Web) => (s.strips.web.volume, s.strips.web.muted),
            Channel::Mix(0) => (s.volume, s.muted),
            Channel::Mix(index) => {
                let mix = s.mix(index - 1);
                (mix.volume, mix.muted)
            }
        }
    }

    fn set_volume(self, s: &mut Settings, volume: f64) {
        match self {
            Channel::Source(SourceKind::Video) => s.strips.video.volume = volume,
            Channel::Source(SourceKind::Audio) => s.strips.audio.volume = volume,
            Channel::Source(SourceKind::Web) => s.strips.web.volume = volume,
            Channel::Mix(0) => s.volume = volume,
            Channel::Mix(index) => s.mix_mut(index - 1).volume = volume,
        }
    }

    fn toggle_mute(self, s: &mut Settings) {
        match self {
            Channel::Source(SourceKind::Video) => s.strips.video.muted ^= true,
            Channel::Source(SourceKind::Audio) => s.strips.audio.muted ^= true,
            Channel::Source(SourceKind::Web) => s.strips.web.muted ^= true,
            Channel::Mix(0) => s.muted ^= true,
            Channel::Mix(index) => s.mix_mut(index - 1).muted ^= true,
        }
    }

    pub(crate) fn meter(self) -> Meter {
        match self {
            Channel::Source(kind) => Meter::Strip(kind),
            Channel::Mix(index) => Meter::Mix(index),
        }
    }
}

/// Which list on the desk is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SoundMenu {
    /// A mix's device list.
    Device(usize),
    /// A mix's channel pairs.
    Pair(usize),
}

impl OperatorWindow {
    /// The Sound screen.
    pub(crate) fn sound_screen(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let settings = self.settings.read(cx).get().clone();
        let media = self.media.read(cx);
        let has_mixer = media.mixer().is_some();
        let mpv = media.backend() == lucerna_media::Backend::Mpv;
        let listed = media.devices().map(<[AudioDevice]>::to_vec);

        let mut sources = div().flex().gap_2();
        for kind in SourceKind::ALL {
            sources = sources.child(self.strip(Channel::Source(kind), &settings, &listed, cx));
        }
        let mut mixes = div().flex().gap_2();
        for index in 0..MIXES {
            mixes = mixes.child(self.strip(Channel::Mix(index), &settings, &listed, cx));
        }
        let desk = div()
            .flex()
            .gap_6()
            .child(group("Sources", sources))
            .child(div().w(px(1.0)).bg(theme::line()))
            .child(group("Mixes", mixes));

        let mut warnings = div().flex().flex_col().gap_1();
        if !has_mixer {
            warnings = warnings.child(note(
                "The mixer didn't start, so sound plays straight to the Main device.",
            ));
        }
        if mpv {
            warnings = warnings.child(note(
                "The libmpv engine plays straight to the Main device, past the mixer. Choose GStreamer under Media to use the mixer.",
            ));
        }
        if listed.is_none() {
            warnings = warnings.child(note("Looking for audio devices…"));
        }

        div()
            .id("sound-page")
            .flex_1()
            .overflow_y_scroll()
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::mist())
                            .child("SOUND"),
                    )
                    .child(action_button(
                        "device-refresh",
                        "Look for devices again",
                        false,
                        {
                            let media = self.media.clone();
                            move |cx| media.update(cx, |m, cx| m.refresh_devices(cx))
                        },
                    )),
            )
            .child(warnings)
            .child(desk)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(self.trim_card(cx))
                    .child(self.timing_card(&settings)),
            )
    }

    /// One strip: name, what it is, meter and fader, level, mute, and its
    /// sends (a source) or device (a mix).
    fn strip(
        &self,
        channel: Channel,
        settings: &Settings,
        listed: &Option<Vec<AudioDevice>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let number = channel.number();
        let (volume, muted) = channel.level(settings);
        let enabled = match channel {
            Channel::Mix(index) if index > 0 => settings.mix(index - 1).enabled,
            _ => true,
        };

        let mut strip = div()
            .relative()
            .w(px(STRIP_WIDTH))
            .p_2()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(theme::line())
            .bg(theme::deep_navy())
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if enabled {
                        theme::soft_white()
                    } else {
                        theme::slate()
                    })
                    .child(channel.name()),
            );

        // What the strip is: the source kind, or the mix's device.
        match channel {
            Channel::Source(kind) => {
                strip = strip.child(
                    div()
                        .h(px(22.0))
                        .text_size(px(11.0))
                        .text_color(theme::mist())
                        .child(match kind {
                            SourceKind::Video => "Videos on slides",
                            SourceKind::Audio => "Playlists and sounds",
                            SourceKind::Web => "Pages on slides",
                        }),
                );
            }
            Channel::Mix(index) => {
                strip = strip.child(self.device_button(index, settings, listed, enabled, cx));
            }
        }

        if !enabled {
            // An extra mix that is off: only the switch to turn it on.
            let index = match channel {
                Channel::Mix(index) => index,
                Channel::Source(_) => 0,
            };
            return strip
                .child(
                    div()
                        .h(px(FADER_HEIGHT))
                        .flex()
                        .items_center()
                        .text_size(px(12.0))
                        .text_color(theme::slate())
                        .child("Off"),
                )
                .child(desk_button(
                    ElementId::Name(format!("mix-on-{index}").into()),
                    "Turn on",
                    false,
                    &format!("Play {} on its own device", mix_name(index)),
                    self.on_settings(move |s| s.mix_mut(index - 1).enabled = true),
                ));
        }

        strip = strip
            .child(self.fader_zone(channel, volume, muted, cx))
            .child(self.mute_button(channel, muted));

        match channel {
            Channel::Source(kind) => {
                let level = match kind {
                    SourceKind::Video => &settings.strips.video,
                    SourceKind::Audio => &settings.strips.audio,
                    SourceKind::Web => &settings.strips.web,
                };
                let mut sends = div().flex().gap_1();
                for index in 0..MIXES {
                    let on = level.sends_to(index);
                    sends = sends.child(
                        desk_button(
                            ElementId::Name(format!("send-{number}-{index}").into()),
                            short_mix_name(index),
                            on,
                            &if on {
                                format!(
                                    "{} plays in {}. Click to take it out.",
                                    kind.label(),
                                    mix_name(index)
                                )
                            } else {
                                format!(
                                    "{} isn't in {}. Click to add it.",
                                    kind.label(),
                                    mix_name(index)
                                )
                            },
                            self.on_settings(move |s| {
                                let strip = match kind {
                                    SourceKind::Video => &mut s.strips.video,
                                    SourceKind::Audio => &mut s.strips.audio,
                                    SourceKind::Web => &mut s.strips.web,
                                };
                                strip.set_send(index, !on);
                            }),
                        )
                        .flex_1(),
                    );
                }
                strip = strip.child(small_label("Plays in")).child(sends.w_full());
            }
            Channel::Mix(index) => {
                strip = strip.child(self.pair_button(index, settings, listed, cx));
                let missing = if index == 0 {
                    self.media.read(cx).device_missing()
                } else {
                    self.media.read(cx).mix_device_missing(index - 1)
                };
                if missing {
                    strip = strip.child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme::gold_light())
                            .child("Device unplugged: playing on the system default"),
                    );
                }
                if index > 0 {
                    strip = strip.child(desk_button(
                        ElementId::Name(format!("mix-off-{index}").into()),
                        "Turn off",
                        false,
                        &format!("Stop playing {}", mix_name(index)),
                        self.on_settings(move |s| s.mix_mut(index - 1).enabled = false),
                    ));
                }
            }
        }
        strip
    }

    /// A fader: click or drag anywhere on it. It moves the sound at once
    /// and saves when you let go.
    fn fader(&self, channel: Channel, volume: f64) -> Div {
        let number = channel.number();
        let travel = FADER_HEIGHT - KNOB;
        let fill = position(volume) as f32 * travel;
        let knob_top = travel - fill;
        let dragging = self.fader_drag.get().is_some_and(|g| g.strip == number);

        div()
            .relative()
            .w(px(30.0))
            .h(px(FADER_HEIGHT))
            // The slot.
            .child(
                div()
                    .absolute()
                    .left(px(13.0))
                    .top(px(KNOB / 2.0))
                    .w(px(4.0))
                    .h(px(travel))
                    .rounded_sm()
                    .bg(theme::midnight_navy()),
            )
            .child(
                div()
                    .absolute()
                    .left(px(13.0))
                    .bottom(px(KNOB / 2.0))
                    .w(px(4.0))
                    .h(px(fill))
                    .rounded_sm()
                    .bg(theme::slate()),
            )
            // The scale: +10, 0, -10, -30 and -60 dB.
            .children(MARKS.iter().map(|(at, name)| {
                let top = KNOB / 2.0 + (1.0 - *at as f32) * travel;
                div()
                    .absolute()
                    .left(px(6.0))
                    .top(px(top))
                    .w(px(18.0))
                    .h(px(1.0))
                    .bg(if *name == "0" {
                        theme::mist()
                    } else {
                        theme::line_strong()
                    })
            }))
            .children(MARKS.iter().map(|(at, name)| {
                div()
                    .absolute()
                    .left(px(33.0))
                    .top(px(KNOB / 2.0 + (1.0 - *at as f32) * travel - 7.0))
                    .text_size(px(10.0))
                    .text_color(theme::slate())
                    .whitespace_nowrap()
                    .child(*name)
            }))
            // The knob.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(knob_top))
                    .w(px(30.0))
                    .h(px(KNOB))
                    .rounded_sm()
                    .border_1()
                    .border_color(if dragging {
                        theme::warm_gold()
                    } else {
                        theme::gold_light()
                    })
                    .bg(theme::raised())
                    .child(
                        div()
                            .mt(px(6.0))
                            .mx(px(4.0))
                            .h(px(2.0))
                            .bg(theme::warm_gold()),
                    ),
            )
    }

    /// Where a fader is grabbed: the whole fader area of a strip. Dragging
    /// moves the fader by as much as the pointer moves, so a click alone
    /// never makes it jump; a double-click puts it back to 0 dB.
    fn grab_area(&self, channel: Channel, volume: f64) -> impl IntoElement {
        let number = channel.number();
        let settings = self.settings.clone();
        let drag = self.fader_drag.clone();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.set_cursor_style(gpui::CursorStyle::ResizeUpDown, &hitbox);
                let set = move |value: f64, done: bool, cx: &mut App| {
                    settings.update(cx, |s, cx| {
                        if done {
                            s.save();
                            cx.notify();
                        } else {
                            s.preview(|s| channel.set_volume(s, value), cx);
                        }
                    });
                };
                let set_down = set.clone();
                let drag_down = drag.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble
                        || e.button != MouseButton::Left
                        || !hitbox.is_hovered(window)
                    {
                        return;
                    }
                    cx.stop_propagation();
                    if e.click_count >= 2 {
                        drag_down.set(None);
                        set_down(1.0, false, cx);
                        set_down(1.0, true, cx);
                        return;
                    }
                    drag_down.set(Some(Grab {
                        strip: number,
                        start_y: f32::from(e.position.y),
                        start: volume,
                    }));
                    set_down(volume, false, cx);
                });
                let set_move = set.clone();
                let drag_move = drag.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    let Some(grab) = drag_move.get().filter(|g| g.strip == number) else {
                        return;
                    };
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    if e.pressed_button == Some(MouseButton::Left) {
                        set_move(grab.value_at(f32::from(e.position.y)), false, cx);
                    } else {
                        // The button came up outside the window.
                        drag_move.set(None);
                        set_move(0.0, true, cx);
                    }
                });
                let drag_up = drag.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase != DispatchPhase::Bubble
                        || e.button != MouseButton::Left
                        || !drag_up.get().is_some_and(|g| g.strip == number)
                    {
                        return;
                    }
                    drag_up.set(None);
                    set(0.0, true, cx);
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// A mix's device, as a button that opens the device list.
    fn device_button(
        &self,
        index: usize,
        settings: &Settings,
        listed: &Option<Vec<AudioDevice>>,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let (device, device_name) = mix_device(settings, index);
        let label = match (&device, device_name) {
            (None, _) => "System default".to_string(),
            (Some(_), Some(name)) => name,
            (Some(id), None) => id.clone(),
        };
        let open = self.sound_menu == Some(SoundMenu::Device(index));
        let mut wrap = div().relative().w_full().child(
            div()
                .id(ElementId::Name(format!("mix-device-{index}").into()))
                .h(px(22.0))
                .w_full()
                .px_1()
                .flex()
                .items_center()
                .gap_1()
                .rounded_sm()
                .border_1()
                .border_color(theme::line())
                .text_size(px(11.0))
                .text_color(if enabled {
                    theme::mist()
                } else {
                    theme::slate()
                })
                .cursor_pointer()
                .hover(|s| s.border_color(theme::gold_light()))
                .tooltip(move |_, cx| {
                    tooltip_view(
                        format!("Choose the device {} plays on", mix_name(index)),
                        cx,
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_sound_menu(SoundMenu::Device(index), cx);
                }))
                .child(div().flex_1().min_w_0().truncate().child(label))
                .child(div().text_size(px(10.0)).child("\u{25be}")),
        );
        if open {
            let mut choices = vec![(None, None, "System default".to_string())];
            for candidate in listed.iter().flatten() {
                choices.push((
                    Some(candidate.id.clone()),
                    Some(candidate.name.clone()),
                    candidate.name.clone(),
                ));
            }
            let mut menu = menu_box("sound-device-menu", 260.0);
            for (number, (id, name, label)) in choices.into_iter().enumerate() {
                let chosen = id == device;
                menu = menu.child(
                    menu_row(
                        ElementId::Name(format!("sound-device-{index}-{number}").into()),
                        label,
                        chosen,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sound_menu = None;
                        let (id, name) = (id.clone(), name.clone());
                        this.settings.update(cx, |s, cx| {
                            s.update(|s| set_mix_device(s, index, id, name), cx)
                        });
                        cx.notify();
                    })),
                );
            }
            wrap = wrap.child(gpui::deferred(menu).with_priority(1));
        }
        wrap
    }

    /// A mix's channel pair on a device with more than two outputs.
    fn pair_button(
        &self,
        index: usize,
        settings: &Settings,
        listed: &Option<Vec<AudioDevice>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let (device, _) = mix_device(settings, index);
        let channels = listed
            .iter()
            .flatten()
            .find(|candidate| device.as_deref() == Some(candidate.id.as_str()))
            .map_or(2, |candidate| candidate.channels);
        if channels <= 2 {
            return div();
        }
        let pair = if index == 0 {
            settings.channel_pair
        } else {
            settings.mix(index - 1).channel_pair
        };
        let open = self.sound_menu == Some(SoundMenu::Pair(index));
        let mut wrap = div().relative().w_full().child(
            div()
                .id(ElementId::Name(format!("mix-pair-{index}").into()))
                .w_full()
                .px_1()
                .flex()
                .justify_between()
                .rounded_sm()
                .border_1()
                .border_color(theme::line())
                .text_size(px(11.0))
                .text_color(theme::mist())
                .cursor_pointer()
                .hover(|s| s.border_color(theme::gold_light()))
                .tooltip(move |_, cx| {
                    tooltip_view(
                        format!(
                            "Which two of the device's outputs {} plays on",
                            mix_name(index)
                        ),
                        cx,
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_sound_menu(SoundMenu::Pair(index), cx);
                }))
                .child(format!("Outputs {}", pair_label(pair)))
                .child("\u{25be}"),
        );
        if open {
            let mut menu = menu_box("sound-pair-menu", 120.0);
            for choice in 0..channels / 2 {
                menu = menu.child(
                    menu_row(
                        ElementId::Name(format!("sound-pair-{index}-{choice}").into()),
                        format!("Outputs {}", pair_label(choice)),
                        choice == pair,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sound_menu = None;
                        this.settings.update(cx, |s, cx| {
                            s.update(
                                |s| {
                                    if index == 0 {
                                        s.channel_pair = choice;
                                    } else {
                                        s.mix_mut(index - 1).channel_pair = choice;
                                    }
                                },
                                cx,
                            )
                        });
                        cx.notify();
                    })),
                );
            }
            wrap = wrap.child(gpui::deferred(menu).with_priority(1));
        }
        wrap
    }

    fn toggle_sound_menu(&mut self, menu: SoundMenu, cx: &mut Context<Self>) {
        self.sound_menu = if self.sound_menu == Some(menu) {
            None
        } else {
            Some(menu)
        };
        cx.notify();
    }

    /// The live slide's video or page: its own trim, saved with the run of
    /// show.
    fn trim_card(&self, cx: &mut Context<Self>) -> Div {
        let snapshot = self.live.read(cx).snapshot();
        let background = snapshot
            .current_slide()
            .and_then(|slide| slide.background.clone());
        let replaced = self.media.read(cx).replacement(cx).is_some();
        let mut card = card("This slide's sound");
        match (snapshot.cursor, background, replaced) {
            (Some(cursor), Some(background), false) => {
                let trim = background.trim_db;
                let set = |trim_db: i32| {
                    let document = self.document.clone();
                    move |cx: &mut App| {
                        document.update(cx, |d, cx| d.set_trim(cursor, trim_db, cx));
                    }
                };
                card = card
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(40.0)).child("Trim"))
                            .child(action_button(
                                "trim-down",
                                "−",
                                false,
                                set((trim - 1).max(MediaRef::TRIM_MIN_DB)),
                            ))
                            .child(
                                div()
                                    .w(px(48.0))
                                    .text_center()
                                    .text_size(px(12.0))
                                    .child(trim_label(trim)),
                            )
                            .child(action_button(
                                "trim-up",
                                "+",
                                false,
                                set((trim + 1).min(MediaRef::TRIM_MAX_DB)),
                            ))
                            .child(action_button("trim-reset", "0 dB", trim == 0, set(0))),
                    )
                    .child(small_label(
                        "Only this slide's video or page, before its strip. Saved with the run of show.",
                    ));
            }
            (_, _, true) => {
                card = card.child(small_label(
                    "A video played with Play now has no trim. Make it a slide's background to give it one.",
                ));
            }
            _ => {
                card = card.child(small_label("The live slide has no video or page."));
            }
        }
        card
    }

    /// Lines the sound up with the picture on this computer's screens.
    fn timing_card(&self, settings: &Settings) -> Div {
        let delay = settings.sound_delay_ms;
        let timing = if delay == 0 {
            "Sound on time".to_string()
        } else if delay > 0 {
            format!("Sound {delay} ms later")
        } else {
            format!("Sound {} ms earlier", -delay)
        };
        card("Timing")
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(action_button(
                        "delay-down",
                        "−",
                        false,
                        self.on_settings(|s| s.sound_delay_ms = (s.sound_delay_ms - 10).max(-500)),
                    ))
                    .child(div().w(px(150.0)).text_center().child(timing))
                    .child(action_button(
                        "delay-up",
                        "+",
                        false,
                        self.on_settings(|s| s.sound_delay_ms = (s.sound_delay_ms + 10).min(500)),
                    )),
            )
            .child(small_label(
                "Play a test video: if the beep comes before the flash, press +; after it, press −.",
            ))
    }
}

/// A fader being dragged: which strip, where the pointer went down and
/// the fader position then.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Grab {
    strip: usize,
    start_y: f32,
    start: f64,
}

impl Grab {
    /// The fader position with the pointer at `y`.
    fn value_at(self, y: f32) -> f64 {
        let moved = f64::from((self.start_y - y) / (FADER_HEIGHT - KNOB));
        volume_at((position(self.start) + moved).clamp(0.0, 1.0))
    }
}

/// Marks beside a fader: the place on its travel and the level there.
const MARKS: [(f64, &str); 5] = [
    (1.0, "+10"),
    (0.75, "0"),
    (0.5, "\u{2212}10"),
    (0.25, "\u{2212}30"),
    (0.0625, "\u{2212}60"),
];

/// Where a fader sits for a volume, from 0 (bottom) to 1 (top). The scale
/// is the usual one on mixing desks: most of the travel covers the levels
/// used most, with 0 dB at three quarters and +10 dB at the top.
fn position(volume: f64) -> f64 {
    if volume <= 0.0 {
        return 0.0;
    }
    let db = 60.0 * volume.log10();
    let at = if db >= -10.0 {
        (db + 30.0) / 40.0
    } else if db >= -30.0 {
        (db + 50.0) / 80.0
    } else if db >= -60.0 {
        (db + 70.0) / 160.0
    } else {
        (db + 90.0) / 480.0
    };
    at.clamp(0.0, 1.0)
}

/// The volume (as heard, 1 is 0 dB) for a fader's place on its travel, in
/// steps of a tenth of a dB.
fn volume_at(position: f64) -> f64 {
    if position <= 0.0 {
        return 0.0;
    }
    let db = if position >= 0.5 {
        40.0 * position - 30.0
    } else if position >= 0.25 {
        80.0 * position - 50.0
    } else if position >= 0.0625 {
        160.0 * position - 70.0
    } else {
        480.0 * position - 90.0
    };
    10f64.powf((db * 10.0).round() / 600.0)
}

/// A volume in dB, as the operator reads it.
fn level_label(volume: f64) -> String {
    if volume <= 0.0 {
        return "\u{2212}\u{221e} dB".into();
    }
    let db = 60.0 * volume.log10();
    let shown = if db.abs() < 10.0 {
        (db * 10.0).round() / 10.0
    } else {
        db.round()
    };
    if shown == 0.0 {
        "0 dB".into()
    } else if shown > 0.0 {
        format!("+{shown} dB")
    } else {
        format!("\u{2212}{} dB", -shown)
    }
}

/// A tall level meter: −60 dB at the bottom, 0 dB at the top. Gold from
/// −18 dB, red from −6 dB.
fn meter(peak: Option<f64>) -> Div {
    let peak = peak.unwrap_or(f64::NEG_INFINITY);
    let fill = ((peak + 60.0) / 60.0).clamp(0.0, 1.0) as f32;
    let color = if peak > -6.0 {
        gpui::hsla(0.0, 0.75, 0.55, 1.0)
    } else if peak > -18.0 {
        theme::warm_gold()
    } else {
        theme::meter_green()
    };
    div()
        .relative()
        .w(px(8.0))
        .h(px(FADER_HEIGHT))
        .rounded_sm()
        .bg(theme::midnight_navy())
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .w_full()
                .h(px(FADER_HEIGHT * fill))
                .rounded_sm()
                .bg(color),
        )
}

impl OperatorWindow {
    /// A strip without its routing: name, meter, fader, level and mute.
    fn small_strip(&self, channel: Channel, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get().clone();
        let (volume, muted) = channel.level(&settings);
        div()
            .w(px(92.0))
            .flex_none()
            .p_2()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(theme::line())
            .bg(theme::deep_navy())
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(13.0))
                    .child(channel.name()),
            )
            .child(self.fader_zone(channel, volume, muted, cx))
            .child(self.mute_button(channel, muted))
    }

    /// One strip's fader, over its meter at the bottom of Present.
    pub(crate) fn fader_popover(&self, channel: Channel, cx: &mut Context<Self>) -> Div {
        // Meters sit in a row from the right: the speaker button, then one
        // meter each.
        let from_right = 3usize.saturating_sub(match channel {
            Channel::Source(kind) => SourceKind::ALL.iter().position(|k| *k == kind).unwrap_or(0),
            Channel::Mix(_) => 3,
        });
        float()
            .bottom(px(58.0))
            .right(px(62.0 + from_right as f32 * crate::present::METER_STEP))
            .p_2()
            .child(self.small_strip(channel, cx))
    }

    /// Every strip in small, as on the Sound screen.
    pub(crate) fn mixer_popover(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get().clone();
        let mut strips = div().flex().gap_2();
        for kind in SourceKind::ALL {
            strips = strips.child(self.small_strip(Channel::Source(kind), cx));
        }
        strips = strips.child(div().w(px(1.0)).bg(theme::line_strong()));
        for index in 0..MIXES {
            if index == 0 || settings.mix(index - 1).enabled {
                strips = strips.child(self.small_strip(Channel::Mix(index), cx));
            }
        }
        float()
            .bottom(px(58.0))
            .right(px(12.0))
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .child(strips)
            .child(
                push_button(
                    "open-sound",
                    Some("sliders-horizontal"),
                    "Open Sound screen",
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ui.popover = None;
                    this.screen = crate::operator::Screen::Sound;
                    cx.notify();
                })),
            )
    }

    /// The part of a strip that is dragged: meter, fader and level.
    fn fader_zone(
        &self,
        channel: Channel,
        volume: f64,
        muted: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let peak = self
            .media
            .read(cx)
            .mixer()
            .and_then(|m| m.peak(channel.meter()));
        div()
            .id(ElementId::Name(
                format!("fader-zone-{}", channel.number()).into(),
            ))
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .tooltip(|_, cx| {
                tooltip_view(
                    "Drag up or down to set the level. Double-click for 0 dB.".into(),
                    cx,
                )
            })
            .child(
                div()
                    .pr(px(20.0))
                    .flex()
                    .gap_2()
                    .child(meter(peak))
                    .child(self.fader(channel, volume)),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(if muted {
                        theme::slate()
                    } else {
                        theme::soft_white()
                    })
                    .child(level_label(volume)),
            )
            .child(self.grab_area(channel, volume))
    }

    fn mute_button(&self, channel: Channel, muted: bool) -> Stateful<Div> {
        desk_button(
            ElementId::Name(format!("mute-{}", channel.number()).into()),
            if muted { "Muted" } else { "Mute" },
            muted,
            &if muted {
                format!("Let {} be heard again", channel.name())
            } else {
                format!("Silence {} without moving its fader", channel.name())
            },
            self.on_settings(move |s| channel.toggle_mute(s)),
        )
    }
}

fn group(title: &'static str, strips: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_size(px(11.0))
                .text_color(theme::slate())
                .child(title.to_uppercase()),
        )
        .child(strips)
}

fn card(title: &'static str) -> Div {
    div()
        .w(px(380.0))
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .rounded_md()
        .border_1()
        .border_color(theme::line())
        .bg(theme::deep_navy())
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
}

/// A small button on the desk with a tooltip that says what it does.
fn desk_button(
    id: ElementId,
    label: &'static str,
    on: bool,
    tip: &str,
    run: impl Fn(&mut App) + 'static,
) -> Stateful<Div> {
    let tip = tip.to_string();
    div()
        .id(id)
        .w_full()
        .py(px(2.0))
        .flex()
        .justify_center()
        .rounded_sm()
        .border_1()
        .border_color(if on {
            theme::warm_gold()
        } else {
            theme::slate()
        })
        .bg(if on {
            theme::warm_gold()
        } else {
            theme::deep_navy()
        })
        .text_color(if on {
            theme::ink()
        } else {
            theme::soft_white()
        })
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|s| s.border_color(theme::gold_light()))
        .tooltip(move |_, cx| tooltip_view(tip.clone(), cx))
        .on_click(move |_, _, cx| run(cx))
        .child(label)
}

fn menu_box(id: &'static str, width: f32) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .top(px(26.0))
        .left_0()
        .w(px(width))
        .py_1()
        .rounded_md()
        .bg(theme::raised())
        .border_1()
        .border_color(theme::line_strong())
        .shadow_lg()
        .occlude()
}

fn menu_row(id: ElementId, label: String, chosen: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .py_1()
        .text_size(px(12.0))
        .text_color(if chosen {
            theme::warm_gold()
        } else {
            theme::soft_white()
        })
        .cursor_pointer()
        .hover(|s| s.bg(theme::line()))
        .child(label)
}

fn mix_device(settings: &Settings, index: usize) -> (Option<String>, Option<String>) {
    if index == 0 {
        (
            settings.audio_device.clone(),
            settings.audio_device_name.clone(),
        )
    } else {
        let mix = settings.mix(index - 1);
        (mix.device, mix.device_name)
    }
}

/// Plays a mix on another device; another device starts on its first pair
/// of outputs.
fn set_mix_device(s: &mut Settings, index: usize, id: Option<String>, name: Option<String>) {
    if index == 0 {
        if s.audio_device != id {
            s.channel_pair = 0;
        }
        s.audio_device = id;
        s.audio_device_name = name;
    } else {
        let mix = s.mix_mut(index - 1);
        if mix.device != id {
            mix.channel_pair = 0;
        }
        mix.device = id;
        mix.device_name = name;
    }
}

pub(crate) fn mix_name(index: usize) -> &'static str {
    match index {
        0 => "Main",
        1 => "Mix 2",
        2 => "Mix 3",
        _ => "Mix",
    }
}

fn short_mix_name(index: usize) -> &'static str {
    match index {
        0 => "Main",
        1 => "2",
        2 => "3",
        _ => "?",
    }
}

/// A trim for the operator: "0 dB", "+3 dB", "−6 dB".
fn trim_label(trim_db: i32) -> String {
    match trim_db {
        0 => "0 dB".into(),
        db if db > 0 => format!("+{db} dB"),
        db => format!("−{} dB", -db),
    }
}

/// A pair of device outputs: pair 0 is "1–2".
fn pair_label(pair: u32) -> String {
    format!("{}–{}", pair * 2 + 1, pair * 2 + 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_read_in_db() {
        assert_eq!(level_label(1.0), "0 dB");
        assert_eq!(level_label(0.0), "\u{2212}\u{221e} dB");
        assert_eq!(level_label(0.5), "\u{2212}18 dB");
        assert_eq!(level_label(lucerna_media::MAX_VOLUME), "+10 dB");
    }

    #[test]
    fn the_fader_scale_is_a_mixing_desks() {
        for (at, db) in [(1.0, 10.0), (0.75, 0.0), (0.5, -10.0), (0.25, -30.0)] {
            let volume = volume_at(at);
            assert!((60.0 * volume.log10() - db).abs() < 0.01, "{at}");
            assert!((position(volume) - at).abs() < 0.001, "{at}");
        }
        assert_eq!(volume_at(0.0), 0.0);
        assert_eq!(position(0.0), 0.0);
    }

    #[test]
    fn a_grab_moves_by_the_pointer_not_to_it() {
        let grab = Grab {
            strip: 0,
            start_y: 300.0,
            start: 1.0,
        };
        assert_eq!(grab.value_at(300.0), 1.0);
        let quarter = (FADER_HEIGHT - KNOB) / 4.0;
        assert_eq!(level_label(grab.value_at(300.0 + quarter)), "\u{2212}10 dB");
        assert_eq!(level_label(grab.value_at(0.0)), "+10 dB");
        assert_eq!(grab.value_at(900.0), 0.0);
    }

    #[test]
    fn channels_have_distinct_numbers() {
        let mut numbers: Vec<usize> = SourceKind::ALL
            .iter()
            .map(|&k| Channel::Source(k).number())
            .chain((0..MIXES).map(|i| Channel::Mix(i).number()))
            .collect();
        numbers.sort_unstable();
        numbers.dedup();
        assert_eq!(numbers.len(), SourceKind::ALL.len() + MIXES);
    }
}
