//! Keyboard shortcuts: what each key does, and the Library's page to change
//! them. The show's keys and any action can have keys of the operator's
//! choice; file and editing keys are the usual ones and stay.

use gpui::{
    Action, App, Context, Div, KeyBinding, Keystroke, NoAction, Stateful, Window, div, prelude::*,
    px,
};
use lucerna_storage::settings::{Settings, ShortcutSetting};

use crate::{
    ClearSlide, CloseFile, GoLive, NewFile, Next, OpenFile, Previous, SaveFile, SaveFileAs,
    ToggleBlank, ToggleMeasurements,
    library_screen::page,
    operator::OperatorWindow,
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
        label: "Next slide",
        usual: &["right", "down", "space", "pagedown"],
    },
    Command {
        id: "previous",
        label: "Back a slide",
        usual: &["left", "up", "pageup"],
    },
    Command {
        id: "go",
        label: "Show the picked slide",
        usual: &["enter"],
    },
    Command {
        id: "clear_slide",
        label: "Clear the slide",
        usual: &["c"],
    },
    Command {
        id: "clear_background",
        label: "Clear the background",
        usual: &[],
    },
    Command {
        id: "clear_all",
        label: "Clear everything",
        usual: &[],
    },
    Command {
        id: "black",
        label: "Black on or off",
        usual: &["b"],
    },
    Command {
        id: "scripture",
        label: "Show a Bible passage",
        usual: &["s"],
    },
    Command {
        id: "search",
        label: "Find anything",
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
    COMMANDS
        .iter()
        .find(|c| c.id == what)
        .map(|c| c.usual.iter().map(|k| k.to_string()).collect())
        .unwrap_or_default()
}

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
        let action: &dyn Action = match command.id {
            "next" => &Next,
            "previous" => &Previous,
            "go" => &GoLive,
            "clear_slide" => &ClearSlide,
            "clear_background" => &ClearBackground,
            "clear_all" => &ClearEverything,
            "black" => &ToggleBlank,
            "scripture" => &FindPassage,
            _ => &QuickSearch,
        };
        add(keys_of(command.id, settings), action, cx);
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
            ("ctrl-", "Ctrl+"),
            (
                "alt-",
                if cfg!(target_os = "macos") {
                    "Option+"
                } else {
                    "Alt+"
                },
            ),
            ("shift-", "Shift+"),
            (
                "cmd-",
                if cfg!(target_os = "macos") {
                    "Cmd+"
                } else {
                    "Win+"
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
        "pageup" => "Page Up".into(),
        "pagedown" => "Page Down".into(),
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
        self.ui.keys_note = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Stops waiting for keys, if it was.
    pub(crate) fn stop_listening(&mut self, cx: &mut Context<Self>) {
        if self.ui.keys_for.take().is_some() {
            let settings = self.settings.read(cx).get().clone();
            bind_all(&settings, cx);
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
        let taken = FILE_KEYS.contains(&keys.as_str())
            || keys == "f9"
            || binding(&keys, Box::new(NoAction), None, cx).is_none();
        if taken {
            self.ui.keys_note = Some(format!(
                "{} can\u{2019}t be used here. Press other keys.",
                shown(&keys)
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
        self.ui.keys_note =
            before.map(|label| format!("{} did \u{201c}{label}\u{201d} before.", shown(&keys)));
        true
    }

    fn set_keys(&mut self, what: &str, keys: Vec<String>, cx: &mut Context<Self>) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| match s.shortcuts.iter_mut().find(|s| s.what == what) {
                    Some(own) => own.keys = keys,
                    None => s.shortcuts.push(ShortcutSetting {
                        what: what.to_string(),
                        keys,
                    }),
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
            .map(|c| (c.id.to_string(), c.label.to_string()))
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
                list = list.child(heading("Your actions").pt_4().pb_1());
            }
            let waiting = self.ui.keys_for.as_ref() == Some(&what);
            let keys = keys_of(&what, &settings);
            let changed = settings.shortcuts.iter().any(|s| s.what == what) && !in_actions;
            let mut caps = div().flex().flex_wrap().items_center().gap_2();
            for key in &keys {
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
                            crate::present::tooltip_view("Click to take this key off".into(), cx)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut keys = keys_of(&what, this.settings.read(cx).get());
                            keys.retain(|k| *k != gone);
                            this.set_keys(&what, keys, cx);
                        }))
                        .child(shown(key)),
                );
            }
            let add = what.clone();
            caps = caps.child(if waiting {
                div()
                    .px_2()
                    .py(px(3.0))
                    .rounded_md()
                    .border_1()
                    .border_color(theme::preview_blue())
                    .text_size(px(13.0))
                    .child("Press the keys\u{2026} (Esc to stop)")
                    .into_any_element()
            } else {
                icon_button(format!("keys-{what}"), "plus", "Add a key", false, true)
                    .size(px(28.0))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.listen_for_keys(add.clone(), window, cx);
                    }))
                    .into_any_element()
            });
            let back = what.clone();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .min_h(px(44.0))
                    .py_1()
                    .border_b_1()
                    .border_color(theme::line())
                    .child(div().w(px(330.0)).flex_none().child(label))
                    .child(caps.flex_1())
                    .children(changed.then(|| {
                        push_button(format!("keys-back-{what}"), None, "Usual keys", false)
                            .h(px(28.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.update(cx, |s, cx| {
                                    s.update(|s| s.shortcuts.retain(|s| s.what != back), cx)
                                });
                                let settings = this.settings.read(cx).get().clone();
                                bind_all(&settings, cx);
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
            .overflow_y_scroll()
            .child(page(
                "Shortcuts",
                "Keys for running the show. They work in every window, but not while you type \
                 in a text box, unless they use Ctrl, Alt or Cmd. Actions you make in the Library \
                 can have keys too.",
            ))
            .children(
                self.ui
                    .keys_note
                    .clone()
                    .map(|note| div().text_color(theme::gold_light()).child(note)),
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
            keys: vec![],
        });
        assert!(keys_of("black", &settings).is_empty());
    }
}
