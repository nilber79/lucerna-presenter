//! TVs and projectors: how they are set up on the Outputs screen, and their
//! controls in the top bar's pop-up.

use gpui::{Context, Div, ElementId, FontWeight, SharedString, Stateful, div, prelude::*, px};
use lucerna_control::screen::State;
use lucerna_core::ALL_TVS;
use lucerna_storage::settings::TvSetting;

use crate::{
    arrange::Arranged,
    commands_page::{boxed, named, told},
    equipment::Tv,
    library_lists::new_id,
    library_screen::labeled,
    operator::OperatorWindow,
    outputs_screen::title,
    present::tooltip_view,
    theme,
    ui::{Choice, Field, TvPart, choice, detail, push_button},
};

/// How a TV can be controlled, as the settings call it and in words.
const KINDS: [(&str, &str); 5] = [
    ("lg", "LG (webOS)"),
    ("sony", "Sony Bravia"),
    ("roku", "Roku TV"),
    ("pjlink", "PJLink projector"),
    ("commands", "My own commands"),
];

/// How many HDMI inputs there are to choose from.
const INPUTS: u8 = 6;

/// What to set on the TV first.
fn prepare(kind: &str) -> &'static str {
    match kind {
        "sony" => {
            "On the TV, open Settings, Network, Home network, IP control. Set Authentication to \
             Normal and Pre-Shared Key, and choose a Pre-Shared Key: that is the key here. Turn on \
             Remote start too, so it can be turned on over the network. Names differ a little \
             from model to model."
        }
        "roku" => {
            "On the TV, open Settings, System, Advanced system settings, Control by mobile apps, \
             and turn it on. Turn on Fast TV start too, so it can be turned on over the network."
        }
        "pjlink" => {
            "Most network projectors speak PJLink. Turn it on in the projector\u{2019}s network \
             settings, with a standby mode that keeps the network on. The password is only needed \
             if one is set there."
        }
        "commands" => {
            "For everything else: make commands under Setup, Commands, and choose them here. \
             Lucerna can\u{2019}t know then whether the TV is on."
        }
        _ => {
            "On the TV, open Settings, go to Network and type 82888 on the remote. Turn on \
             Network IP Control and generate the keycode. Turn on Wake on LAN too. The keycode is \
             shown only once, so write it down. Older models don\u{2019}t have this."
        }
    }
}

/// The word for an input.
fn input_name(input: u8) -> String {
    match input {
        0 => "Leave as it is".into(),
        n => format!("HDMI {n}"),
    }
}

impl OperatorWindow {
    pub(crate) fn change_tv(
        &mut self,
        id: u32,
        change: impl FnOnce(&mut TvSetting),
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if let Some(tv) = s.tvs.iter_mut().find(|t| t.id == id) {
                        change(tv);
                    }
                },
                cx,
            )
        });
        cx.notify();
    }

    fn turn_tv(&mut self, id: u32, on: bool, cx: &mut Context<Self>) {
        let problem = self.equipment.update(cx, |e, cx| e.turn(id, on, cx));
        self.tell_problem(problem, cx);
    }

    fn tell_problem(&mut self, problem: Option<String>, cx: &mut Context<Self>) {
        if let Some(problem) = problem {
            self.document.update(cx, |d, cx| d.tell(problem, cx));
        }
        cx.notify();
    }

    /// The two buttons that turn a TV on and off, the one that holds lit.
    /// Two, since what it is doing isn't always known.
    fn tv_power(&self, id: u32, now: &Tv, cx: &mut Context<Self>) -> Div {
        let on = now.on();
        let button = |label: &'static str, to: bool, cx: &mut Context<Self>| {
            let lit = on == Some(to);
            push_button(format!("tv-{id}-{label}"), None, label, false)
                .when(lit && to, |d| d.border_color(theme::warm_gold()))
                .when(lit && !to, |d| d.border_color(theme::mist()))
                .when(!lit, |d| d.text_color(theme::mist()))
                .on_click(cx.listener(move |this, _, _, cx| this.turn_tv(id, to, cx)))
        };
        div()
            .flex()
            .flex_none()
            .gap_1()
            .child(button("On", true, cx))
            .child(button("Off", false, cx))
    }

    /// Every TV with its power and input, for the top bar's pop-up.
    pub(crate) fn tv_controls(&self, cx: &mut Context<Self>) -> Div {
        let tvs = self.settings.read(cx).get().tvs.clone();
        let mut rows = div().flex().flex_col().gap_2();
        for tv in &tvs {
            let id = tv.id;
            let now = self.equipment.read(cx).tv(id);
            let own = tv.kind == "commands";
            let inputs: Vec<Choice> = if own {
                Vec::new()
            } else {
                (1..=INPUTS)
                    .map(|n| {
                        choice(input_name(n), move |this: &mut Self, _, cx| {
                            let problem = this.equipment.update(cx, |e, cx| e.set_input(id, n, cx));
                            this.tell_problem(problem, cx);
                        })
                    })
                    .collect()
            };
            let input = if own {
                (tv.input_command > 0).then(|| {
                    div().child(
                        push_button(format!("tv-input-{id}"), None, "Set input", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let problem =
                                    this.equipment.update(cx, |e, cx| e.set_input(id, 1, cx));
                                this.tell_problem(problem, cx);
                            }),
                        ),
                    )
                })
            } else {
                let shown = match now {
                    Tv::Is(State::On(hdmi)) if hdmi > 0 => input_name(hdmi),
                    _ => "Input".into(),
                };
                Some(self.dropdown(format!("tv-input-{id}"), shown, 100.0, inputs, cx))
            };
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .min_h(px(44.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(tv.name.clone()))
                            .child(tv_status(id, own, &now)),
                    )
                    .children(input)
                    .child(self.tv_power(id, &now, cx)),
            );
        }
        let all = |label: &'static str, on: bool, cx: &mut Context<Self>| {
            push_button(format!("tvs-all-{on}"), None, label, false)
                .on_click(cx.listener(move |this, _, _, cx| this.turn_tv(ALL_TVS, on, cx)))
        };
        rows.when(tvs.len() > 1, |d| {
            d.child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(all("Turn all on", true, cx))
                    .child(all("Turn all off", false, cx)),
            )
        })
    }

    /// The part of the Outputs screen where TVs and projectors are set up.
    pub(crate) fn tvs_part(&self, cx: &mut Context<Self>) -> Div {
        let tvs = self.settings.read(cx).get().tvs.clone();
        let adds = KINDS
            .iter()
            .map(|(kind, label)| {
                choice(*label, move |this: &mut Self, window, cx| {
                    let id = new_id(this.settings.read(cx).get().tvs.iter().map(|t| t.id));
                    let name = format!("TV {id}");
                    let tv = TvSetting {
                        id,
                        name: name.clone(),
                        kind: kind.to_string(),
                        ..TvSetting::default()
                    };
                    this.settings
                        .update(cx, |s, cx| s.update(|s| s.tvs.push(tv), cx));
                    this.edit_field(Field::TvName(id), &name, window, cx);
                })
            })
            .collect();
        let mut col = div().flex().flex_col().gap_3().child(
            title(
                "TVs and projectors",
                "Turns TVs and projectors on and off over the network and sets their input. They \
                 have to be on the same network as this computer. The TV button in the top bar \
                 controls them, and actions and the calendar can too.",
            )
            .child(self.dropdown("add-tv", "Add a TV or projector", 210.0, adds, cx)),
        );
        for (index, tv) in tvs.iter().enumerate() {
            let card = self.tv_card(tv, cx);
            col = col.child(self.arranged(Arranged::Tvs, index, &tv.name, card, cx));
        }
        col
    }

    fn tv_card(&self, tv: &TvSetting, cx: &mut Context<Self>) -> Div {
        let id = tv.id;
        let now = self.equipment.read(cx).tv(id);
        let kinds = KINDS
            .iter()
            .map(|(kind, label)| {
                choice(*label, move |this: &mut Self, _, cx| {
                    this.change_tv(id, |t| t.kind = kind.to_string(), cx);
                    this.equipment.update(cx, |e, cx| e.changed(id, cx));
                })
            })
            .collect();
        let typed = |part, value: &str, empty, cx: &mut Context<Self>| {
            boxed(self.field(Field::TvText(id, part), value, empty, cx)).max_w(px(260.0))
        };
        let mut fields = div().flex().flex_col().gap_2().child(labeled(
            "Controlled as",
            told(
                self.dropdown(
                    format!("tv-kind-{id}"),
                    named(&KINDS, &tv.kind),
                    260.0,
                    kinds,
                    cx,
                ),
                "tv-prepare",
                prepare(&tv.kind),
            ),
        ));
        if tv.kind == "commands" {
            fields = fields
                .child(labeled(
                    "Turn on",
                    self.tv_command(tv, "on", tv.on_command, |t, c| t.on_command = c, cx),
                ))
                .child(labeled(
                    "Turn off",
                    self.tv_command(tv, "off", tv.off_command, |t, c| t.off_command = c, cx),
                ))
                .child(labeled(
                    "Set input",
                    self.tv_command(
                        tv,
                        "input",
                        tv.input_command,
                        |t, c| t.input_command = c,
                        cx,
                    ),
                ));
        } else {
            let inputs = (0..=INPUTS)
                .map(|n| {
                    choice(input_name(n), move |this: &mut Self, _, cx| {
                        this.change_tv(id, |t| t.input = n, cx)
                    })
                })
                .collect();
            let code = match tv.kind.as_str() {
                "lg" => Some(("Keycode", "8 letters and numbers")),
                "sony" => Some(("Pre-Shared Key", "As set on the TV")),
                "pjlink" => Some(("Password", "None")),
                _ => None,
            };
            fields = fields
                .child(labeled(
                    "IP address",
                    told(
                        typed(TvPart::Address, &tv.address, "192.168.1.50", cx),
                        "tv-address",
                        "It is in the TV\u{2019}s network settings. Have your router always give \
                         it the same one, or set a fixed one on the TV.",
                    ),
                ))
                .children(
                    code.map(|(name, empty)| {
                        labeled(name, typed(TvPart::Code, &tv.code, empty, cx))
                    }),
                )
                .children((tv.kind != "pjlink").then(|| {
                    labeled(
                        "MAC address",
                        told(
                            typed(TvPart::Mac, &tv.mac, "AA:BB:CC:DD:EE:FF", cx),
                            "tv-mac",
                            "Wakes the TV when it is off. It is in the TV\u{2019}s network \
                             settings; take the one for the connection in use, cable or Wi-Fi.",
                        ),
                    )
                }))
                .child(labeled(
                    "When turned on",
                    self.dropdown(
                        format!("tv-goes-{id}"),
                        input_name(tv.input),
                        150.0,
                        inputs,
                        cx,
                    ),
                ));
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .py_3()
            .rounded_lg()
            .border_1()
            .border_color(if now.on() == Some(true) {
                theme::warm_gold()
            } else {
                theme::line()
            })
            .bg(theme::deep_navy())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .w(px(190.0))
                            .flex_none()
                            .flex()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.field(Field::TvName(id), &tv.name, "Name", cx)),
                    )
                    .child(div().flex_1().min_w_0().child(tv_status(
                        id,
                        tv.kind == "commands",
                        &now,
                    )))
                    .child(self.tv_power(id, &now, cx))
                    .child(self.delete_button(
                        format!("tv-delete-{id}"),
                        "Delete this TV",
                        cx,
                        move |this, cx| {
                            this.settings
                                .update(cx, |s, cx| s.update(|s| s.tvs.retain(|t| t.id != id), cx))
                        },
                    )),
            )
            .child(fields)
    }

    /// Chooses the command that does something for a TV.
    fn tv_command(
        &self,
        tv: &TvSetting,
        what: &'static str,
        now: u32,
        set: fn(&mut TvSetting, u32),
        cx: &mut Context<Self>,
    ) -> Div {
        let id = tv.id;
        let commands = &self.settings.read(cx).get().commands;
        let shown = commands
            .iter()
            .find(|c| c.id == now)
            .map_or("None".to_string(), |c| c.name.clone());
        let choices = [(0, "None".to_string())]
            .into_iter()
            .chain(commands.iter().map(|c| (c.id, c.name.clone())))
            .map(|(command, name)| {
                choice(name, move |this: &mut Self, _, cx| {
                    this.change_tv(id, |t| set(t, command), cx)
                })
            })
            .collect();
        self.dropdown(format!("tv-{what}-{id}"), shown, 260.0, choices, cx)
    }
}

/// What a TV is doing, in a line.
fn tv_status(id: u32, own: bool, now: &Tv) -> Stateful<Div> {
    let words: SharedString = match now {
        Tv::Unknown if own => "Run by your commands".into(),
        now => now.words().into(),
    };
    let whole = words.to_string();
    detail(words)
        .id(ElementId::Name(format!("tv-status-{id}").into()))
        .tooltip(move |_, cx| tooltip_view(whole.clone(), cx))
        .truncate()
        .text_color(match now {
            Tv::Problem(_) => theme::alert(),
            now if now.on() == Some(true) => theme::warm_gold(),
            _ => theme::mist(),
        })
}
