//! The metronome: a click for the musicians on its own strip of the mixer,
//! its button among the sounds in Present, and the page in Setup that turns add-ons on.

use crate::language::{t, tf};
use std::time::{Duration, Instant};

use gpui::{
    Context, Div, Entity, FontWeight, MouseButton, Stateful, Subscription, Task, div, prelude::*,
    px,
};
use lucerna_media::{Beat, Click, MIXES, SourceKind};
use lucerna_storage::settings::{MetronomeSetting, Right, Settings};

use crate::{
    feed::Way,
    icons::icon,
    library_lists::listing,
    library_screen::page,
    live::Live,
    media::Media,
    operator::OperatorWindow,
    present::{info, tooltip_view},
    settings::AppSettings,
    sound_pads::{pad_frame, pad_icon},
    theme,
    ui::{choice, context_line, context_row, detail, push_button, switch},
};

/// How often the beat shown is looked at.
const TICK: Duration = Duration::from_millis(25);

/// Taps further apart than this start a new count.
const TAP_PAUSE: Duration = Duration::from_secs(2);

/// How many of the last taps count.
const TAPS: usize = 8;

/// What clicks, by the settings.
fn beat(s: &MetronomeSetting) -> Beat {
    Beat {
        tempo: within(s.tempo),
        bar: s.bar.max(1),
        accent: s.accent,
        split: s.split.max(1),
    }
}

/// `tempo`, as slow or fast as it can go.
fn within(tempo: u32) -> u32 {
    tempo.clamp(
        *MetronomeSetting::TEMPOS.start(),
        *MetronomeSetting::TEMPOS.end(),
    )
}

/// The tempo of taps this far apart, from the first to the last of `count`.
fn tapped(apart: Duration, count: usize) -> Option<u32> {
    if count < 2 || apart.is_zero() {
        return None;
    }
    let beats = (count - 1) as f64;
    Some(within((beats * 60.0 / apart.as_secs_f64()).round() as u32))
}

/// The kinds of sound the desk shows: all but an add-on that is off.
pub(crate) fn sources(settings: &Settings) -> impl Iterator<Item = SourceKind> {
    let on = settings.metronome.on;
    SourceKind::ALL
        .into_iter()
        .filter(move |kind| on || *kind != SourceKind::Click)
}

/// Plays the metronome.
pub struct Metronome {
    media: Entity<Media>,
    live: Entity<Live>,
    settings: Entity<AppSettings>,
    click: Option<Click>,
    taps: Vec<Instant>,
    /// Whether its settings are open under the sound buttons.
    open: bool,
    /// The row on the screens and its song's tempo, as last taken.
    song: Option<(usize, Option<u32>)>,
    _tick: Task<()>,
    _watch: [Subscription; 2],
}

impl Metronome {
    pub fn new(
        media: Entity<Media>,
        live: Entity<Live>,
        settings: Entity<AppSettings>,
        cx: &mut Context<Self>,
    ) -> Self {
        let watch = [
            cx.observe(&settings, |this, _, cx| this.follow_settings(cx)),
            cx.observe(&live, |this, _, cx| this.follow_song(cx)),
        ];
        Self {
            media,
            live,
            settings,
            click: None,
            taps: Vec::new(),
            open: false,
            song: None,
            _tick: Task::ready(()),
            _watch: watch,
        }
    }

    /// Whether it clicks.
    pub fn running(&self) -> bool {
        self.click.is_some()
    }

    /// The beat in the bar, from 0, while it clicks.
    fn now(&self) -> Option<u32> {
        self.click.as_ref().map(Click::now)
    }

    /// Starts or stops it. Says what went wrong, if anything did.
    pub fn run(&mut self, on: bool, cx: &mut Context<Self>) -> Option<String> {
        if !on {
            self.click = None;
            self._tick = Task::ready(());
            cx.notify();
            return None;
        }
        let settings = self.settings.read(cx).get();
        if !settings.metronome.on {
            return Some(t("Add the metronome in Present, Sounds, first.").into());
        }
        if self.running() {
            return None;
        }
        let heard = heard_in(settings);
        let beat = beat(&settings.metronome);
        let started = match self.media.read(cx).mixer() {
            Some(mixer) => Click::start(mixer, beat).map_err(|e| e.to_string()),
            None => Err(t("the mixer isn\u{2019}t running").into()),
        };
        match started {
            Ok(click) => self.click = Some(click),
            Err(problem) => {
                return Some(tf(
                    "The metronome can\u{2019}t play: {problem}",
                    &[&problem],
                ));
            }
        }
        // The window is drawn again on every beat, not all the time.
        self._tick = cx.spawn(async move |this, cx| {
            let mut shown = None;
            loop {
                cx.background_executor().timer(TICK).await;
                let going = this.update(cx, |this, cx| {
                    if this.now() != shown {
                        shown = this.now();
                        cx.notify();
                    }
                });
                if going.is_err() {
                    break;
                }
            }
        });
        cx.notify();
        heard
            .is_empty()
            .then(|| t("The metronome runs, but isn\u{2019}t sent to any mix yet.").into())
    }

    fn follow_settings(&mut self, cx: &mut Context<Self>) {
        let setting = &self.settings.read(cx).get().metronome;
        if !setting.on {
            if self.running() {
                self.run(false, cx);
            }
        } else if let Some(click) = &self.click {
            click.set(beat(setting));
        }
    }

    /// Takes the tempo of a song that comes on the screens.
    fn follow_song(&mut self, cx: &mut Context<Self>) {
        let setting = &self.settings.read(cx).get().metronome;
        if !setting.on || !setting.follow {
            self.song = None;
            return;
        }
        let snapshot = self.live.read(cx).snapshot();
        let Some(row) = snapshot.shown_cursor().map(|c| c.item) else {
            return;
        };
        let beats = snapshot
            .presentation
            .as_ref()
            .and_then(|p| p.items.get(row)?.song.as_ref()?.details.beats());
        // The same as before: someone may have set another tempo since.
        if self.song.replace((row, beats)) == Some((row, beats)) {
            return;
        }
        if let Some(beats) = beats {
            self.set_tempo(beats, cx);
        }
    }

    fn set_tempo(&mut self, tempo: u32, cx: &mut Context<Self>) {
        self.change(|m| m.tempo = within(tempo), cx);
    }

    fn change(&mut self, change: impl FnOnce(&mut MetronomeSetting), cx: &mut Context<Self>) {
        self.settings
            .update(cx, |s, cx| s.update(|s| change(&mut s.metronome), cx));
    }

    /// One tap of someone tapping along.
    fn tap(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.taps.last().is_some_and(|last| now - *last > TAP_PAUSE) {
            self.taps.clear();
        }
        self.taps.push(now);
        if self.taps.len() > TAPS {
            self.taps.remove(0);
        }
        if let Some(tempo) = tapped(now - self.taps[0], self.taps.len()) {
            self.set_tempo(tempo, cx);
        }
        cx.notify();
    }
}

/// The names of the mixes the metronome is heard in.
fn heard_in(settings: &Settings) -> Vec<String> {
    (0..MIXES)
        .filter(|index| settings.mix_on(*index) && settings.strips.click.sends_to(*index))
        .map(|index| settings.mix_name(index))
        .collect()
}

/// A line of its settings: what it is, and its control.
fn line(name: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_size(px(13.0))
        .child(div().w(px(92.0)).flex_none().child(name))
}

impl OperatorWindow {
    /// Adds the metronome to the sounds, or takes it away.
    pub(crate) fn turn_metronome(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.may_set_up(cx) {
            self.metronome.update(cx, |m, cx| {
                m.open = on;
                m.change(|m| m.on = on, cx)
            });
        }
    }

    /// Its button among the sounds: a click starts and stops it.
    pub(crate) fn metronome_pad(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let setting = &self.settings.read(cx).get().metronome;
        let (tempo, bar) = (setting.tempo, setting.bar.max(1));
        let metronome = self.metronome.read(cx);
        let (running, now, open) = (metronome.running(), metronome.now(), metronome.open);
        let turn_open = |this: &mut Self, cx: &mut Context<Self>| {
            this.metronome.update(cx, |m, cx| {
                m.open = !m.open;
                cx.notify();
            })
        };
        // One piece for each beat of the bar.
        let beats = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(3.0))
            .flex()
            .gap(px(2.0))
            .children((0..bar).map(|n| {
                div().flex_1().h_full().when(now == Some(n), |d| {
                    d.bg(if n == 0 {
                        theme::warm_gold()
                    } else {
                        theme::soft_gold()
                    })
                })
            }));
        pad_frame("pad-metronome", running)
            // Alone in its row: it says more than the others.
            .flex_none()
            .w_full()
            .max_w_full()
            .tooltip(move |_, cx| {
                tooltip_view(
                    if running {
                        t("Click to stop the metronome")
                    } else {
                        t("Click to start the metronome. Right-click for more.")
                    }
                    .into(),
                    cx,
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                let problem = this.metronome.update(cx, |m, cx| m.run(!running, cx));
                if let Some(problem) = problem {
                    this.document.update(cx, |d, cx| d.tell(problem, cx));
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    let rows = vec![
                        context_row(
                            "sliders-horizontal",
                            if open {
                                t("Close settings")
                            } else {
                                t("Settings")
                            },
                            move |this, _, cx| turn_open(this, cx),
                        ),
                        context_line(),
                        context_row("trash-2", t("Remove the button"), |this, _, cx| {
                            this.turn_metronome(false, cx)
                        }),
                    ];
                    this.open_context(e.position, t("Metronome"), rows, cx);
                }),
            )
            .children(running.then_some(beats))
            .child(pad_icon(running))
            .child(div().flex_1().min_w_0().truncate().child(t("Metronome")))
            .child(detail(tempo.to_string()))
            .child(
                div()
                    .id("metronome-settings")
                    .flex_none()
                    .p_1()
                    .mr(px(-6.0))
                    .rounded_sm()
                    .hover(|s| s.bg(theme::line()))
                    .tooltip(|_, cx| tooltip_view(t("Tempo and other settings").into(), cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        turn_open(this, cx)
                    }))
                    .child(icon("sliders-horizontal", 15.0, theme::mist())),
            )
    }

    /// Its settings, under the sound buttons while they are open.
    pub(crate) fn metronome_settings(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.settings.read(cx).get().metronome.on || !self.metronome.read(cx).open {
            return None;
        }
        let settings = self.settings.read(cx).get().clone();
        let setting = &settings.metronome;
        let splits = [
            t("Every beat"),
            t("Twice a beat"),
            t("3 times a beat"),
            t("4 times a beat"),
        ];
        let clicks = splits
            .iter()
            .zip(1u32..)
            .map(|(name, split)| {
                choice(*name, move |this: &mut Self, _, cx| {
                    this.metronome
                        .update(cx, |m, cx| m.change(|m| m.split = split, cx))
                })
            })
            .collect();
        let heard = heard_in(&settings);
        let settings_card = div()
            .flex()
            .flex_col()
            .gap_3()
            .pb_3()
            .border_b_1()
            .border_color(theme::line_strong())
            .child(
                line(t("Tempo"))
                    .child(self.stepper(
                        "metronome-tempo",
                        (setting.tempo as f32, 1.0),
                        setting.tempo.to_string(),
                        cx,
                        |this, value, cx| {
                            let tempo = value.max(1.0).round() as u32;
                            this.metronome.update(cx, |m, cx| m.set_tempo(tempo, cx))
                        },
                    ))
                    .child(
                        push_button("metronome-tap", None, t("Tap"), false)
                            .h(px(30.0))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.metronome.update(cx, |m, cx| m.tap(cx))
                                }),
                            ),
                    )
                    .child(info(
                        "metronome-tempo-info",
                        t("Beats a minute, from 30 to 300. Click Tap along with the music to set it."),
                    )),
            )
            .child(line(t("Beats in a bar")).child(self.stepper(
                "metronome-bar",
                (setting.bar as f32, 1.0),
                setting.bar.to_string(),
                cx,
                |this, value, cx| {
                    let bar = value.clamp(1.0, 12.0).round() as u32;
                    this.metronome
                        .update(cx, |m, cx| m.change(|m| m.bar = bar, cx))
                },
            )))
            .child(line(t("Clicks")).child(self.dropdown(
                "metronome-split",
                splits[(setting.split.clamp(1, 4) - 1) as usize],
                150.0,
                clicks,
                cx,
            )))
            .child(
                switch(
                    "metronome-accent",
                    t("First beat sounds higher"),
                    setting.accent,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.metronome
                        .update(cx, |m, cx| m.change(|m| m.accent ^= true, cx))
                })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        switch(
                            "metronome-follow",
                            t("Use each song\u{2019}s tempo"),
                            setting.follow,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.metronome
                                .update(cx, |m, cx| m.change(|m| m.follow ^= true, cx))
                        })),
                    )
                    .child(info(
                        "metronome-follow-info",
                        t("When a song comes on the screens, the metronome takes its tempo. Type a song\u{2019}s tempo in Prepare: click Words, and it is under Song details."),
                    )),
            )
            .child(if self.may(Right::Sound, cx) {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_size(px(13.0))
                            .child(t("Heard in"))
                            .child(info(
                                "metronome-heard",
                                t("The mixes the click goes to. For the musicians only, add a mix \
                                 on the Sound screen, give it the output their in-ears are on, \
                                 and pick that mix here. In Main, everyone hears it."),
                            )),
                    )
                    .child(self.send_buttons(SourceKind::Click, 200.0, &settings))
                    .children(heard.is_empty().then(|| {
                        detail(t("Nobody hears it yet. Click a mix.")).text_color(theme::soft_gold())
                    }))
            } else if heard.is_empty() {
                detail(t("Heard in no mix."))
            } else {
                detail(tf("Heard in {}.", &[&heard.join(", ")]))
            });
        Some(settings_card)
    }

    /// The card of keys for a video switcher.
    fn key_card(&self, cx: &mut Context<Self>) -> Div {
        let on = self.settings.read(cx).get().fill_and_key;
        add_on(
            "layers",
            t("Fill and key"),
            t(
                "Lays words over cameras in a video switcher such as an ATEM. It adds a second \
               display to each output in Outputs, for the key.",
            ),
            switch("add-on-key", if on { t("On") } else { t("Off") }, on).on_click(cx.listener(
                |this, _, _, cx| {
                    if !this.may_set_up(cx) {
                        return;
                    }
                    let on = this.settings.read(cx).get().fill_and_key;
                    if on {
                        // Nothing of it stays on a screen.
                        this.outputs.update(cx, |o, cx| {
                            for output in o.list().into_iter().filter(|o| o.key.is_some()) {
                                o.set_key(output.id, None, cx);
                            }
                        });
                    }
                    this.settings
                        .update(cx, |s, cx| s.update(|s| s.fill_and_key = !on, cx));
                    cx.notify();
                },
            )),
        )
    }

    /// The card of sending outputs over the network.
    fn ndi_card(&self, cx: &mut Context<Self>) -> Div {
        let on = self.settings.read(cx).get().ndi;
        let turn = switch("add-on-ndi", if on { t("On") } else { t("Off") }, on).on_click(
            cx.listener(|this, _, _, cx| {
                if !this.may_set_up(cx) {
                    return;
                }
                let on = this.settings.read(cx).get().ndi;
                if on {
                    // Nothing stays on the network.
                    this.outputs.update(cx, |o, cx| {
                        for output in o.list().into_iter().filter(|o| o.ndi.is_some()) {
                            o.set_network(output.id, Way::Ndi, None, cx);
                        }
                    });
                }
                lucerna_media::ndi::list_sources(!on);
                this.settings
                    .update(cx, |s, cx| s.update(|s| s.ndi = !on, cx));
                cx.notify();
            }),
        );
        let card = add_on(
            "send",
            "NDI\u{00ae}",
            t(
                "Sends outputs over your network to OBS, vMix, video switchers and other \
                 computers, and shows what they send. It adds a line to each output in Outputs, \
                 and lists the others with the cameras in Library, Media.",
            ),
            turn,
        );
        let missing = (on && !crate::ndi::is_there()).then(|| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(div().flex_1().min_w_0().child(t(
                    "It needs NDI\u{2019}s own free software on this computer. Install it, then \
                     look again.",
                )))
                .child(
                    push_button("ndi-get", Some("external-link"), t("Get it"), true)
                        .on_click(|_, _, cx| cx.open_url(crate::ndi::INSTALLER)),
                )
                .child(
                    push_button("ndi-look", None, t("Look again"), false)
                        .on_click(cx.listener(|_, _, _, cx| cx.notify())),
                )
        });
        card.children(missing).child(
            div()
                .flex()
                .gap_2()
                .child(detail(t(
                    "NDI\u{00ae} is a registered trademark of Vizrt NDI AB.",
                )))
                .child(crate::outputs_screen::ndi_link("add-on-ndi-page".into())),
        )
    }

    /// The card of OMT, which needs nothing installed.
    fn omt_card(&self, cx: &mut Context<Self>) -> Div {
        let on = self.settings.read(cx).get().omt;
        let turn = switch("add-on-omt", if on { t("On") } else { t("Off") }, on).on_click(
            cx.listener(|this, _, _, cx| {
                if !this.may_set_up(cx) {
                    return;
                }
                let on = this.settings.read(cx).get().omt;
                if on {
                    // Nothing stays on the network.
                    this.outputs.update(cx, |o, cx| {
                        for output in o.list().into_iter().filter(|o| o.omt.is_some()) {
                            o.set_network(output.id, Way::Omt, None, cx);
                        }
                    });
                }
                lucerna_media::omt::list_sources(!on);
                this.settings
                    .update(cx, |s, cx| s.update(|s| s.omt = !on, cx));
                cx.notify();
            }),
        );
        let card = add_on(
            "send",
            t("OMT (Open Media Transport)"),
            t(
                "The open alternative to NDI, with nothing to install. Sends outputs over your \
                 network to vMix, OBS with OMT\u{2019}s plugin and other computers, and shows what \
                 they send. It adds a line to each output in Outputs, and lists the others with \
                 the cameras in Library, Media.",
            ),
            turn,
        );
        let too_old = on && !crate::omt::is_supported();
        card.children(too_old.then(|| {
            detail(t(
                "The processor of this computer is too old for OMT. It needs one from about \
                 2015 or newer.",
            ))
        }))
    }

    /// The card of giving outputs to Blackmagic devices.
    fn blackmagic_card(&self, cx: &mut Context<Self>) -> Div {
        let on = self.settings.read(cx).get().decklink;
        let turn = switch("add-on-decklink", if on { t("On") } else { t("Off") }, on).on_click(
            cx.listener(|this, _, _, cx| {
                if !this.may_set_up(cx) {
                    return;
                }
                let on = this.settings.read(cx).get().decklink;
                this.outputs.update(cx, |o, cx| {
                    if !on {
                        o.look_for_cards(cx);
                        return;
                    }
                    // No card keeps giving a picture.
                    for output in o.list().into_iter().filter(|o| o.decklink.is_some()) {
                        o.set_decklink(output.id, None, cx);
                    }
                });
                this.settings
                    .update(cx, |s, cx| s.update(|s| s.decklink = !on, cx));
                cx.notify();
            }),
        );
        let card = add_on(
            "tv",
            t("Blackmagic output"),
            t(
                "Gives outputs to a DeckLink card or an UltraStudio, for SDI and video switchers. \
                 It adds a line to each output in Outputs.",
            ),
            turn,
        );
        let cards = self.outputs.read(cx).cards();
        let found = on.then(|| {
            if cards.is_empty() {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1().min_w_0().child(t(
                        "No device found. It needs Blackmagic\u{2019}s own free Desktop Video \
                         software. After installing it or connecting a device, start Lucerna again.",
                    )))
                    .child(
                        push_button("decklink-get", Some("external-link"), t("Get it"), true)
                            .on_click(|_, _, cx| cx.open_url(crate::decklink::SOFTWARE)),
                    )
            } else {
                detail(tf("Found: {}", &[&cards.join(", ")]))
            }
        });
        card.children(found)
    }

    /// The page in Setup with what can be turned on besides.
    pub(crate) fn add_ons_section(&mut self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let on = self.settings.read(cx).get().metronome.on;
        let planning = self.planning_card(cx);
        listing("add-ons")
            .child(page(
                t("Add-ons"),
                t("Not every church needs these, so they stay out of the way until you turn them on."),
            ))
            .child(add_on(
                "metronome",
                t("Metronome"),
                t("A click for the musicians, in the mixes you pick. It adds a \
                   button to Sounds in Present and a strip in the mixer."),
                switch("add-on-metronome", if on { t("On") } else { t("Off") }, on).on_click(
                    cx.listener(|this, _, _, cx| {
                        let on = this.settings.read(cx).get().metronome.on;
                        this.turn_metronome(!on, cx)
                    }),
                ),
            ))
            .child(self.effects_card(cx))
            .child(self.chords_card(cx))
            .child(self.lights_card(cx))
            .child(self.audience_card(cx))
            .child(self.captions_card(cx))
            .child(self.visual_effects_card(cx))
            .child(self.timecode_card(cx))
            .child(self.key_card(cx))
            .child(self.ndi_card(cx))
            .child(self.omt_card(cx))
            .child(self.blackmagic_card(cx))
            .children(planning)
    }
}

/// The card of an add-on: what it is, and its switch.
pub(crate) fn add_on(
    picture: &'static str,
    name: &'static str,
    about: &'static str,
    turn: gpui::Stateful<Div>,
) -> Div {
    div()
        .max_w(px(620.0))
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
        .rounded_md()
        .border_1()
        .border_color(theme::line())
        .bg(theme::deep_navy())
        .child(
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(icon(picture, 24.0, theme::mist()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::MEDIUM).child(name))
                        .child(detail(about)),
                )
                .child(turn),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_make_a_tempo() {
        assert_eq!(tapped(Duration::ZERO, 1), None);
        assert_eq!(tapped(Duration::from_millis(500), 2), Some(120));
        assert_eq!(tapped(Duration::from_millis(2500), 4), Some(72));
        // As fast as it goes.
        assert_eq!(tapped(Duration::from_millis(50), 2), Some(300));
    }

    #[test]
    fn it_is_heard_nowhere_until_it_is_sent_somewhere() {
        let mut settings = Settings::default();
        assert!(heard_in(&settings).is_empty());
        assert!(!sources(&settings).any(|k| k == SourceKind::Click));
        settings.metronome.on = true;
        settings.add_mix(MIXES);
        settings.strips.click.set_send(1, true);
        assert_eq!(heard_in(&settings).len(), 1);
        assert!(!settings.strips.click.sends_to(0));
        assert_eq!(sources(&settings).count(), 4);
    }
}
