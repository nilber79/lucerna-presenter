//! What MIDI devices do in Lucerna. Buttons and keys of a device sit beside
//! the keyboard's in Shortcuts, and work while any other program is in
//! front.

use gpui::{Context, Div, Task, div, prelude::*, px};
use lucerna_control::{MidiEvent, MidiKind, MidiListener, MidiPress};
use lucerna_core::Cursor;
use lucerna_storage::settings::Settings;

use crate::{
    operator::OperatorWindow,
    shortcuts, theme,
    ui::{detail, heading, switch},
};

/// The things only MIDI does: a message that carries a number.
pub(crate) const BY_NUMBER: [(&str, &str); 2] = [
    ("slide_number", "Show a slide by its number"),
    ("item_number", "Show an item by its number"),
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
        "program" if any_program => format!("MIDI programs, channel {channel}"),
        kind => format!("MIDI {kind} {number}, channel {channel}"),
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
        let on =
            self.ui.keys_for.is_some() || settings.shortcuts.iter().any(|s| !s.midi.is_empty());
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
        let MidiEvent::Press(press) = event else {
            cx.notify();
            return;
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
                let kind = if what == "item_number" {
                    "item"
                } else {
                    "slide"
                };
                self.document.update(cx, |d, cx| {
                    d.tell(
                        format!("MIDI asked for {kind} {number}, which isn't there."),
                        cx,
                    )
                });
            }
        }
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
            .child(heading("MIDI devices"));
        if devices.is_empty() {
            return list.child(detail(
                "None connected. A device you plug in shows up here.",
            ));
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
