//! TVs and projectors: how they are set up on the Outputs screen, and their
//! controls in the top bar's pop-up.

use crate::language::{t, tf, tr};
use gpui::{Context, Div, ElementId, FontWeight, MouseButton, Stateful, div, prelude::*, px};
use lucerna_control::screen::State;
use lucerna_core::ALL_TVS;
use lucerna_storage::settings::{TvGroupSetting, TvSetting};

use crate::{
    arrange::Arranged,
    commands_page::{named, told},
    equipment::Tv,
    icons::icon,
    library_lists::new_id,
    library_screen::{Section, labeled, side},
    operator::OperatorWindow,
    outputs_screen::{listed_row, section_page, title},
    present::tooltip_view,
    run_list::Ghost,
    scrollbar::Scrolls,
    shell::power_pill,
    theme,
    ui::{Choice, Field, TvPart, choice, context_row, detail, icon_button, push_button},
};

/// How a TV can be controlled, as the settings call it and in words.
const KINDS: [(&str, &str); 5] = [
    ("lg", "LG (webOS)"),
    ("sony", "Sony Bravia"),
    ("roku", "Roku TV"),
    ("pjlink", tr!("PJLink projector")),
    ("commands", tr!("My own commands")),
];

/// How many HDMI inputs there are to choose from.
const INPUTS: u8 = 6;

/// What to set on the TV first.
fn prepare(kind: &str) -> &'static str {
    match kind {
        "sony" => t(
            "On the TV, open Settings, Network, Home network, IP control. Set Authentication to \
             Normal and Pre-Shared Key, and choose a Pre-Shared Key: that is the key here. Turn on \
             Remote start too, so it can be turned on over the network. Names differ a little \
             from model to model.",
        ),
        "roku" => t(
            "On the TV, open Settings, System, Advanced system settings, Control by mobile apps, \
             and turn it on. Turn on Fast TV start too, so it can be turned on over the network.",
        ),
        "pjlink" => t(
            "Most network projectors speak PJLink. Turn it on in the projector\u{2019}s network \
             settings, with a standby mode that keeps the network on. The password is only needed \
             if one is set there.",
        ),
        "commands" => t(
            "For everything else: make commands under Setup, Commands, and choose them here. \
             Lucerna can\u{2019}t know then whether the TV is on.",
        ),
        _ => t(
            "On the TV, open Settings, go to Network and type 82888 on the remote. Turn on \
             Network IP Control and generate the keycode. Turn on Wake on LAN too. The keycode is \
             shown only once, so write it down. Older models don\u{2019}t have this.",
        ),
    }
}

/// The word for an input.
fn input_name(input: u8) -> String {
    match input {
        0 => t("Leave as it is").into(),
        n => tf("HDMI {n}", &[&n]),
    }
}

/// TVs dragged onto a group, by id.
struct TvDrag(Vec<u32>);

impl OperatorWindow {
    /// Picks a TV; with Ctrl or Shift several, to drag them together.
    fn pick_tv(&mut self, id: u32, keys: gpui::Modifiers, cx: &mut Context<Self>) {
        let tvs: Vec<u32> = {
            let settings = self.settings.read(cx).get();
            settings.tvs.iter().map(|t| t.id).collect()
        };
        let first = self
            .ui
            .picked_id
            .filter(|id| tvs.contains(id))
            .or(tvs.first().copied());
        let several = &mut self.ui.picked_tvs;
        several.retain(|t| tvs.contains(t));
        if keys.shift {
            let place = |id: Option<u32>| tvs.iter().position(|t| Some(*t) == id);
            if let (Some(a), Some(b)) = (place(first), place(Some(id))) {
                *several = tvs[a.min(b)..=a.max(b)].to_vec();
            }
        } else if keys.secondary(cx) {
            if several.is_empty() {
                several.extend(first);
            }
            if several.contains(&id) {
                several.retain(|t| *t != id);
            } else {
                several.push(id);
            }
            self.ui.picked_id = Some(id);
        } else {
            several.clear();
            self.ui.picked_id = Some(id);
        }
        cx.notify();
    }

    fn add_to_group(&mut self, group: u32, tvs: &[u32], cx: &mut Context<Self>) {
        self.change_tv_group(
            group,
            |g| {
                for tv in tvs {
                    if !g.tvs.contains(tv) {
                        g.tvs.push(*tv);
                    }
                }
            },
            cx,
        );
        self.ui.picked_tvs.clear();
    }

    /// The right-click menu of a TV in the list.
    fn tv_menu(&mut self, id: u32, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let mut tvs = self.ui.picked_tvs.clone();
        if !tvs.contains(&id) {
            tvs = vec![id];
        }
        let (on, off) = (tvs.clone(), tvs.clone());
        let mut rows = vec![
            context_row("tv", t("Turn on"), move |this, _, cx| {
                on.iter().for_each(|id| this.turn_tv(*id, true, cx))
            }),
            context_row("monitor-off", t("Turn off"), move |this, _, cx| {
                off.iter().for_each(|id| this.turn_tv(*id, false, cx))
            }),
        ];
        for group in &self.settings.read(cx).get().tv_groups {
            let (id, tvs) = (group.id, tvs.clone());
            if !tvs.iter().all(|t| group.tvs.contains(t)) {
                rows.push(context_row(
                    "group",
                    tf("Add to {}", &[&group.name]),
                    move |this, _, cx| this.add_to_group(id, &tvs, cx),
                ));
            }
        }
        let settings = self.settings.read(cx).get();
        let title = match settings.tvs.iter().find(|t| t.id == id) {
            _ if tvs.len() > 1 => tf("{} TVs", &[&tvs.len()]),
            Some(tv) => tv.name.clone(),
            None => String::new(),
        };
        self.open_context(at, title, rows, cx);
    }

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

    /// The switch of a TV or of several, the same one outputs have. A
    /// right-click offers on and off by themselves, for when what it says
    /// can't be right: some TVs don't tell what they are doing.
    fn tv_switch(
        &self,
        id: u32,
        on: Option<bool>,
        word: impl Into<gpui::SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let to = on != Some(true);
        // Not over the open right-click menu.
        let menu = self.ui.context.is_some();
        power_pill(format!("tv-switch-{id}"), !to, word)
            .when(!menu, |d| {
                d.tooltip(move |_, cx| {
                    let tip = if to {
                        t("Click to turn on. Right-click for more.")
                    } else {
                        t("Click to turn off. Right-click for more.")
                    };
                    tooltip_view(tip.into(), cx)
                })
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.turn_tv(id, to, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let mut rows = vec![
                        context_row("tv", t("Turn on"), move |this, _, cx| {
                            this.turn_tv(id, true, cx)
                        }),
                        context_row("monitor-off", t("Turn off"), move |this, _, cx| {
                            this.turn_tv(id, false, cx)
                        }),
                    ];
                    // On their page the settings are right there.
                    let there = this.screen == crate::operator::Screen::Outputs
                        && this.ui.section == Section::Tvs
                        && this.ui.popover.is_none();
                    if !there {
                        rows.push(context_row(
                            "settings",
                            t("Settings"),
                            move |this, _, cx| {
                                this.go_to(Section::Tvs, cx);
                                this.ui.picked_id = Some(id);
                            },
                        ));
                    }
                    let tvs = &this.settings.read(cx).get().tvs;
                    let title = tvs.iter().find(|t| t.id == id).map(|t| t.name.clone());
                    this.open_context(e.position, title.unwrap_or_default(), rows, cx);
                }),
            )
    }

    /// The switch of one TV. One that is run by the operator's commands never
    /// says what it is doing, so it has on and off by themselves: one switch
    /// would have to guess which is meant.
    fn one_tv_switch(&self, tv: &TvSetting, now: &Tv, cx: &mut Context<Self>) -> Div {
        let id = tv.id;
        let row = div().flex().flex_none().gap_1();
        if tv.kind != "commands" {
            return row.child(self.tv_switch(id, now.on(), word(now), cx));
        }
        let button = |label: &'static str, to: bool, cx: &mut Context<Self>| {
            power_pill(
                format!("tv-{label}-{id}"),
                to && now.on() == Some(true),
                label,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.turn_tv(id, to, cx)
            }))
        };
        row.child(button(t("On"), true, cx))
            .child(button(t("Off"), false, cx))
    }

    /// The switch of several TVs together.
    fn tvs_switch(&self, id: u32, tvs: &[u32], cx: &mut Context<Self>) -> Stateful<Div> {
        let (on, count) = self.equipment.read(cx).together(tvs);
        let word = match on {
            Some(true) => t("On").to_string(),
            Some(false) => t("Off").into(),
            None => tf("{count} of {} on", &[&count, &tvs.len()]),
        };
        self.tv_switch(id, on, word, cx)
    }

    /// The list of inputs that sends a TV or several to one.
    fn tv_input(&self, id: u32, shown: String, cx: &mut Context<Self>) -> Div {
        let inputs: Vec<Choice> = (1..=INPUTS)
            .map(|n| {
                choice(input_name(n), move |this: &mut Self, _, cx| {
                    let problem = this.equipment.update(cx, |e, cx| e.set_input(id, n, cx));
                    this.tell_problem(problem, cx);
                })
            })
            .collect();
        self.dropdown(format!("tv-input-{id}"), shown, 100.0, inputs, cx)
    }

    /// Every group and TV with its power and input, for the top bar's
    /// pop-up.
    pub(crate) fn tv_controls(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let settings = self.settings.read(cx).get();
        let (tvs, groups) = (settings.tvs.clone(), settings.tv_groups.clone());
        let row = |name: String, note: Option<Div>| {
            div().flex().items_center().gap_3().min_h(px(36.0)).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(name))
                    .children(note),
            )
        };
        // As wide as the longest word, so the lists before it line up.
        let switches = || div().w(px(104.0)).flex_none().flex();
        let mut rows = div()
            .id("tv-rows")
            .max_h(px(420.0))
            .scrolls_over("tv-rows")
            .flex()
            .flex_col()
            .gap_2();
        let mut together: Vec<(u32, String, Vec<u32>)> = groups
            .into_iter()
            .map(|g| (g.id, g.name.clone(), members(&g, &tvs)))
            .filter(|(_, _, tvs)| !tvs.is_empty())
            .collect();
        if tvs.len() > 1 {
            let all = tvs.iter().map(|t| t.id).collect();
            together.push((ALL_TVS, t("All").into(), all));
        }
        let lines = !together.is_empty();
        for (id, name, tvs) in together {
            rows = rows.child(
                row(name, None)
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.tv_input(id, t("Input").into(), cx))
                    .child(switches().child(self.tvs_switch(id, &tvs, cx))),
            );
        }
        if lines {
            rows = rows.child(div().h(px(1.0)).flex_none().bg(theme::line()));
        }
        for tv in &tvs {
            let id = tv.id;
            let now = self.equipment.read(cx).tv(id);
            let input = if tv.kind != "commands" {
                let shown = match now {
                    Tv::Is(State::On(hdmi)) if hdmi > 0 => input_name(hdmi),
                    _ => t("Input").into(),
                };
                Some(self.tv_input(id, shown, cx).into_any_element())
            } else {
                (tv.input_command > 0).then(|| {
                    push_button(format!("tv-input-{id}"), None, t("Set input"), false)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let problem = this.equipment.update(cx, |e, cx| e.set_input(id, 1, cx));
                            this.tell_problem(problem, cx);
                        }))
                        .into_any_element()
                })
            };
            let note = tv_note(tv, &now)
                .map(|note| div().child(told_in_full(id, note, matches!(now, Tv::Problem(_)))));
            rows = rows.child(
                row(tv.name.clone(), note)
                    .children(input)
                    .child(switches().child(self.one_tv_switch(tv, &now, cx))),
            );
        }
        rows
    }

    /// Changes a group of TVs.
    pub(crate) fn change_tv_group(
        &mut self,
        id: u32,
        change: impl FnOnce(&mut TvGroupSetting),
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if let Some(group) = s.tv_groups.iter_mut().find(|g| g.id == id) {
                        change(group);
                    }
                },
                cx,
            )
        });
        cx.notify();
    }

    /// An id that no TV and no group has.
    fn new_tv_id(&self, cx: &Context<Self>) -> u32 {
        let settings = self.settings.read(cx).get();
        let groups = settings.tv_groups.iter().map(|g| g.id);
        new_id(settings.tvs.iter().map(|t| t.id).chain(groups))
    }

    /// The page where TVs and projectors are set up: the groups and TVs, and
    /// at the right the settings of the one picked.
    pub(crate) fn tvs_section(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get();
        let (tvs, groups) = (settings.tvs.clone(), settings.tv_groups.clone());
        let picked = self.ui.picked_id;
        let group = groups.iter().find(|g| Some(g.id) == picked);
        let tv = tvs.iter().find(|t| Some(t.id) == picked).or(tvs.first());
        let picked = group.map(|g| g.id).or(tv.map(|t| t.id));
        let adds = KINDS
            .iter()
            .map(|(kind, label)| {
                choice(t(label), move |this: &mut Self, window, cx| {
                    let id = this.new_tv_id(cx);
                    let name = tf("TV {id}", &[&id]);
                    let tv = TvSetting {
                        id,
                        name: name.clone(),
                        kind: kind.to_string(),
                        ..TvSetting::default()
                    };
                    this.settings
                        .update(cx, |s, cx| s.update(|s| s.tvs.push(tv), cx));
                    this.ui.picked_id = Some(id);
                    this.edit_field(Field::TvName(id), &name, window, cx);
                })
            })
            .collect();
        let several = self.ui.picked_tvs.clone();
        let row = |id: u32, icon_name, name: String, note: Div, cx: &mut Context<Self>| {
            listed_row(
                format!("tv-{id}"),
                picked == Some(id) || several.contains(&id),
            )
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                this.pick_tv(id, e.modifiers(), cx)
            }))
            .child(icon(icon_name, 18.0, theme::mist()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                    .child(note),
            )
        };
        let mut list = div().flex().flex_col().gap_2().child(
            title(
                t("TVs and projectors"),
                t("Turns TVs and projectors on and off over the network and sets their input. They \
                 have to be on the same network as this computer. The TV button in the top bar \
                 controls them, and actions and the calendar can too."),
            )
            .child(self.dropdown("add-tv", t("Add a TV or projector"), 210.0, adds, cx)),
        );
        if tvs.is_empty() {
            list = list.child(detail(t("No TVs or projectors yet.")));
        }
        for (index, tv) in tvs.iter().enumerate() {
            let now = self.equipment.read(cx).tv(tv.id);
            let note = match tv_note(tv, &now) {
                Some(note) => div().child(told_in_full(tv.id, note, matches!(now, Tv::Problem(_)))),
                None => detail(match now {
                    Tv::Is(State::On(hdmi)) if hdmi > 0 => input_name(hdmi),
                    _ => named(&KINDS, &tv.kind).into(),
                }),
            };
            let card =
                row(tv.id, "tv", tv.name.clone(), note, cx).child(self.one_tv_switch(tv, &now, cx));
            let id = tv.id;
            let dragged = if several.contains(&id) {
                several.clone()
            } else {
                vec![id]
            };
            let ghost = match dragged.len() {
                1 => tv.name.clone(),
                n => tf("{n} TVs", &[&n]),
            };
            let card = card
                .on_drag(TvDrag(dragged), move |_, _, _, cx| {
                    let name = ghost.clone();
                    cx.new(|_| Ghost(name))
                })
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                        this.tv_menu(id, e.position, cx)
                    }),
                );
            let card = div().flex().child(card);
            list = list.child(self.arranged(Arranged::Tvs, index, &tv.name, card, cx));
        }
        let mut together = div().flex().flex_col().gap_2().child(
            title(
                t("Groups"),
                t("TVs that are controlled as one, such as the two at the front of house. A group \
                 has one switch and one input list in the top bar, and actions, the calendar and \
                 phones can use it like a TV. Drag TVs from the list above onto a group; click \
                 with Ctrl or Shift to pick several first. A TV can be in more than one."),
            )
            .child(
                push_button("add-tv-group", Some("plus"), t("Add group"), false).on_click(
                    cx.listener(|this, _, window, cx| {
                        let id = this.new_tv_id(cx);
                        let group = TvGroupSetting {
                            id,
                            name: t("New group").into(),
                            tvs: Vec::new(),
                        };
                        this.settings
                            .update(cx, |s, cx| s.update(|s| s.tv_groups.push(group), cx));
                        this.ui.picked_id = Some(id);
                        this.edit_field(Field::TvName(id), t("New group"), window, cx);
                    }),
                ),
            ),
        );
        for g in &groups {
            let inside = members(g, &tvs);
            let group = g.id;
            let mut names = div().flex().flex_wrap().gap_2().pt_1();
            for tv in tvs.iter().filter(|t| inside.contains(&t.id)) {
                names = names.child(self.tv_in_group(group, tv, cx));
            }
            if inside.is_empty() {
                names = names.child(detail(t("Drag TVs here")));
            }
            let switch = (!inside.is_empty()).then(|| self.tvs_switch(group, &inside, cx));
            together = together.child(
                div().flex().child(
                    row(group, "group", g.name.clone(), names, cx)
                        .children(switch)
                        .drag_over::<TvDrag>(|s, _, _, _| {
                            s.border_color(theme::warm_gold()).bg(theme::selected())
                        })
                        .on_drop(cx.listener(move |this, drag: &TvDrag, _, cx| {
                            this.add_to_group(group, &drag.0, cx)
                        })),
                ),
            );
        }
        div()
            .size_full()
            .flex()
            .child(section_page("tvs-main").child(list).child(together))
            .children(match (group, tv) {
                (Some(group), _) => Some(self.tv_group_side(group, &tvs, cx)),
                (None, Some(tv)) => Some(self.tv_side(tv, cx)),
                _ => None,
            })
    }

    /// The name at the top of the settings of a TV or group, and its delete
    /// button.
    fn tv_head(
        &self,
        id: u32,
        name: &str,
        tip: &'static str,
        cx: &mut Context<Self>,
        delete: impl Fn(&mut lucerna_storage::settings::Settings) + Clone + 'static,
    ) -> Div {
        div()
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
                    .child(self.field(Field::TvName(id), name, t("Name"), cx)),
            )
            .child(
                self.delete_button(format!("tv-delete-{id}"), tip, cx, move |this, cx| {
                    let delete = delete.clone();
                    this.settings
                        .update(cx, |s, cx| s.update(move |s| delete(s), cx));
                    this.ui.picked_id = None;
                }),
            )
    }

    /// A TV as its group lists it: a small icon, its name, and a cross that
    /// takes it out.
    fn tv_in_group(&self, group: u32, tv: &TvSetting, cx: &mut Context<Self>) -> Div {
        let id = tv.id;
        div()
            .flex()
            .items_center()
            .gap_1()
            .pl_2()
            .rounded_md()
            .bg(theme::raised())
            .text_size(px(12.0))
            .child(icon("tv", 13.0, theme::mist()))
            .child(tv.name.clone())
            .child(
                icon_button(
                    format!("ungroup-{group}-{id}"),
                    "x",
                    t("Take it out of this group"),
                    false,
                    true,
                )
                .size(px(22.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.change_tv_group(group, |g| g.tvs.retain(|t| *t != id), cx)
                })),
            )
    }

    /// The settings of a group: its name, and the input for all its TVs.
    fn tv_group_side(
        &self,
        group: &TvGroupSetting,
        tvs: &[TvSetting],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = group.id;
        let some = !members(group, tvs).is_empty();
        side("tv-side", 350.0)
            .child(self.tv_head(
                id,
                &group.name,
                t("Delete this group. Its TVs stay."),
                cx,
                move |s| s.tv_groups.retain(|g| g.id != id),
            ))
            .children(some.then(|| {
                labeled(
                    t("Set input"),
                    self.tv_input(id, t("Choose\u{2026}").into(), cx),
                )
            }))
    }

    /// The settings of a TV.
    fn tv_side(&self, tv: &TvSetting, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = tv.id;
        // First, as Tab goes through the fields in the order they are made.
        let head = self.tv_head(id, &tv.name, t("Delete this TV"), cx, move |s| {
            s.tvs.retain(|t| t.id != id);
            for group in &mut s.tv_groups {
                group.tvs.retain(|t| *t != id);
            }
        });
        let now = self.equipment.read(cx).tv(id);
        let kinds = KINDS
            .iter()
            .map(|(kind, label)| {
                choice(t(label), move |this: &mut Self, _, cx| {
                    this.change_tv(id, |t| t.kind = kind.to_string(), cx);
                    this.equipment.update(cx, |e, cx| e.changed(id, cx));
                })
            })
            .collect();
        let typed = |part, value: &str, empty, cx: &mut Context<Self>| {
            self.boxed_field(Field::TvText(id, part), value, empty, cx)
        };
        let mut fields = div().flex().flex_col().gap_2().child(labeled(
            t("Controlled as"),
            told(
                self.dropdown(
                    format!("tv-kind-{id}"),
                    named(&KINDS, &tv.kind),
                    172.0,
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
                    t("Turn on"),
                    self.tv_command(tv, "on", tv.on_command, |t, c| t.on_command = c, cx),
                ))
                .child(labeled(
                    t("Turn off"),
                    self.tv_command(tv, "off", tv.off_command, |t, c| t.off_command = c, cx),
                ))
                .child(labeled(
                    t("Set input"),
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
                "lg" => Some((t("Keycode"), t("8 letters and numbers"))),
                "sony" => Some((t("Pre-Shared Key"), t("As set on the TV"))),
                "pjlink" => Some((t("Password"), t("None"))),
                _ => None,
            };
            fields = fields
                .child(labeled(
                    t("IP address"),
                    told(
                        typed(TvPart::Address, &tv.address, "192.168.1.50", cx),
                        "tv-address",
                        t("It is in the TV\u{2019}s network settings. Have your router always give \
                         it the same one, or set a fixed one on the TV."),
                    ),
                ))
                .children(
                    code.map(|(name, empty)| {
                        labeled(name, typed(TvPart::Code, &tv.code, empty, cx))
                    }),
                )
                .children((tv.kind != "pjlink").then(|| {
                    labeled(
                        t("MAC address"),
                        told(
                            typed(TvPart::Mac, &tv.mac, "AA:BB:CC:DD:EE:FF", cx),
                            "tv-mac",
                            t("Wakes the TV when it is off. It is in the TV\u{2019}s network \
                             settings; take the one for the connection in use, cable or Wi-Fi."),
                        ),
                    )
                }))
                .child(labeled(
                    t("When turned on"),
                    self.dropdown(
                        format!("tv-goes-{id}"),
                        input_name(tv.input),
                        172.0,
                        inputs,
                        cx,
                    ),
                ));
        }
        // Off, an LG can't tell whether the keycode is right.
        let unproven = tv.kind == "lg"
            && now == Tv::Is(State::Silent)
            && !tv.code.is_empty()
            && !self.equipment.read(cx).proven(id, &tv.code);
        side("tv-side", 350.0)
            .child(head)
            .child(fields)
            .children(match &now {
                Tv::Problem(problem) => Some(detail(problem.clone()).text_color(theme::alert())),
                _ if unproven => Some(detail(t(
                    "It is off or not on this network. Whether the keycode is right shows once \
                     it is on.",
                ))),
                _ => None,
            })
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
            .map_or(t("None").to_string(), |c| c.name.clone());
        let choices = [(0, t("None").to_string())]
            .into_iter()
            .chain(commands.iter().map(|c| (c.id, c.name.clone())))
            .map(|(command, name)| {
                choice(name, move |this: &mut Self, _, cx| {
                    this.change_tv(id, |t| set(t, command), cx)
                })
            })
            .collect();
        self.dropdown(format!("tv-{what}-{id}"), shown, 172.0, choices, cx)
    }
}

/// The TVs of a group that still exist.
fn members(group: &TvGroupSetting, tvs: &[TvSetting]) -> Vec<u32> {
    let there = tvs.iter().map(|t| t.id);
    there.filter(|id| group.tvs.contains(id)).collect()
}

/// The word on a TV's switch.
fn word(now: &Tv) -> &'static str {
    match now {
        Tv::Is(State::On(_)) | Tv::Told(true) => t("On"),
        Tv::Is(State::Off | State::Silent) | Tv::Told(false) => t("Off"),
        Tv::Is(State::Busy) => t("Busy"),
        Tv::Turning(true) => t("Turning on"),
        Tv::Turning(false) => t("Turning off"),
        Tv::Unknown => t("Not known"),
        Tv::Problem(_) => t("Problem"),
    }
}

/// What there is to say about a TV that its switch doesn't.
fn tv_note(tv: &TvSetting, now: &Tv) -> Option<String> {
    match now {
        Tv::Is(State::On(_) | State::Off) | Tv::Turning(_) => None,
        Tv::Unknown if tv.kind == "commands" => Some(t("Run by your commands").into()),
        now => Some(now.words()),
    }
}

/// `note` in one line, whole in its tooltip.
fn told_in_full(id: u32, note: String, problem: bool) -> Stateful<Div> {
    let whole = note.clone();
    detail(note)
        .id(ElementId::Name(format!("tv-note-{id}").into()))
        .tooltip(move |_, cx| tooltip_view(whole.clone(), cx))
        .truncate()
        .when(problem, |d| d.text_color(theme::alert()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_leaves_out_tvs_that_are_gone() {
        let tv = |id| TvSetting {
            id,
            ..TvSetting::default()
        };
        let group = TvGroupSetting {
            id: 9,
            name: "FOH".into(),
            tvs: vec![3, 1, 7],
        };
        assert_eq!(members(&group, &[tv(1), tv(2), tv(3)]), [1, 3]);
    }
}
