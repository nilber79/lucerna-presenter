//! The metronome: a click for the musicians on its own strip of the mixer,
//! its tab in Present, and the page in Setup that turns add-ons on.

use std::time::{Duration, Instant};

use gpui::{Context, Div, Entity, FontWeight, Subscription, Task, div, prelude::*, px};
use lucerna_media::{Beat, Click, MIXES, SourceKind};
use lucerna_storage::settings::{MetronomeSetting, Right, Settings};

use crate::{
    icons::icon,
    library_lists::listing,
    library_screen::page,
    live::Live,
    media::Media,
    operator::OperatorWindow,
    present::info,
    settings::AppSettings,
    theme,
    ui::{choice, detail, push_button, switch},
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
            return Some("The metronome is off. Setup, Add-ons turns it on.".into());
        }
        if self.running() {
            return None;
        }
        let heard = heard_in(settings);
        let beat = beat(&settings.metronome);
        let started = match self.media.read(cx).mixer() {
            Some(mixer) => Click::start(mixer, beat).map_err(|e| e.to_string()),
            None => Err("the mixer isn\u{2019}t running".into()),
        };
        match started {
            Ok(click) => self.click = Some(click),
            Err(problem) => return Some(format!("The metronome can\u{2019}t play: {problem}")),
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
            .then(|| "The metronome runs, but isn\u{2019}t sent to any mix yet.".into())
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

/// A line of the tab: what it is, and its control.
fn line(name: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_size(px(13.0))
        .child(div().w(px(92.0)).flex_none().child(name))
}

impl OperatorWindow {
    /// The Metronome tab in Present.
    pub(crate) fn metronome_tab(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get().clone();
        let setting = &settings.metronome;
        let running = self.metronome.read(cx).running();
        let now = self.metronome.read(cx).now();
        let mut dots = div().flex().flex_wrap().items_center().gap_1();
        for n in 0..setting.bar.max(1) {
            let on = now == Some(n);
            dots = dots.child(
                div()
                    .size(px(if n == 0 { 14.0 } else { 11.0 }))
                    .rounded_full()
                    .bg(if on {
                        theme::warm_gold()
                    } else {
                        theme::line_strong()
                    }),
            );
        }
        let (picture, name) = if running {
            ("square", "Stop")
        } else {
            ("play", "Start")
        };
        let splits = [
            "Every beat",
            "Twice a beat",
            "3 times a beat",
            "4 times a beat",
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
        div()
            .flex()
            .flex_col()
            .gap_3()
            .pt_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        push_button("metronome-run", Some(picture), name, !running).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let problem =
                                    this.metronome.update(cx, |m, cx| m.run(!running, cx));
                                if let Some(problem) = problem {
                                    this.document.update(cx, |d, cx| d.tell(problem, cx));
                                }
                            }),
                        ),
                    )
                    .child(dots),
            )
            .child(
                line("Tempo")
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
                        push_button("metronome-tap", None, "Tap", false)
                            .h(px(30.0))
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.metronome.update(cx, |m, cx| m.tap(cx))
                                }),
                            ),
                    )
                    .child(info(
                        "metronome-tempo-info",
                        "Beats a minute, from 30 to 300. Click Tap along with the music to set it.",
                    )),
            )
            .child(line("Beats in a bar").child(self.stepper(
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
            .child(line("Clicks").child(self.dropdown(
                "metronome-split",
                splits[(setting.split.clamp(1, 4) - 1) as usize],
                150.0,
                clicks,
                cx,
            )))
            .child(
                switch(
                    "metronome-accent",
                    "First beat sounds higher",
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
                            "Use each song\u{2019}s tempo",
                            setting.follow,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.metronome
                                .update(cx, |m, cx| m.change(|m| m.follow ^= true, cx))
                        })),
                    )
                    .child(info(
                        "metronome-follow-info",
                        "When a song comes on the screens, the metronome takes its tempo. Type a song\u{2019}s tempo in Prepare: click Words, and it is under Song details.",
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
                            .child("Heard in")
                            .child(info(
                                "metronome-heard",
                                "The mixes the click goes to. For the musicians only, add a mix \
                                 on the Sound screen, give it the output their in-ears are on, \
                                 and pick that mix here. In Main, everyone hears it.",
                            )),
                    )
                    .child(self.send_buttons(SourceKind::Click, 200.0, &settings))
                    .children(heard.is_empty().then(|| {
                        detail("Nobody hears it yet. Click a mix.").text_color(theme::soft_gold())
                    }))
            } else if heard.is_empty() {
                detail("Heard in no mix.")
            } else {
                detail(format!("Heard in {}.", heard.join(", ")))
            })
    }

    /// The page in Setup with what can be turned on besides.
    pub(crate) fn add_ons_section(&self, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let on = self.settings.read(cx).get().metronome.on;
        listing("add-ons")
            .child(page(
                "Add-ons",
                "Not every church needs these, so they stay out of the way until you turn them on.",
            ))
            .child(
                div()
                    .max_w(px(620.0))
                    .p_4()
                    .flex()
                    .items_center()
                    .gap_4()
                    .rounded_md()
                    .border_1()
                    .border_color(theme::line())
                    .bg(theme::deep_navy())
                    .child(icon("metronome", 24.0, theme::mist()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(FontWeight::MEDIUM).child("Metronome"))
                            .child(detail(
                                "A click for the musicians, in the mixes you pick. It adds a tab \
                                 at the right in Present and a strip in the mixer.",
                            )),
                    )
                    .child(
                        switch("add-on-metronome", if on { "On" } else { "Off" }, on).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.metronome
                                    .update(cx, |m, cx| m.change(|m| m.on ^= true, cx))
                            }),
                        ),
                    ),
            )
    }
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
