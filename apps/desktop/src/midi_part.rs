//! What MIDI devices do in Lucerna. Buttons and keys of a device sit beside
//! the keyboard's in Shortcuts, and work while any other program is in
//! front.

use crate::language::{t, tf, tr};
use gpui::{Context, Div, Task, div, prelude::*, px};
use lucerna_control::{MidiEvent, MidiKind, MidiListener, MidiPress};
use lucerna_core::Cursor;
use lucerna_storage::settings::Settings;

use crate::{
    operator::OperatorWindow,
    shortcuts, theme,
    ui::{choice, detail, heading, push_button, switch},
};

/// The things only MIDI does: a message that carries a number.
pub(crate) const BY_NUMBER: [(&str, &str); 2] = [
    ("slide_number", tr!("Show a slide by its number")),
    ("item_number", tr!("Show an item by its number")),
];

/// What `what` is, if a number comes with it.
pub(crate) fn by_number(what: &str) -> bool {
    BY_NUMBER.iter().any(|(id, _)| *id == what)
}

/// The MIDI side of the operator's window.
#[derive(Default)]
pub(crate) struct Midi {
    listener: Option<(MidiListener, Task<()>)>,
    /// What the listener was told last.
    told: Option<(bool, Vec<String>)>,
}

/// A MIDI message put together by hand.
#[derive(Debug, Clone)]
pub(crate) struct ByHand {
    /// What it will do.
    pub(crate) what: String,
    kind: &'static str,
    channel: u8,
    number: u8,
}

impl ByHand {
    pub(crate) fn new(what: &str) -> Self {
        Self {
            what: what.to_string(),
            kind: if by_number(what) { "program" } else { "note" },
            channel: 1,
            number: if by_number(what) { 0 } else { 60 },
        }
    }

    /// The way settings keep it.
    fn written(&self) -> String {
        format!("{}/{}/{}", self.kind, self.channel, self.number)
    }
}

/// A press the way settings keep it: "note/1/60".
fn written(press: MidiPress) -> String {
    let kind = match press.kind {
        MidiKind::Control => "control",
        MidiKind::Program => "program",
        _ => "note",
    };
    format!("{kind}/{}/{}", press.channel, press.number)
}

/// A press as people read it.
pub(crate) fn shown(press: &str, any_program: bool) -> String {
    let mut parts = press.split('/');
    let kind = parts.next().unwrap_or_default();
    let channel = parts.next().unwrap_or_default();
    let number = parts.next().unwrap_or_default();
    match kind {
        "program" if any_program => tf("MIDI programs, channel {channel}", &[&channel]),
        kind => {
            let kind = match kind {
                "program" => t("program"),
                "control" => t("control"),
                _ => t("note"),
            };
            tf(
                "MIDI {kind} {number}, channel {channel}",
                &[&kind, &number, &channel],
            )
        }
    }
}

/// What `press` does, and the number that comes with it.
fn meaning(press: MidiPress, settings: &Settings) -> Option<(String, Option<usize>)> {
    let exact = written(press);
    let has = |what: &dyn Fn(&str) -> bool, fits: &dyn Fn(&str) -> bool| {
        settings
            .shortcuts
            .iter()
            .find(|s| what(&s.what) && s.midi.iter().any(|m| fits(m)))
            .map(|s| s.what.clone())
    };
    if let Some(what) = has(&|w| !by_number(w), &|m| m == exact) {
        return Some((what, None));
    }
    // Programs count from 0 in MIDI, and from 1 on most devices.
    let (number, start) = match press.kind {
        MidiKind::Program => (
            usize::from(press.number) + 1,
            format!("program/{}/", press.channel),
        ),
        _ => (usize::from(press.value), exact),
    };
    has(&by_number, &|m| {
        m == start || (start.ends_with('/') && m.starts_with(&start))
    })
    .map(|what| (what, Some(number)))
}

impl OperatorWindow {
    /// Listens to MIDI devices while anything needs them.
    pub(crate) fn follow_midi(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx).get();
        let code = settings.timecode.on && settings.timecode.input.is_none();
        let on = code
            || self.ui.keys_for.is_some()
            || settings.shortcuts.iter().any(|s| !s.midi.is_empty());
        let skip = settings.midi_off.clone();
        let looks = self.ui.section == crate::library_screen::Section::Shortcuts;
        if self.midi.listener.is_none() {
            if !on && !looks {
                return;
            }
            let (tell, told) = async_channel::unbounded();
            let listener = MidiListener::start(move |event| {
                let _ = tell.try_send(event);
            });
            let task = cx.spawn(async move |this, cx| {
                while let Ok(event) = told.recv().await {
                    if this
                        .update(cx, |this, cx| this.midi_event(event, cx))
                        .is_err()
                    {
                        break;
                    }
                }
            });
            self.midi.listener = Some((listener, task));
        }
        let wanted = Some((on, skip));
        if self.midi.told != wanted
            && let (Some((listener, _)), Some((on, skip))) = (&self.midi.listener, &wanted)
        {
            listener.listen(*on, skip.clone());
            self.midi.told = wanted;
        }
    }

    fn midi_event(&mut self, event: MidiEvent, cx: &mut Context<Self>) {
        let press = match event {
            MidiEvent::Press(press) => press,
            MidiEvent::Timecode(sent) => {
                return self.timecode.update(cx, |c, cx| c.hear_midi(sent, cx));
            }
            MidiEvent::Devices => return cx.notify(),
        };
        if self.ui.keys_for.is_some() {
            self.take_midi(&written(press), cx);
            return;
        }
        match meaning(press, self.settings.read(cx).get()) {
            Some((what, Some(number))) => self.show_number(&what, number, cx),
            Some((what, None)) => {
                if let Some(action) = shortcuts::action_for(&what) {
                    // After this, as it may change this window.
                    cx.defer(move |cx| cx.dispatch_action(action.as_ref()));
                }
            }
            None => {}
        }
    }

    /// Shows slide `number` of the live item, or item `number`, from 1.
    fn show_number(&mut self, what: &str, number: usize, cx: &mut Context<Self>) {
        let Some(at) = number.checked_sub(1) else {
            return;
        };
        let live = self.live.read(cx);
        let snapshot = live.snapshot();
        let to = if what == "item_number" {
            Some(Cursor::new(at, 0))
        } else {
            snapshot
                .cursor
                .or_else(|| live.preview())
                .map(|now| Cursor::new(now.item, at))
        };
        let there = to.filter(|to| {
            self.document
                .read(cx)
                .presentation()
                .items
                .get(to.item)
                .is_some_and(|item| to.slide < item.slides.len())
        });
        match there {
            Some(to) => self.live.update(cx, |l, cx| l.show(to, cx)),
            None => {
                self.document.update(cx, |d, cx| {
                    d.tell(
                        if what == "item_number" {
                            tf(
                                "MIDI asked for item {number}, which isn't there.",
                                &[&number],
                            )
                        } else {
                            tf(
                                "MIDI asked for slide {number}, which isn't there.",
                                &[&number],
                            )
                        },
                        cx,
                    )
                });
            }
        }
    }

    /// The fields to put a MIDI message together.
    pub(crate) fn midi_by_hand(&self, message: &ByHand, cx: &mut Context<Self>) -> Div {
        let kinds = [
            ("note", t("Note")),
            ("control", t("Controller")),
            ("program", t("Program")),
        ];
        let shown = kinds
            .iter()
            .find(|(kind, _)| *kind == message.kind)
            .map_or(t("Note"), |(_, name)| *name);
        let choices = kinds
            .into_iter()
            .map(|(kind, name)| {
                choice(name, move |this: &mut Self, _, _| {
                    if let Some(m) = &mut this.ui.midi_by_hand {
                        m.kind = kind;
                    }
                })
            })
            .collect();
        // Every program counts where a number is asked for.
        let any = by_number(&message.what) && message.kind == "program";
        let named = |name: &'static str| {
            div()
                .text_size(px(13.0))
                .text_color(theme::mist())
                .child(name)
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(self.dropdown("midi-hand-kind", shown, 120.0, choices, cx))
            .children((!any).then(|| {
                self.stepper(
                    "midi-hand-number",
                    (f32::from(message.number), 1.0),
                    message.number.to_string(),
                    cx,
                    |this, to, _| {
                        if let Some(m) = &mut this.ui.midi_by_hand {
                            m.number = to.round().clamp(0.0, 127.0) as u8;
                        }
                    },
                )
            }))
            .child(named(t("Channel")))
            .child(self.stepper(
                "midi-hand-channel",
                (f32::from(message.channel), 1.0),
                message.channel.to_string(),
                cx,
                |this, to, _| {
                    if let Some(m) = &mut this.ui.midi_by_hand {
                        m.channel = to.round().clamp(1.0, 16.0) as u8;
                    }
                },
            ))
            .child(
                push_button("midi-hand-add", Some("check"), t("Add"), true)
                    .h(px(28.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(m) = this.ui.midi_by_hand.take() {
                            this.give_midi(&m.what, &m.written(), cx);
                        }
                        cx.notify();
                    })),
            )
            .child(
                push_button("midi-hand-cancel", None, t("Cancel"), false)
                    .h(px(28.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.ui.midi_by_hand = None;
                        cx.notify();
                    })),
            )
    }

    /// The devices found, each with a switch.
    pub(crate) fn midi_devices(&self, cx: &mut Context<Self>) -> Div {
        let devices = self
            .midi
            .listener
            .as_ref()
            .map(|(listener, _)| listener.devices())
            .unwrap_or_default();
        let off = self.settings.read(cx).get().midi_off.clone();
        let mut list = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading(t("MIDI devices")));
        if devices.is_empty() {
            return list.child(detail(t(
                "None connected. A pad controller or keyboard you plug in shows up here, and so \
                 does another program's MIDI port.",
            )));
        }
        for (n, device) in devices.into_iter().enumerate() {
            let on = !off.contains(&device.name);
            let name = device.name.clone();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        switch(format!("midi-device-{n}"), device.name, on).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let name = name.clone();
                                this.settings.update(cx, |s, cx| {
                                    s.update(
                                        |s| match s.midi_off.iter().position(|n| *n == name) {
                                            Some(at) => {
                                                s.midi_off.remove(at);
                                            }
                                            None => s.midi_off.push(name),
                                        },
                                        cx,
                                    )
                                });
                            },
                        )),
                    )
                    .children(device.problem.filter(|_| on).map(|problem| {
                        div()
                            .text_size(px(12.0))
                            .text_color(theme::alert())
                            .child(problem)
                    })),
            );
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lucerna_storage::settings::ShortcutSetting;

    #[test]
    fn a_press_does_what_it_was_given() {
        let mut settings = Settings::default();
        let mut give = |what: &str, midi: &str| {
            settings.shortcuts.push(ShortcutSetting {
                what: what.into(),
                midi: vec![midi.into()],
                ..Default::default()
            })
        };
        give("slide_number", "program/1/4");
        give("item_number", "note/1/10");
        give("next", "note/2/60");
        give("black", "program/1/9");
        let press = |kind, channel, number, value| MidiPress {
            kind,
            channel,
            number,
            value,
        };
        let does = |p| meaning(p, &settings);
        assert_eq!(
            does(press(MidiKind::NoteOn, 2, 60, 90)),
            Some(("next".into(), None))
        );
        assert_eq!(does(press(MidiKind::NoteOn, 1, 60, 90)), None);
        // Its value is the number.
        assert_eq!(
            does(press(MidiKind::NoteOn, 1, 10, 3)),
            Some(("item_number".into(), Some(3)))
        );
        // Every program on the channel, but the one that does something else.
        assert_eq!(
            does(press(MidiKind::Program, 1, 0, 0)),
            Some(("slide_number".into(), Some(1)))
        );
        assert_eq!(
            does(press(MidiKind::Program, 1, 9, 9)),
            Some(("black".into(), None))
        );
        assert_eq!(does(press(MidiKind::Program, 2, 0, 0)), None);
    }
}
