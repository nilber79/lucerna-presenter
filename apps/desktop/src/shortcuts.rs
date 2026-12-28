//! Keyboard shortcuts: what each key does, and the Library's page to change
//! them. The show's keys and any action can have keys of the operator's
//! choice; file and editing keys are the usual ones and stay.

use crate::language::{t, tf, tr};
use gpui::{
    Action, App, Context, Div, KeyBinding, Keystroke, NoAction, Stateful, Window, div, prelude::*,
    px,
};
use lucerna_storage::settings::{Settings, ShortcutSetting};

use crate::{
    ClearSlide, CloseFile, GoLive, NewFile, Next, OpenFile, Previous, SaveFile, SaveFileAs,
    ToggleBlank, ToggleMeasurements,
    library_screen::page,
    midi_part::{self, by_number},
    operator::OperatorWindow,
    scrollbar::Scrolls,
    slide_editor, text_edit, theme,
    ui::{heading, icon_button, push_button},
};

/// Runs one of the operator's actions.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = lucerna, no_json)]
pub struct RunShortcut {
    /// The action's id.
    pub id: u32,
}

gpui::actions!(
    lucerna,
    [
        /// Take everything off the screens.
        ClearEverything,
        /// Clear the background layer.
        ClearBackground,
        /// Find anything.
        QuickSearch,
        /// Show a Bible passage.
        FindPassage,
    ]
);

/// Something with keys that can be changed.
struct Command {
    id: &'static str,
    label: &'static str,
    /// Its keys until the operator picks others.
    usual: &'static [&'static str],
}

#[cfg(target_os = "macos")]
const FIND: &str = "cmd-f";
#[cfg(not(target_os = "macos"))]
const FIND: &str = "ctrl-f";

const COMMANDS: [Command; 9] = [
    Command {
        id: "next",
        label: tr!("Next slide"),
        usual: &["right", "down", "space", "pagedown"],
    },
    Command {
        id: "previous",
        label: tr!("Back a slide"),
        usual: &["left", "up", "pageup"],
    },
    Command {
        id: "go",
        label: tr!("Show the picked slide"),
        usual: &["enter"],
    },
    Command {
        id: "clear_slide",
        label: tr!("Clear the slide"),
        usual: &["c"],
    },
    Command {
        id: "clear_background",
        label: tr!("Clear the background"),
        usual: &[],
    },
    Command {
        id: "clear_all",
        label: tr!("Clear everything"),
        usual: &[],
    },
    Command {
        id: "black",
        label: tr!("Black on or off"),
        usual: &["b"],
    },
    Command {
        id: "scripture",
        label: tr!("Show a Bible passage"),
        usual: &["s"],
    },
    Command {
        id: "search",
        label: tr!("Find anything"),
        usual: &[FIND],
    },
];

/// New, Open, Save, Save as and Close: Cmd on macOS, Ctrl elsewhere.
#[cfg(target_os = "macos")]
const FILE_KEYS: [&str; 5] = ["cmd-n", "cmd-o", "cmd-s", "cmd-shift-s", "cmd-w"];
#[cfg(not(target_os = "macos"))]
const FILE_KEYS: [&str; 5] = ["ctrl-n", "ctrl-o", "ctrl-s", "ctrl-shift-s", "ctrl-w"];

/// The keys that do `what`: the operator's own, or the usual ones.
fn keys_of(what: &str, settings: &Settings) -> Vec<String> {
    if let Some(own) = settings.shortcuts.iter().find(|s| s.what == what) {
        return own.keys.clone();
    }
    usual(what)
}

/// The keys `what` has until the operator picks others.
fn usual(what: &str) -> Vec<String> {
    COMMANDS
        .iter()
        .find(|c| c.id == what)
        .map(|c| c.usual.iter().map(|k| k.to_string()).collect())
        .unwrap_or_default()
}

/// The MIDI presses that do `what`.
fn midi_of(what: &str, settings: &Settings) -> Vec<String> {
    settings
        .shortcuts
        .iter()
        .find(|s| s.what == what)
        .map(|s| s.midi.clone())
        .unwrap_or_default()
}

const BY_NUMBER_TIP: &str = tr!(
    "For a sequencer or another program that sends MIDI. A note or \
     control carries the number in its value (velocity): 3 shows the third one. With a program \
     change, the program is the number. Slides are counted in the item that is live."
);

/// The first keys that do `what`, as people write them.
pub(crate) fn keys_shown(what: &str, settings: &Settings) -> Option<String> {
    keys_of(what, settings).first().map(|k| shown(k))
}

/// A binding, if `keys` can be read. Settings can come from another
/// version, so a bad one is passed over instead of stopping the app.
fn binding(
    keys: &str,
    action: Box<dyn Action>,
    context: Option<&str>,
    cx: &App,
) -> Option<KeyBinding> {
    let context = context
        .and_then(|c| gpui::KeyBindingContextPredicate::parse(c).ok())
        .map(Into::into);
    KeyBinding::load(keys, action, context, false, None, cx).ok()
}

/// Whether typing `keys` in a text box is typing.
fn types_text(keys: &str) -> bool {
    !["ctrl-", "cmd-", "alt-", "win-", "super-", "fn-"]
        .iter()
        .any(|m| keys.contains(m))
        && {
            let key = keys.trim_start_matches("shift-");
            key.chars().count() == 1 || matches!(key, "space" | "pageup" | "pagedown")
        }
}

/// Binds every key of the app, forgetting the ones before.
pub fn bind_all(settings: &Settings, cx: &mut App) {
    cx.clear_key_bindings();
    let mut show: Vec<KeyBinding> = Vec::new();
    let mut typed: Vec<KeyBinding> = Vec::new();
    let mut add = |keys: Vec<String>, action: &dyn Action, cx: &App| {
        for key in keys {
            show.extend(binding(&key, action.boxed_clone(), None, cx));
            if types_text(&key) {
                typed.extend(binding(
                    &key,
                    Box::new(NoAction),
                    Some(text_edit::CONTEXT),
                    cx,
                ));
            }
        }
    };
    for command in &COMMANDS {
        if let Some(action) = action_for(command.id) {
            add(keys_of(command.id, settings), action.as_ref(), cx);
        }
    }
    for own in &settings.shortcuts {
        if let Some(id) = action_id(&own.what) {
            add(own.keys.clone(), &RunShortcut { id }, cx);
        }
    }
    cx.bind_keys(show);
    cx.bind_keys([
        KeyBinding::new("f9", ToggleMeasurements, None),
        KeyBinding::new(FILE_KEYS[0], NewFile, None),
        KeyBinding::new(FILE_KEYS[1], OpenFile, None),
        KeyBinding::new(FILE_KEYS[2], SaveFile, None),
        KeyBinding::new(FILE_KEYS[3], SaveFileAs, None),
        KeyBinding::new(FILE_KEYS[4], CloseFile, None),
    ]);
    // After the show keys: a binding without a context counts as deep as
    // the focused element, so on a tie the later binding wins, and inside a
    // text box the box's keys must.
    text_edit::bind_keys(cx);
    slide_editor::bind_keys(cx);
    cx.bind_keys(typed);
}

/// What the window is told when `what` is asked for.
pub(crate) fn action_for(what: &str) -> Option<Box<dyn Action>> {
    Some(match what {
        "next" => Box::new(Next),
        "previous" => Box::new(Previous),
        "go" => Box::new(GoLive),
        "clear_slide" => Box::new(ClearSlide),
        "clear_background" => Box::new(ClearBackground),
        "clear_all" => Box::new(ClearEverything),
        "black" => Box::new(ToggleBlank),
        "scripture" => Box::new(FindPassage),
        "search" => Box::new(QuickSearch),
        _ => Box::new(RunShortcut {
            id: action_id(what)?,
        }),
    })
}

fn action_id(what: &str) -> Option<u32> {
    what.strip_prefix("action:")?.parse().ok()
}

/// The keys pressed, the way settings keep them.
fn written(key: &Keystroke) -> String {
    let m = &key.modifiers;
    let mut out = String::new();
    for (on, name) in [
        (m.control, "ctrl-"),
        (m.alt, "alt-"),
        (m.shift, "shift-"),
        (m.platform, "cmd-"),
    ] {
        if on {
            out += name;
        }
    }
    out + &key.key
}

/// Keys as people write them: "Ctrl+Shift+S".
pub(crate) fn shown(keys: &str) -> String {
    let mut rest = keys;
    let mut out = String::new();
    loop {
        let found = [
            ("ctrl-", t("Ctrl+")),
            (
                "alt-",
                if cfg!(target_os = "macos") {
                    t("Option+")
                } else {
                    t("Alt+")
                },
            ),
            ("shift-", t("Shift+")),
            (
                "cmd-",
                if cfg!(target_os = "macos") {
                    t("Cmd+")
                } else {
                    t("Win+")
                },
            ),
        ]
        .iter()
        .find_map(|(m, name)| Some((rest.strip_prefix(m)?, *name)));
        match found {
            Some((less, name)) => {
                rest = less;
                out += name;
            }
            None => break,
        }
    }
    let key = match rest {
        "left" => "\u{2190}".to_string(),
        "right" => "\u{2192}".into(),
        "up" => "\u{2191}".into(),
        "down" => "\u{2193}".into(),
        "pageup" => t("Page Up").into(),
        "pagedown" => t("Page Down").into(),
        key => {
            let mut chars = key.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default()
        }
    };
    out + &key
}

impl OperatorWindow {
    /// Waits for the keys that shall do `what`.
    fn listen_for_keys(&mut self, what: String, window: &mut Window, cx: &mut Context<Self>) {
        // With no key bound to anything, the next press only comes here.
        cx.clear_key_bindings();
        self.ui.keys_for = Some(what);
        self.ui.midi_by_hand = None;
        self.ui.keys_note = None;
        self.follow_midi(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Stops waiting for keys, if it was.
    pub(crate) fn stop_listening(&mut self, cx: &mut Context<Self>) {
        if self.ui.keys_for.take().is_some() {
            let settings = self.settings.read(cx).get().clone();
            bind_all(&settings, cx);
            self.follow_midi(cx);
            cx.notify();
        }
    }

    /// Takes a key press while waiting for one. Returns whether it did.
    pub(crate) fn take_keys(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(what) = self.ui.keys_for.clone() else {
            return false;
        };
        let keys = written(key);
        if keys == "escape" {
            self.stop_listening(cx);
            return true;
        }
        if by_number(&what) {
            self.ui.keys_note = Some(t("This needs MIDI: a key has no number to send.").into());
            cx.notify();
            return true;
        }
        let taken = FILE_KEYS.contains(&keys.as_str())
            || keys == "f9"
            || binding(&keys, Box::new(NoAction), None, cx).is_none();
        if taken {
            self.ui.keys_note = Some(tf(
                "{} can\u{2019}t be used here. Press other keys.",
                &[&shown(&keys)],
            ));
            cx.notify();
            return true;
        }
        let mut before = None;
        for (other, label) in self.shortcut_list(cx) {
            if other != what {
                let mut has = keys_of(&other, self.settings.read(cx).get());
                if has.contains(&keys) {
                    has.retain(|k| *k != keys);
                    before = Some(label);
                    self.set_keys(&other, has, cx);
                }
            }
        }
        let mut has = keys_of(&what, self.settings.read(cx).get());
        if !has.contains(&keys) {
            has.push(keys.clone());
        }
        self.set_keys(&what, has, cx);
        self.stop_listening(cx);
        self.ui.keys_note = before.map(|label| {
            tf(
                "{} did \u{201c}{label}\u{201d} before.",
                &[&shown(&keys), &label],
            )
        });
        true
    }

    /// Gives the MIDI press to what is waiting for keys.
    pub(crate) fn take_midi(&mut self, press: &str, cx: &mut Context<Self>) {
        let Some(what) = self.ui.keys_for.clone() else {
            return;
        };
        self.give_midi(&what, press, cx);
        self.stop_listening(cx);
    }

    /// Lets the MIDI message `press` do `what`, and nothing else anymore.
    pub(crate) fn give_midi(&mut self, what: &str, press: &str, cx: &mut Context<Self>) {
        let mut before = None;
        for (other, label) in self.shortcut_list(cx) {
            let mut has = midi_of(&other, self.settings.read(cx).get());
            if other != what && has.iter().any(|m| m == press) {
                has.retain(|m| m != press);
                before = Some(label);
                self.set_midi(&other, has, cx);
            }
        }
        let mut has = midi_of(what, self.settings.read(cx).get());
        if !has.iter().any(|m| m == press) {
            has.push(press.to_string());
        }
        self.set_midi(what, has, cx);
        let any = by_number(what);
        self.ui.keys_note = before.map(|label| {
            tf(
                "{} did \u{201c}{label}\u{201d} before.",
                &[&midi_part::shown(press, any), &label],
            )
        });
    }

    fn set_midi(&mut self, what: &str, midi: Vec<String>, cx: &mut Context<Self>) {
        let keys = keys_of(what, self.settings.read(cx).get());
        self.set_shortcut(what, keys, midi, cx);
    }

    fn set_keys(&mut self, what: &str, keys: Vec<String>, cx: &mut Context<Self>) {
        let midi = midi_of(what, self.settings.read(cx).get());
        self.set_shortcut(what, keys, midi, cx);
    }

    fn set_shortcut(
        &mut self,
        what: &str,
        keys: Vec<String>,
        midi: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    s.shortcuts.retain(|s| s.what != what);
                    // What is as usual isn't kept, so it follows new versions.
                    if keys != usual(what) || !midi.is_empty() {
                        s.shortcuts.push(ShortcutSetting {
                            what: what.to_string(),
                            keys,
                            midi,
                        });
                    }
                },
                cx,
            )
        });
        let settings = self.settings.read(cx).get().clone();
        bind_all(&settings, cx);
    }

    /// Everything that can have keys: its id and name.
    fn shortcut_list(&self, cx: &Context<Self>) -> Vec<(String, String)> {
        COMMANDS
            .iter()
            .map(|c| (c.id, c.label))
            .chain(midi_part::BY_NUMBER)
            .map(|(id, label)| (id.to_string(), t(label).to_string()))
            .chain(
                self.sequences
                    .read(cx)
                    .list()
                    .iter()
                    .map(|a| (format!("action:{}", a.id), a.name.clone())),
            )
            .collect()
    }

    /// The Library's shortcuts page.
    pub(crate) fn shortcuts_section(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let settings = self.settings.read(cx).get().clone();
        let mut list = div().flex().flex_col();
        let all = self.shortcut_list(cx);
        let mut in_actions = false;
        for (what, label) in all {
            if !in_actions && action_id(&what).is_some() {
                in_actions = true;
                list = list.child(heading(t("Your actions")).pt_4().pb_1());
            }
            let waiting = self.ui.keys_for.as_ref() == Some(&what);
            let keys = keys_of(&what, &settings);
            let midi = midi_of(&what, &settings);
            let numbered = by_number(&what);
            let changed = keys != usual(&what) && !in_actions;
            let mut caps = div().flex().flex_wrap().items_center().gap_2();
            let all = (keys.iter().map(|k| (k, false))).chain(midi.iter().map(|m| (m, true)));
            for (key, from_midi) in all {
                let (what, gone) = (what.clone(), key.clone());
                caps = caps.child(
                    div()
                        .id(gpui::ElementId::Name(format!("cap-{what}-{key}").into()))
                        .px_2()
                        .py(px(3.0))
                        .rounded_md()
                        .border_1()
                        .border_color(theme::line_strong())
                        .bg(theme::raised())
                        .text_size(px(13.0))
                        .cursor_pointer()
                        .hover(|s| s.border_color(theme::alert()))
                        .tooltip(|_, cx| {
                            crate::present::tooltip_view(t("Click to take this off").into(), cx)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let settings = this.settings.read(cx).get();
                            if from_midi {
                                let mut midi = midi_of(&what, settings);
                                midi.retain(|m| *m != gone);
                                this.set_midi(&what, midi, cx);
                            } else {
                                let mut keys = keys_of(&what, settings);
                                keys.retain(|k| *k != gone);
                                this.set_keys(&what, keys, cx);
                            }
                        }))
                        .child(if from_midi {
                            midi_part::shown(key, numbered)
                        } else {
                            shown(key)
                        }),
                );
            }
            let add = what.clone();
            let by_hand = self.ui.midi_by_hand.as_ref().filter(|m| m.what == what);
            caps = caps.child(if let Some(message) = by_hand {
                self.midi_by_hand(message, cx).into_any_element()
            } else if waiting {
                let hand = what.clone();
                let listening = div()
                    .px_2()
                    .py(px(3.0))
                    .rounded_md()
                    .border_1()
                    .border_color(theme::preview_blue())
                    .text_size(px(13.0))
                    .child(if numbered {
                        t("Press something on the MIDI device\u{2026} (Esc to stop)")
                    } else {
                        t("Press the keys, or a MIDI button\u{2026} (Esc to stop)")
                    });
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(listening)
                    .child(
                        push_button(
                            format!("midi-hand-{what}"),
                            None,
                            t("Enter a MIDI message"),
                            false,
                        )
                        .h(px(28.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.stop_listening(cx);
                            this.ui.midi_by_hand = Some(midi_part::ByHand::new(&hand));
                            cx.notify();
                        })),
                    )
                    .into_any_element()
            } else {
                icon_button(
                    format!("keys-{what}"),
                    "plus",
                    if numbered {
                        t("Add a MIDI message")
                    } else {
                        t("Add a key or MIDI button")
                    },
                    false,
                    true,
                )
                .size(px(28.0))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.listen_for_keys(add.clone(), window, cx);
                }))
                .into_any_element()
            });
            let back = what.clone();
            list =
                list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_4()
                        .min_h(px(44.0))
                        .py_1()
                        .border_b_1()
                        .border_color(theme::line())
                        .child(
                            div()
                                .w(px(330.0))
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(label)
                                .children(numbered.then(|| {
                                    crate::present::info(t("By number"), t(BY_NUMBER_TIP))
                                })),
                        )
                        .child(caps.flex_1())
                        .children(changed.then(|| {
                            push_button(format!("keys-back-{what}"), None, t("Usual keys"), false)
                                .h(px(28.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_keys(&back, usual(&back), cx);
                                }))
                        })),
                );
        }
        div()
            .id("shortcuts")
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
            .scrolls("shortcuts")
            .child(page(
                t("Shortcuts"),
                t(
                    "Keys for running the show. They work in every window, but not while you type \
                 in a text box, unless they use Ctrl, Alt or Cmd. Actions you make in the Library \
                 can have keys too. Click + and press the keys. To use a pad or button of a MIDI \
                 device (a small keyboard or pad controller, or another program that sends MIDI), \
                 click + and press it there, or enter the message it sends.",
                ),
            ))
            .child(self.midi_devices(cx))
            .children(
                self.ui
                    .keys_note
                    .clone()
                    .map(|note| div().text_color(theme::soft_gold()).child(note)),
            )
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_read_well_and_typing_keys_are_known() {
        assert_eq!(shown("shift-s"), "Shift+S");
        assert_eq!(shown("pagedown"), "Page Down");
        assert!(types_text("c") && types_text("shift-c") && types_text("space"));
        assert!(!types_text("ctrl-c") && !types_text("f5") && !types_text("alt-1"));
    }

    #[test]
    fn own_keys_replace_the_usual_ones() {
        let mut settings = Settings::default();
        assert_eq!(keys_of("black", &settings), ["b"]);
        settings.shortcuts.push(ShortcutSetting {
            what: "black".into(),
            ..Default::default()
        });
        assert!(keys_of("black", &settings).is_empty());
    }
}
