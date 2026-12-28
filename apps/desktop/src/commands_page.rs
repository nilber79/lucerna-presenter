//! Setup's commands: what Lucerna sends to other equipment and programs,
//! and the button in the top bar that sends them.

use crate::language::{t, tf, tr};
use gpui::{Context, Div, ElementId, FontWeight, IntoElement, Stateful, div, prelude::*, px};
use lucerna_storage::settings::CommandSetting;

use crate::{
    arrange::{Arranged, listed_button},
    icons::icon,
    library_lists::new_id,
    library_screen::{Section, labeled, page, pick_side},
    operator::OperatorWindow,
    present::info,
    scrollbar::Scrolls,
    shell::BAR_HEIGHT,
    theme,
    ui::{
        Choice, CommandPart, Field, Popover, choice, detail, float, heading, icon_button,
        push_button,
    },
};

/// The kinds of commands: how the settings call them, what the operator
/// sees, and what a new one is called.
const KINDS: [(&str, &str); 6] = [
    ("web", tr!("Web request (HTTP)")),
    ("companion", "Companion"),
    ("obs", "OBS"),
    ("osc", "OSC"),
    ("midi", "MIDI"),
    ("text", tr!("Network text (TCP or UDP)")),
];

const METHODS: [(&str, &str); 3] = [("get", "GET"), ("post", "POST"), ("put", "PUT")];

const CARRIERS: [(&str, &str); 2] = [("tcp", "TCP"), ("udp", "UDP")];

const PRESSES: [(&str, &str); 3] = [
    ("press", tr!("Press the button")),
    ("down", tr!("Hold it down")),
    ("up", tr!("Let it go")),
];

const OBS: [(&str, &str); 10] = [
    ("scene", tr!("Go to a scene")),
    ("record_start", tr!("Start recording")),
    ("record_stop", tr!("Stop recording")),
    ("stream_start", tr!("Start streaming")),
    ("stream_stop", tr!("Stop streaming")),
    ("mute", tr!("Mute a source")),
    ("unmute", tr!("Unmute a source")),
    ("camera_start", tr!("Start the virtual camera")),
    ("camera_stop", tr!("Stop the virtual camera")),
    ("replay", tr!("Save the replay buffer")),
];

const MIDI: [(&str, &str); 5] = [
    ("note", tr!("Note, pressed and let go")),
    ("note_on", tr!("Note on")),
    ("note_off", tr!("Note off")),
    ("control", tr!("Control change")),
    ("program", tr!("Program change")),
];

/// The name for `key` in a list like [`KINDS`]; the first if it isn't there.
pub(crate) fn named(list: &[(&str, &'static str)], key: &str) -> &'static str {
    list.iter()
        .find(|(k, _)| *k == key)
        .or(list.first())
        .map_or("", |(_, name)| t(name))
}

/// A box around something typed in place, so it is seen to be one.
pub(crate) fn boxed(field: impl IntoElement) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .max_w(px(520.0))
        .min_h(px(32.0))
        .flex()
        .items_center()
        .px_3()
        .rounded_md()
        .border_1()
        .border_color(theme::line_strong())
        .bg(theme::raised())
        .text_size(px(13.0))
        .child(field)
}

/// `control` with an info icon after it.
pub(crate) fn told(control: impl IntoElement, id: &'static str, tip: &'static str) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap_2()
        .child(control)
        .child(info(id, tip))
}

impl OperatorWindow {
    pub(crate) fn change_command(
        &mut self,
        id: u32,
        change: impl FnOnce(&mut CommandSetting),
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if let Some(command) = s.commands.iter_mut().find(|c| c.id == id) {
                        change(command);
                    }
                },
                cx,
            )
        });
        cx.notify();
    }

    /// Adds a command and gives its id.
    fn add_command(&mut self, command: CommandSetting, cx: &mut Context<Self>) -> u32 {
        let id = new_id(self.settings.read(cx).get().commands.iter().map(|c| c.id));
        self.settings.update(cx, |s, cx| {
            s.update(|s| s.commands.push(CommandSetting { id, ..command }), cx)
        });
        self.ui.picked_id = Some(id);
        cx.notify();
        id
    }

    fn name_new_command(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let command = CommandSetting {
            name: t("New command").into(),
            ..CommandSetting::default()
        };
        let id = self.add_command(command, cx);
        self.edit_field(Field::CommandName(id), t("New command"), window, cx);
    }

    /// A drop-down list that sets something of a command to a key.
    fn command_choice(
        &self,
        name: &'static str,
        id: u32,
        list: &'static [(&'static str, &'static str)],
        now: &str,
        set: fn(&mut CommandSetting, String),
        cx: &mut Context<Self>,
    ) -> Div {
        let choices: Vec<Choice> = list
            .iter()
            .map(|(key, label)| {
                choice(t(label), move |this, _, cx| {
                    this.change_command(id, |c| set(c, key.to_string()), cx)
                })
            })
            .collect();
        self.dropdown(name, named(list, now), 230.0, choices, cx)
    }

    pub(crate) fn commands_section(&self, cx: &mut Context<Self>) -> Div {
        let commands = self.settings.read(cx).get().commands.clone();
        let picked = commands
            .iter()
            .find(|c| Some(c.id) == self.ui.picked_id)
            .or(commands.first())
            .cloned();
        let mut list = div()
            .id("command-list")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .px_4()
            .scrolls("command-list");
        for (index, command) in commands.iter().enumerate() {
            let id = command.id;
            let on = picked.as_ref().is_some_and(|p| p.id == id);
            let hidden = command.hidden;
            let row = div().child(
                div()
                    .id(ElementId::Name(format!("command-{id}").into()))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::raised())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui.picked_id = Some(id);
                        cx.notify();
                    }))
                    .child(icon("send", 16.0, theme::mist()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(command.name.clone()),
                    )
                    .when(hidden, |d| d.text_color(theme::mist()))
                    .children(hidden.then(|| icon("eye-off", 14.0, theme::mist()))),
            );
            list = list.child(self.arranged(Arranged::Commands, index, &command.name, row, cx));
        }
        div()
            .size_full()
            .flex()
            .child(
                pick_side("command-from")
                    .child(
                        page(
                            t("Commands"),
                            t(
                                "Things to send to other equipment and programs: lights, a video \
                             switcher, a sound desk, OBS or Companion. Send one from the top bar, \
                             or put it in an action or on the calendar.",
                            ),
                        )
                        .px_4()
                        .child(div().flex_1())
                        .child(
                            icon_button("command-new", "plus", t("New command"), false, true)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.name_new_command(window, cx)
                                })),
                        ),
                    )
                    .child(list),
            )
            .child(match picked {
                Some(command) => self.command_editor(&command, cx).into_any_element(),
                None => {
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(detail(t("No commands yet.")))
                        .child(
                            push_button("command-first", Some("plus"), t("New command"), true)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.name_new_command(window, cx)
                                })),
                        )
                        .into_any_element()
                }
            })
    }

    fn command_editor(&self, command: &CommandSetting, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = command.id;
        let copy = CommandSetting {
            name: tf("{} copy", &[&command.name]),
            ..command.clone()
        };
        let hidden = command.hidden;
        let outcome = self.equipment.read(cx).outcome(id).map(|sent| match sent {
            Ok(()) => detail(t("Sent.")),
            Err(problem) => detail(problem.clone()).text_color(theme::alert()),
        });
        let head = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.field(Field::CommandName(id), &command.name, t("Name"), cx)),
            )
            .child(
                push_button("command-send", Some("send"), t("Send now"), true).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.finish_typing(cx);
                        this.equipment.update(cx, |e, cx| {
                            e.send(id, cx);
                        });
                    }),
                ),
            )
            .child(
                icon_button("command-copy", "copy", t("Make a copy"), false, true).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.add_command(copy.clone(), cx);
                    }),
                ),
            )
            .child(
                listed_button("command-listed", hidden).on_click(cx.listener(
                    move |this, _, _, cx| this.change_command(id, |c| c.hidden = !hidden, cx),
                )),
            )
            .child(self.delete_button(
                "command-delete",
                t("Delete this command"),
                cx,
                move |this, cx| {
                    this.settings.update(cx, |s, cx| {
                        s.update(|s| s.commands.retain(|c| c.id != id), cx)
                    });
                    this.ui.picked_id = None;
                },
            ));
        let kind = self.command_choice(
            "command-kind",
            id,
            &KINDS,
            &command.kind,
            |c, key| c.kind = key,
            cx,
        );
        let how = |c: &mut CommandSetting, key| c.how = key;
        let typed = |this: &Self, part, value: &str, empty, cx: &mut Context<Self>| {
            this.boxed_field(Field::CommandText(id, part), value, empty, cx)
        };
        let mut fields = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(labeled(t("Sends"), kind));
        fields = match command.kind.as_str() {
            "osc" => fields
                .child(labeled(
                    t("To"),
                    told(
                        typed(
                            self,
                            CommandPart::Address,
                            &command.address,
                            "192.168.1.20:8000",
                            cx,
                        ),
                        "osc-to",
                        t("The IP address and port of the equipment, sent over UDP."),
                    ),
                ))
                .child(labeled(
                    t("OSC address"),
                    typed(self, CommandPart::Extra, &command.extra, "/cue/1/go", cx),
                ))
                .child(labeled(
                    t("Values"),
                    told(
                        typed(self, CommandPart::Text, &command.text, t("None"), cx),
                        "osc-values",
                        t("With spaces between them: 1 is a whole number, 0.5 a decimal number, \
                         true and false are switches, anything else is text. Put text with \
                         spaces in \"quotes\". A variable in braces, such as {Speaker}, sends \
                         its value."),
                    ),
                )),
            "companion" => fields
                .child(labeled(
                    t("To"),
                    told(
                        typed(
                            self,
                            CommandPart::Address,
                            &command.address,
                            "192.168.1.20",
                            cx,
                        ),
                        "companion-to",
                        t("The IP address of the computer with Companion, or localhost for this \
                         one. If its port isn\u{2019}t 8000, add it here, such as \
                         192.168.1.20:8888."),
                    ),
                ))
                .child(labeled(
                    t("Button"),
                    told(
                        typed(self, CommandPart::Text, &command.text, t("Such as 1/0/0"), cx),
                        "companion-button",
                        t("Its page, row and column, or empty to only set variables. Rows and columns count from 0, so 1/0/0 is \
                         the top left button of page 1, and 1/0/1 is the one to its right."),
                    ),
                ))
                .child(labeled(
                    t("Does"),
                    self.command_choice("command-how", id, &PRESSES, &command.how, how, cx),
                ))
                .child(self.companion_variables(command, cx)),
            "obs" => {
                let named = match command.how.as_str() {
                    "mute" | "unmute" => Some((t("Source"), "Mic/Aux")),
                    how if how == "scene" || OBS.iter().all(|(key, _)| *key != how) => {
                        Some((t("Scene"), t("Camera")))
                    }
                    _ => None,
                };
                fields
                    .child(labeled(
                        t("To"),
                        told(
                            typed(
                                self,
                                CommandPart::Address,
                                &command.address,
                                "192.168.1.20",
                                cx,
                            ),
                            "obs-to",
                            t("The IP address of the computer with OBS, or localhost for this one. \
                             In OBS, open Tools, WebSocket Server Settings, and turn the server \
                             on. If its port there isn\u{2019}t 4455, add it here, such as \
                             192.168.1.20:4460."),
                        ),
                    ))
                    .child(labeled(
                        t("Password"),
                        told(
                            typed(self, CommandPart::Extra, &command.extra, t("None"), cx),
                            "obs-password",
                            t("In OBS, click Show Connect Info in the WebSocket Server Settings."),
                        ),
                    ))
                    .child(labeled(
                        t("Does"),
                        self.command_choice("command-how", id, &OBS, &command.how, how, cx),
                    ))
                    .children(named.map(|(name, empty)| {
                        labeled(
                            name,
                            told(
                                typed(self, CommandPart::Text, &command.text, empty, cx),
                                "obs-name",
                                t("Its name exactly as in OBS. A variable in braces, such as \
                                 {Scene}, sends its value."),
                            ),
                        )
                    }))
            }
            "text" => fields
                .child(labeled(
                    t("Over"),
                    self.command_choice("command-how", id, &CARRIERS, &command.how, how, cx),
                ))
                .child(labeled(
                    t("To"),
                    typed(
                        self,
                        CommandPart::Address,
                        &command.address,
                        "192.168.1.20:4998",
                        cx,
                    ),
                ))
                .child(labeled(
                    t("Text"),
                    told(
                        typed(self, CommandPart::Text, &command.text, r"POWER ON\r", cx),
                        "text-codes",
                        t("Exactly this is sent. Much equipment wants a line end: type \\r, \\n or \
                         \\r\\n. A byte by its number is \\x and two hex digits, such as \\x1B; a \
                         backslash is \\\\. A variable in braces, such as {Speaker}, sends its \
                         value."),
                    ),
                )),
            "midi" => self.midi_fields(command, fields, cx),
            _ => {
                let method = if command.how.is_empty() {
                    "get"
                } else {
                    &command.how
                };
                let fields = fields
                    .child(labeled(
                        t("Method"),
                        self.command_choice("command-how", id, &METHODS, method, how, cx),
                    ))
                    .child(labeled(
                        t("Address"),
                        told(
                            typed(
                                self,
                                CommandPart::Address,
                                &command.address,
                                "http://192.168.1.20:8000/api/go",
                                cx,
                            ),
                            "web-address",
                            t("A variable in braces, such as {Speaker}, sends its value."),
                        ),
                    ))
                    .child(labeled(
                        t("Header"),
                        told(
                            typed(self, CommandPart::Extra, &command.extra, t("None"), cx),
                            "web-header",
                            t("Only if the equipment asks for one, such as Authorization: Bearer \
                             and a key."),
                        ),
                    ));
                if method == "get" {
                    fields
                } else {
                    fields.child(labeled(
                        t("Body"),
                        told(
                            typed(self, CommandPart::Text, &command.text, t("Empty"), cx),
                            "web-body",
                            t("What is sent along, often JSON. A variable in braces, such as \
                             {Speaker}, sends its value."),
                        ),
                    ))
                }
            }
        };
        div()
            .id("command-editor")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
            .scrolls("command-editor")
            .child(head)
            .child(fields)
            .children(outcome)
    }

    fn midi_fields(&self, command: &CommandSetting, fields: Div, cx: &mut Context<Self>) -> Div {
        let id = command.id;
        let devices: Vec<Choice> = self
            .equipment
            .read(cx)
            .midi_devices()
            .iter()
            .map(|name| {
                let device = name.clone();
                choice(name.clone(), move |this: &mut Self, _, cx| {
                    let device = device.clone();
                    this.change_command(id, |c| c.extra = device, cx)
                })
            })
            .collect();
        let shown = match (command.extra.as_str(), devices.is_empty()) {
            ("", true) => t("No MIDI device found").to_string(),
            ("", false) => t("(choose)").into(),
            (device, _) => device.into(),
        };
        let number = |name: &'static str,
                      value: u8,
                      least: i32,
                      most: i32,
                      set: fn(&mut CommandSetting, u8),
                      cx: &mut Context<Self>| {
            let now = (f32::from(value), 1.0);
            self.stepper(name, now, value.to_string(), cx, move |this, to, cx| {
                let value = (to.round() as i32).clamp(least, most) as u8;
                this.change_command(id, |c| set(c, value), cx)
            })
        };
        let (what, how_much) = match command.how.as_str() {
            "control" => (t("Controller"), Some(t("Value"))),
            "program" => (t("Program"), None),
            _ => (t("Note"), Some(t("Velocity"))),
        };
        fields
            .child(labeled(
                t("Device"),
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.dropdown("command-device", shown, 230.0, devices, cx))
                    .child(
                        icon_button(
                            "midi-again",
                            "refresh-cw",
                            t("Look for MIDI devices again"),
                            false,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.equipment.update(cx, |e, cx| e.find_midi(cx))
                        })),
                    ),
            ))
            .child(labeled(
                t("Message"),
                self.command_choice(
                    "command-how",
                    id,
                    &MIDI,
                    &command.how,
                    |c, key| c.how = key,
                    cx,
                ),
            ))
            .child(labeled(
                t("Channel"),
                number(
                    "midi-channel",
                    command.channel,
                    1,
                    16,
                    |c, n| c.channel = n,
                    cx,
                ),
            ))
            .child(labeled(
                what,
                told(
                    number(
                        "midi-number",
                        command.number,
                        0,
                        127,
                        |c, n| c.number = n,
                        cx,
                    ),
                    "midi-steps",
                    t(
                        "Click the number to type one. Numbers count from 0 to 127; equipment \
                     that counts from 1 shows one more.",
                    ),
                ),
            ))
            .children(how_much.map(|name| {
                labeled(
                    name,
                    number("midi-value", command.value, 0, 127, |c, n| c.value = n, cx),
                )
            }))
    }

    /// Whether the top bar has the button for TVs and commands.
    pub(crate) fn has_equipment(&self, cx: &Context<Self>) -> bool {
        let settings = self.settings.read(cx).get();
        !settings.tvs.is_empty() || settings.commands.iter().any(|c| !c.hidden)
    }

    /// The top bar's button for TVs, projectors and commands.
    pub(crate) fn equipment_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !self.has_equipment(cx) {
            return None;
        }
        let tvs = !self.settings.read(cx).get().tvs.is_empty();
        Some(
            icon_button(
                "equipment",
                if tvs { "tv" } else { "send" },
                if tvs {
                    t("TVs, projectors and commands")
                } else {
                    t("Commands")
                },
                self.ui.popover == Some(Popover::Equipment),
                true,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.toggle_popover(Popover::Equipment, cx);
                this.equipment.update(cx, |e, cx| e.look(cx));
            })),
        )
    }

    /// What the top bar's button opens: every TV with its power and input,
    /// and every command.
    pub(crate) fn equipment_popover(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get();
        let commands: Vec<CommandSetting> = settings
            .commands
            .iter()
            .filter(|c| !c.hidden)
            .cloned()
            .collect();
        let tvs = (!settings.tvs.is_empty()).then(|| self.tv_controls(cx));
        let mut sends = div().flex().flex_col().gap_1();
        for command in &commands {
            let id = command.id;
            let outcome = self.equipment.read(cx).outcome(id);
            let (word, ink) = match outcome {
                None => ("", theme::mist()),
                Some(Ok(())) => (t("Sent"), theme::mist()),
                Some(Err(_)) => (t("Not sent"), theme::alert()),
            };
            let problem = outcome.and_then(|o| o.as_ref().err()).cloned();
            sends = sends.child(
                div()
                    .id(ElementId::Name(format!("send-row-{id}").into()))
                    .flex()
                    .items_center()
                    .gap_3()
                    .min_h(px(36.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(command.name.clone()),
                    )
                    .child(detail(word).text_color(ink))
                    .when_some(problem, |d, problem| {
                        d.tooltip(move |_, cx| crate::present::tooltip_view(problem.clone(), cx))
                    })
                    .child(
                        push_button(format!("send-{id}"), Some("send"), t("Send"), false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.equipment.update(cx, |e, cx| {
                                    e.send(id, cx);
                                });
                            }),
                        ),
                    ),
            );
        }
        let gear = |id: &'static str, tip: &'static str| {
            icon_button(id, "settings", tip, false, true).size(px(28.0))
        };
        let head = |name: &'static str| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(heading(name))
        };
        float()
            .top(px(BAR_HEIGHT))
            .right(px(12.0))
            .w(px(440.0))
            .p_4()
            .flex()
            .flex_col()
            .gap_4()
            .children(tvs.map(|tvs| {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        head(t("TVs and projectors")).child(
                            gear("tv-settings", t("Set them up in Outputs")).on_click(
                                cx.listener(|this, _, _, cx| this.go_to(Section::Tvs, cx)),
                            ),
                        ),
                    )
                    .child(tvs)
            }))
            .children((!commands.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(head(t("Commands")).child(
                        gear("command-settings", t("Set them up in Setup")).on_click(
                            cx.listener(|this, _, _, cx| this.go_to(Section::Commands, cx)),
                        ),
                    ))
                    .child(
                        div()
                            .id("send-list")
                            .max_h(px(260.0))
                            .scrolls_over("send-list")
                            .child(sends),
                    )
            }))
    }
}
