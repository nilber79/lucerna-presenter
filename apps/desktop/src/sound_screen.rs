//! The Sound screen: a mixing desk. One channel strip per kind of source
//! (Video, Web) and one per mix (Main and those you add), each with a fader you
//! drag, a level meter and a mute button. Below the desk: the live slide's
//! own trim and the sound timing.

use crate::language::{t, tf};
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
    scrollbar::Scrolls,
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
            Channel::Source(SourceKind::Click) => 3,
            Channel::Mix(index) => 4 + index,
        }
    }

    pub(crate) fn name(self, s: &Settings) -> String {
        match self {
            Channel::Source(kind) => t(kind.label()).to_string(),
            Channel::Mix(index) => s.mix_name(index),
        }
    }

    /// Fader position (0–1) and mute.
    pub(crate) fn level(self, s: &Settings) -> (f64, bool) {
        match self {
            Channel::Source(SourceKind::Video) => (s.strips.video.volume, s.strips.video.muted),
            Channel::Source(SourceKind::Audio) => (s.strips.audio.volume, s.strips.audio.muted),
            Channel::Source(SourceKind::Web) => (s.strips.web.volume, s.strips.web.muted),
            Channel::Source(SourceKind::Click) => (s.strips.click.volume, s.strips.click.muted),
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
            Channel::Source(SourceKind::Click) => s.strips.click.volume = volume,
            Channel::Mix(0) => s.volume = volume,
            Channel::Mix(index) => s.mix_mut(index - 1).volume = volume,
        }
    }

    fn toggle_mute(self, s: &mut Settings) {
        match self {
            Channel::Source(SourceKind::Video) => s.strips.video.muted ^= true,
            Channel::Source(SourceKind::Audio) => s.strips.audio.muted ^= true,
            Channel::Source(SourceKind::Web) => s.strips.web.muted ^= true,
            Channel::Source(SourceKind::Click) => s.strips.click.muted ^= true,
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
    pub(crate) fn sound_screen(&mut self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get().clone();
        let media = self.media.read(cx);
        let has_mixer = media.mixer().is_some();
        let listed = media.devices().map(<[AudioDevice]>::to_vec);

        let mut sources = div().flex().gap_2();
        for kind in crate::metronome::sources(&settings) {
            sources = sources.child(self.strip(Channel::Source(kind), &settings, &listed, cx));
        }
        let mut mixes = div().flex().gap_2();
        for index in (0..MIXES).filter(|index| settings.mix_on(*index)) {
            mixes = mixes.child(self.strip(Channel::Mix(index), &settings, &listed, cx));
        }
        let full = (0..MIXES).all(|index| settings.mix_on(index));
        let desk = div()
            .flex()
            .gap_6()
            .child(group(crate::ui::heading(t("Sources")), sources))
            .child(div().w(px(1.0)).bg(theme::line()))
            .child(group(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(crate::ui::heading(t("Mixes")))
                    .child(crate::present::info(
                        "mixes-info",
                        t(
                            "A mix is one set of sound for one place, such as the room or a \
                         recording, on its own device. Under each source, pick the mixes it \
                         plays in. Click a mix\u{2019}s name to change it.",
                        ),
                    ))
                    .child(div().flex_1())
                    .when(!full, |d| {
                        d.child(
                            push_button("add-mix", Some("plus"), t("Add mix"), false).on_click({
                                let add = self.on_settings(|s| s.add_mix(MIXES));
                                move |_, _, cx| add(cx)
                            }),
                        )
                    }),
                mixes,
            ));

        let mut warnings = div().flex().flex_col().gap_1();
        if !has_mixer {
            warnings = warnings.child(note(t(
                "The mixer didn't start, so sound plays straight to the Main device.",
            )));
        }
        if listed.is_none() {
            warnings = warnings.child(note(t("Looking for audio devices…")));
        }

        let page = div()
            .id("sound-page")
            .flex_1()
            .min_w_0()
            .h_full()
            .scrolls("sound-page")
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
                        crate::outputs_screen::title(
                            t("Sound"),
                            t("How loud each kind of sound is, and which devices it plays on."),
                        )
                        .flex_1(),
                    )
                    .child(
                        crate::ui::push_button(
                            "device-refresh",
                            Some("refresh-cw"),
                            t("Look for devices again"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.media.update(cx, |m, cx| m.refresh_devices(cx))
                        })),
                    ),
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
            );
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(page)
            .children(self.effects_panel(&settings, cx))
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
        let (volume, muted) = channel.level(settings);
        let title = match channel {
            Channel::Source(_) => channel.name(settings).into_any_element(),
            Channel::Mix(index) => self.field(
                crate::ui::Field::MixName(index),
                &settings.mix_name(index),
                t("Name"),
                cx,
            ),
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
            .border_color(
                if settings.effects && self.effects.channel == Some(channel) {
                    theme::warm_gold()
                } else {
                    theme::line()
                },
            )
            .bg(theme::deep_navy())
            .child(
                div()
                    .max_w_full()
                    .flex()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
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
                            SourceKind::Video => t("Videos on slides"),
                            SourceKind::Audio => t("Playlists and sounds"),
                            SourceKind::Web => t("Pages on slides"),
                            SourceKind::Click => t("For the musicians"),
                        }),
                );
            }
            Channel::Mix(index) => {
                strip = strip.child(self.device_button(index, settings, listed, cx));
            }
        }

        strip = strip
            .child(self.fader_zone(channel, volume, muted, cx))
            .child(self.mute_button(channel, settings, muted));
        if settings.effects {
            strip = strip.child(self.effects_button(channel, settings, cx));
        }

        match channel {
            Channel::Source(kind) => {
                strip = strip.child(self.sends(kind, STRIP_WIDTH - 18.0, settings));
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
                            .text_color(theme::soft_gold())
                            .child(t("Device unplugged: playing on the system default")),
                    );
                }
                if index > 0 {
                    strip = strip.child(self.delete_button(
                        format!("mix-remove-{index}"),
                        t("Remove this mix"),
                        cx,
                        move |this, cx| {
                            this.settings
                                .update(cx, |s, cx| s.update(|s| s.remove_mix(index), cx));
                        },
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
                        theme::soft_gold()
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
        cx: &mut Context<Self>,
    ) -> Div {
        let mix = settings.mix_name(index);
        let (device, device_name) = mix_device(settings, index);
        let label = match (&device, device_name) {
            (None, _) => t("System default").to_string(),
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
                .text_color(theme::mist())
                .cursor_pointer()
                .hover(|s| s.border_color(theme::mist()))
                .tooltip(move |_, cx| {
                    tooltip_view(tf("Choose the device {mix} plays on", &[&mix]), cx)
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_sound_menu(SoundMenu::Device(index), cx);
                }))
                .child(div().flex_1().min_w_0().truncate().child(label))
                .child(div().text_size(px(10.0)).child("\u{25be}")),
        );
        if open {
            let mut choices = vec![(None, None, t("System default").to_string())];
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
        let mix = settings.mix_name(index);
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
                .hover(|s| s.border_color(theme::mist()))
                .tooltip(move |_, cx| {
                    tooltip_view(
                        tf("Which two of the device's outputs {mix} plays on", &[&mix]),
                        cx,
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_sound_menu(SoundMenu::Pair(index), cx);
                }))
                .child(tf("Outputs {}", &[&pair_label(pair)]))
                .child("\u{25be}"),
        );
        if open {
            let mut menu = menu_box("sound-pair-menu", 120.0);
            for choice in 0..channels / 2 {
                menu = menu.child(
                    menu_row(
                        ElementId::Name(format!("sound-pair-{index}-{choice}").into()),
                        tf("Outputs {}", &[&pair_label(choice)]),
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
        let mut card = card(
            t("This slide's sound"),
            t(
                "Sets only this slide's video or page louder or quieter, before its strip. It is \
             saved with the run of show.",
            ),
        );
        match (snapshot.shown_cursor(), background, replaced) {
            (Some(cursor), Some(background), false) => {
                let trim = background.trim_db;
                let set = |trim_db: i32| {
                    let document = self.document.clone();
                    move |cx: &mut App| {
                        document.update(cx, |d, cx| d.set_trim(cursor, trim_db, cx));
                    }
                };
                card = card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().w(px(40.0)).child(t("Trim")))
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
                        .child(action_button("trim-reset", t("0 dB"), trim == 0, set(0))),
                );
            }
            (_, _, true) => {
                card = card.child(small_label(
                    t("A video played with Play now has no trim. Make it a slide's background to give it one."),
                ));
            }
            _ => {
                card = card.child(small_label(t("The live slide has no video or page.")));
            }
        }
        card
    }

    /// Lines the sound up with the picture on this computer's screens.
    fn timing_card(&self, settings: &Settings) -> Div {
        let delay = settings.sound_delay_ms;
        let timing = if delay == 0 {
            t("Sound on time").to_string()
        } else if delay > 0 {
            tf("Sound {delay} ms later", &[&delay])
        } else {
            tf("Sound {} ms earlier", &[&(-delay)])
        };
        card(
            t("Timing"),
            t("Play a test video: if the beep comes before the flash, press +. If it comes after, \
             press \u{2212}."),
        )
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
        return t("\u{2212}\u{221e} dB").into();
    }
    let db = 60.0 * volume.log10();
    let shown = if db.abs() < 10.0 {
        (db * 10.0).round() / 10.0
    } else {
        db.round()
    };
    if shown == 0.0 {
        t("0 dB").into()
    } else if shown > 0.0 {
        tf("+{shown} dB", &[&shown])
    } else {
        tf("\u{2212}{} dB", &[&(-shown)])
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
    /// Which mixes a source goes to, under their heading.
    fn sends(&self, kind: SourceKind, width: f32, settings: &Settings) -> Div {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(small_label(t("Output To")))
            .child(self.send_buttons(kind, width, settings))
    }

    /// Which mixes a source goes to, one button each.
    pub(crate) fn send_buttons(&self, kind: SourceKind, width: f32, settings: &Settings) -> Div {
        let level = match kind {
            SourceKind::Video => &settings.strips.video,
            SourceKind::Audio => &settings.strips.audio,
            SourceKind::Web => &settings.strips.web,
            SourceKind::Click => &settings.strips.click,
        };
        let number = Channel::Source(kind).number();
        let mut row = div().w(px(width)).flex().flex_wrap().gap_1();
        for index in (0..MIXES).filter(|index| settings.mix_on(*index)) {
            let on = level.sends_to(index);
            let mix = settings.mix_name(index);
            row = row.child(
                desk_button(
                    ElementId::Name(format!("send-{number}-{index}").into()),
                    mix.clone(),
                    on,
                    &if on {
                        tf(
                            "{} goes to {mix}. Click to take it out.",
                            &[&t(kind.label()), &mix],
                        )
                    } else {
                        tf(
                            "{} doesn't go to {mix}. Click to add it.",
                            &[&t(kind.label()), &mix],
                        )
                    },
                    self.on_settings(move |s| {
                        let strip = match kind {
                            SourceKind::Video => &mut s.strips.video,
                            SourceKind::Audio => &mut s.strips.audio,
                            SourceKind::Web => &mut s.strips.web,
                            SourceKind::Click => &mut s.strips.click,
                        };
                        strip.set_send(index, !on);
                    }),
                )
                .w(px((width - 4.0) / 2.0)),
            );
        }
        row
    }

    /// A strip as the Mixer in Present shows it: a source with where it goes,
    /// a mix without its device.
    fn small_strip(&self, channel: Channel, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get().clone();
        let (volume, muted) = channel.level(&settings);
        div()
            .w(px(match channel {
                Channel::Source(_) => 132.0,
                Channel::Mix(_) => 92.0,
            }))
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
                    .max_w_full()
                    .truncate()
                    .child(channel.name(&settings)),
            )
            .child(self.fader_zone(channel, volume, muted, cx))
            .child(self.mute_button(channel, &settings, muted))
            .children(match channel {
                Channel::Source(kind) => Some(self.sends(kind, 114.0, &settings)),
                Channel::Mix(_) => None,
            })
    }

    /// Every strip in small, as on the Sound screen.
    pub(crate) fn mixer_popover(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get().clone();
        let mut strips = div().flex().gap_2();
        for kind in crate::metronome::sources(&settings) {
            strips = strips.child(self.small_strip(Channel::Source(kind), cx));
        }
        strips = strips.child(div().w(px(1.0)).bg(theme::line_strong()));
        for index in 0..MIXES {
            if settings.mix_on(index) {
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
                    t("Open Sound screen"),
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
                    t("Drag up or down to set the level. Double-click for 0 dB.").into(),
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

    /// Opens a strip's effects at the right. It is lit while one is on.
    fn effects_button(
        &self,
        channel: Channel,
        settings: &Settings,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let me = cx.entity().downgrade();
        desk_button(
            ElementId::Name(format!("effects-{}", channel.number()).into()),
            t("Effects"),
            crate::effects_panel::effects_of(channel, settings).is_on(),
            &tf(
                "Equalizer, compressor and limiter of {}",
                &[&channel.name(settings)],
            ),
            move |cx| {
                let _ = me.update(cx, |this, cx| {
                    let open = this.effects.channel == Some(channel);
                    this.effects.channel = (!open).then_some(channel);
                    cx.notify();
                });
            },
        )
    }

    fn mute_button(&self, channel: Channel, settings: &Settings, muted: bool) -> Stateful<Div> {
        desk_button(
            ElementId::Name(format!("mute-{}", channel.number()).into()),
            if muted { t("Muted") } else { t("Mute") },
            muted,
            &if muted {
                tf("Let {} be heard again", &[&channel.name(settings)])
            } else {
                tf(
                    "Silence {} without moving its fader",
                    &[&channel.name(settings)],
                )
            },
            self.on_settings(move |s| channel.toggle_mute(s)),
        )
    }
}

fn group(title: Div, strips: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(title.h(px(34.0)).flex().items_center())
        .child(strips)
}

fn card(title: &'static str, about: &'static str) -> Div {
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
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(crate::present::info(title, about)),
        )
}

/// A small button on the desk with a tooltip that says what it does.
fn desk_button(
    id: ElementId,
    label: impl Into<gpui::SharedString>,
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
        .hover(|s| s.border_color(theme::mist()))
        .tooltip(move |_, cx| tooltip_view(tip.clone(), cx))
        .on_click(move |_, _, cx| run(cx))
        .child(div().px_1().truncate().child(label.into()))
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

/// A trim for the operator: "0 dB", "+3 dB", "−6 dB".
fn trim_label(trim_db: i32) -> String {
    match trim_db {
        0 => t("0 dB").into(),
        db if db > 0 => tf("+{db} dB", &[&db]),
        db => tf("−{} dB", &[&(-db)]),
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
