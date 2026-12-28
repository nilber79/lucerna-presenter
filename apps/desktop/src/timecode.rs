//! The timecode that slides and actions can follow, while that add-on is
//! on: LTC on an audio input, or MIDI timecode.

use std::time::{Duration, Instant};

use gpui::{Context, Div, Entity, EventEmitter, Task, div, prelude::*, px};
use lucerna_control::MidiTimecode;
use lucerna_core::{
    Timecode,
    timecode::{Passed, Passing},
};
use lucerna_media::{
    AudioDevice,
    timecode::{Heard, TimecodeListener, sound_inputs},
};
use lucerna_storage::settings::TimecodeSetting;

use crate::{
    language::{t, tf},
    metronome::add_on,
    monitors::side_row,
    operator::OperatorWindow,
    present::info,
    settings::AppSettings,
    theme,
    ui::{choice, detail, icon_button, switch},
};

/// How often to look at the code, while it is on and otherwise.
const TICK: Duration = Duration::from_millis(15);
const REST: Duration = Duration::from_millis(500);
/// How often it is drawn anew.
const REDRAW: Duration = Duration::from_millis(80);
/// A code that drops out runs on for this long.
const HOLD: Duration = Duration::from_millis(500);

/// A code that came in.
#[derive(Clone, Copy)]
struct Last {
    ms: u32,
    rate: u8,
    at: Instant,
    runs: bool,
}

impl Last {
    /// Where the code is now, if it runs.
    fn now(&self) -> Option<u32> {
        let since = self.at.elapsed();
        (self.runs && since < HOLD).then(|| self.ms + since.as_millis() as u32)
    }
}

/// The timecode. It emits what passed, while it is followed.
pub struct TimecodeClock {
    settings: Entity<AppSettings>,
    last: Option<Last>,
    passing: Passing,
    drawn: Instant,
    /// The input that is listened to.
    listener: Option<(String, TimecodeListener, Task<()>)>,
    problem: Option<String>,
    /// The audio inputs, once looked for.
    inputs: Option<Vec<AudioDevice>>,
    looks: Option<Task<()>>,
    _tick: Task<()>,
}

impl EventEmitter<Passed> for TimecodeClock {}

impl TimecodeClock {
    pub fn new(settings: Entity<AppSettings>, cx: &mut Context<Self>) -> Self {
        let tick = cx.spawn(async move |this, cx| {
            loop {
                let Ok(on) = this.update(cx, |this, cx| {
                    this.tick(cx);
                    this.setting(cx).on
                }) else {
                    break;
                };
                let wait = if on { TICK } else { REST };
                cx.background_executor().timer(wait).await;
            }
        });
        cx.observe(&settings, |this, _, cx| this.listen(cx))
            .detach();
        let mut clock = Self {
            settings,
            last: None,
            passing: Passing::default(),
            drawn: Instant::now(),
            listener: None,
            problem: None,
            inputs: None,
            looks: None,
            _tick: tick,
        };
        clock.listen(cx);
        clock
    }

    pub fn setting<'a>(&self, cx: &'a gpui::App) -> &'a TimecodeSetting {
        &self.settings.read(cx).get().timecode
    }

    /// Whether slides and actions follow it.
    pub fn follows(&self, cx: &gpui::App) -> bool {
        let setting = self.setting(cx);
        setting.on && setting.follow
    }

    /// Where the code is now, in milliseconds since 00:00:00:00, if it runs.
    pub fn place(&self) -> Option<u32> {
        self.last.and_then(|l| l.now())
    }

    /// The code to show, and whether it runs.
    pub fn shown(&self) -> Option<(Timecode, bool)> {
        let last = self.last?;
        let now = last.now();
        let code = Timecode::at(now.unwrap_or(last.ms), last.rate);
        Some((code, now.is_some()))
    }

    /// Opens the audio input that is wanted, or closes it.
    fn listen(&mut self, cx: &mut Context<Self>) {
        let setting = self.setting(cx).clone();
        let wanted = setting.input.filter(|_| setting.on);
        if !setting.on {
            self.last = None;
        }
        if self.listener.as_ref().map(|(id, ..)| id) == wanted.as_ref() {
            return;
        }
        self.listener = None;
        self.problem = None;
        self.last = None;
        cx.notify();
        let Some(input) = wanted else { return };
        let (tell, told) = async_channel::unbounded();
        let listener = TimecodeListener::start(input.clone(), move |heard| {
            let _ = tell.try_send(heard);
        });
        let task = cx.spawn(async move |this, cx| {
            while let Ok(heard) = told.recv().await {
                let kept = this.update(cx, |this, cx| match heard {
                    Heard::Code(code, at) => {
                        // It is told at the end of that picture.
                        let picture = 1000 / u32::from(code.rate);
                        this.hear(code.ms() + picture, code.rate, at, true, cx)
                    }
                    Heard::Problem(problem) => {
                        this.problem = problem;
                        cx.notify();
                    }
                });
                if kept.is_err() {
                    break;
                }
            }
        });
        self.listener = Some((input, listener, task));
    }

    /// A MIDI device sent a timecode.
    pub fn hear_midi(&mut self, sent: MidiTimecode, cx: &mut Context<Self>) {
        let setting = self.setting(cx);
        if !setting.on || setting.input.is_some() {
            return;
        }
        let [hours, minutes, seconds, frames] = sent.code;
        let code = Timecode {
            hours,
            minutes,
            seconds,
            frames,
            rate: sent.rate,
        };
        self.hear(code.ms(), code.rate, Instant::now(), sent.runs, cx);
    }

    fn hear(&mut self, ms: u32, rate: u8, at: Instant, runs: bool, cx: &mut Context<Self>) {
        self.last = Some(Last { ms, rate, at, runs });
        if self.setting(cx).rate != rate {
            // Typed codes are read with it.
            self.settings
                .update(cx, |s, cx| s.update(|s| s.timecode.rate = rate, cx));
        }
        if !runs {
            cx.notify();
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let place = self.place();
        let was = self.passing;
        let passed = self.passing.look(place);
        if let Some(passed) = passed
            && self.follows(cx)
        {
            cx.emit(passed);
        }
        let stopped = place.is_none() && was.is_running();
        if stopped || (place.is_some() && self.drawn.elapsed() >= REDRAW) {
            self.drawn = Instant::now();
            cx.notify();
        }
    }

    /// Looks for audio inputs.
    pub fn look_for_inputs(&mut self, cx: &mut Context<Self>) {
        let look = cx.background_executor().spawn(async { sound_inputs() });
        self.looks = Some(cx.spawn(async move |this, cx| {
            let found = look.await;
            let _ = this.update(cx, |this, cx| {
                this.inputs = Some(found.unwrap_or_default());
                this.looks = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl OperatorWindow {
    /// The timecode among the timers in Present: where it is, and whether
    /// it is followed.
    pub(crate) fn timecode_row(&self, cx: &mut Context<Self>) -> Option<Div> {
        let clock = self.timecode.read(cx);
        let setting = clock.setting(cx);
        if !setting.on {
            return None;
        }
        let follow = setting.follow;
        let (code, runs) = match clock.shown() {
            Some((code, runs)) => (code.to_string(), runs),
            None => (t("Nothing heard yet").to_string(), false),
        };
        let state = if follow {
            code
        } else {
            tf("{code}, not followed", &[&code])
        };
        let turn = icon_button(
            "timecode-follow",
            if follow { "pause" } else { "play" },
            if follow {
                t("Stop following: slides and actions stay with you")
            } else {
                t("Let slides and actions follow the timecode")
            },
            false,
            true,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.settings.update(cx, |s, cx| {
                s.update(|s| s.timecode.follow = !s.timecode.follow, cx)
            });
            cx.notify();
        }));
        Some(
            side_row(t("Timecode").to_string(), state, runs && follow, false)
                .pl(px(18.0))
                .child(turn),
        )
    }

    /// The card of the timecode in the add-ons.
    pub(crate) fn timecode_card(&self, cx: &mut Context<Self>) -> Div {
        let setting = self.settings.read(cx).get().timecode.clone();
        let on = setting.on;
        let turn = switch("add-on-timecode", if on { t("On") } else { t("Off") }, on).on_click(
            cx.listener(move |this, _, _, cx| {
                if !this.may_set_up(cx) {
                    return;
                }
                this.settings
                    .update(cx, |s, cx| s.update(|s| s.timecode.on = !on, cx));
                if !on {
                    this.timecode.update(cx, |c, cx| c.look_for_inputs(cx));
                }
                cx.notify();
            }),
        );
        let card = add_on(
            "clock",
            t("Timecode"),
            t(
                "Lets slides and actions follow the clock of a recorder, a playback computer or a \
                 lighting desk. In Present it adds a line to Timers and a start time to Slide \
                 timing, and actions can run at a timecode.",
            ),
            turn,
        );
        if !on {
            return card;
        }
        let clock = self.timecode.read(cx);
        let looked = clock.inputs.is_some() || clock.looks.is_some();
        let heard = match (&clock.problem, clock.shown()) {
            (Some(problem), _) => detail(problem.clone()).text_color(theme::alert()),
            (None, Some((code, runs))) => {
                detail(tf("{code}, {rate} frames a second", &[&code, &code.rate]))
                    .when(runs, |d| d.text_color(theme::warm_gold()))
            }
            (None, None) => detail(t("Nothing heard yet")),
        };
        let inputs = clock.inputs.clone().unwrap_or_default();
        if !looked {
            self.timecode.update(cx, |c, cx| c.look_for_inputs(cx));
        }
        let midi = t("MIDI timecode (MTC)");
        let shown = match &setting.input {
            None => midi.to_string(),
            Some(id) => inputs
                .iter()
                .find(|d| d.id == *id)
                .map(|d| d.name.clone())
                .or(setting.input_name.clone())
                .unwrap_or_else(|| id.clone()),
        };
        let pick = |name: String, input: Option<AudioDevice>| {
            choice(name, move |this: &mut Self, _, cx| {
                let input = input.clone();
                this.settings.update(cx, |s, cx| {
                    s.update(
                        |s| {
                            (s.timecode.input, s.timecode.input_name) =
                                input.map(|d| (d.id, d.name)).unzip();
                        },
                        cx,
                    )
                });
            })
        };
        let mut choices = vec![pick(midi.to_string(), None)];
        choices.extend(inputs.into_iter().map(|d| pick(d.name.clone(), Some(d))));
        card.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(13.0))
                .child(t("Comes in on"))
                .child(self.dropdown("timecode-input", shown, 300.0, choices, cx))
                .child(
                    icon_button(
                        "timecode-inputs",
                        "refresh-cw",
                        t("Look for audio inputs again"),
                        false,
                        true,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.timecode.update(cx, |c, cx| c.look_for_inputs(cx))
                    })),
                )
                .child(info(
                    "timecode-input-info",
                    t(
                        "Pick the audio input that the timecode cable (LTC) is plugged into; \
                         Lucerna finds the channel by itself. Or let the device send MIDI \
                         timecode: every MIDI device that is on in Setup, Shortcuts is listened \
                         to.",
                    ),
                )),
        )
        .child(heard)
    }
}
