//! The operator window's frame: the top bar with the presentation menu,
//! the screen tabs, output status and clock, and the screen shown when no
//! presentation is open.

use crate::language::{t, tf, tr};
use gpui::{
    Context, Div, ElementId, Focusable, FontWeight, MouseButton, Stateful, Window, div, img,
    prelude::*, px,
};
use lucerna_storage::{settings::Right, shows::ShowEntry};

use crate::{
    bar_plan::{Parts, Plan},
    icons::icon,
    library_screen::Section,
    operator::{OperatorWindow, Screen},
    outputs::{OutputInfo, Status},
    present::tooltip_view,
    scrollbar::Scrolls,
    theme,
    ui::{Field, Popover, detail, float, heading, push_button, search_box},
    updates::{self, Getting, Known, VERSION},
};

/// Height of the top bar.
pub(crate) const BAR_HEIGHT: f32 = 52.0;

/// The light of an output: gold while it is on.
fn light(on: bool) -> Div {
    div()
        .size(px(8.0))
        .flex_none()
        .rounded_full()
        .when(on, |d| d.bg(theme::warm_gold()))
        .when(!on, |d| d.border_1().border_color(theme::mist()))
}

/// Whether an output is on, and what its switch says.
fn pill_text(output: &OutputInfo) -> (bool, String) {
    let name = output.name.clone();
    match output.status {
        Status::Off => (false, name),
        Status::Opening => (false, tf("{name} opening", &[&name])),
        Status::Live(_) => (true, name),
        Status::Lost => (false, tf("{name} lost", &[&name])),
    }
}

/// The switch of something that is on or off, an output or a TV: its light
/// and a word for what it is doing.
pub(crate) fn power_pill(
    id: impl Into<gpui::SharedString>,
    on: bool,
    text: impl Into<gpui::SharedString>,
) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .px_2()
        .py(px(2.0))
        .rounded_full()
        .bg(theme::deep_navy())
        .border_1()
        .border_color(if on {
            theme::warm_gold()
        } else {
            theme::line_strong()
        })
        .text_size(px(12.0))
        .text_color(if on {
            theme::soft_white()
        } else {
            theme::mist()
        })
        .cursor_pointer()
        .hover(|s| s.border_color(theme::mist()))
        .child(light(on))
        .child(text.into())
}

impl OperatorWindow {
    /// What the top bar has room for.
    fn bar_plan(
        &self,
        outputs: &[OutputInfo],
        clock: &str,
        updates: bool,
        cx: &Context<Self>,
    ) -> Plan {
        let wide = |text: &str, size: f32, weight: FontWeight| -> f32 {
            let mut font = gpui::font(theme::FONT);
            font.weight = weight;
            let system = cx.text_system();
            let font = system.resolve_font(&font);
            // A little more, since letters are placed on whole pixels.
            text.chars()
                .map(|c| f32::from(system.layout_width(font, px(size), c)) + 0.2)
                .sum()
        };
        let settings = self.settings.read(cx).get();
        let tabs: Vec<_> = Screen::ALL
            .into_iter()
            .filter(|s| self.may_open(*s, cx))
            .map(|s| wide(s.label(), 14.0, FontWeight::SEMIBOLD))
            .collect();
        let limits = settings.current_profile();
        // Of all outputs on every screen, so that the tabs don't move when
        // another one is opened.
        let count = self.outputs.read(cx).list().len();
        let parts = Parts {
            tabs: (tabs.iter().sum(), tabs.len()),
            button: 52.0 + wide(t("Update screens"), 14.0, FontWeight::MEDIUM),
            waits: self.screens_wait(cx),
            state: if self.document.read(cx).is_closed() {
                0.0
            } else {
                // The longest it says.
                wide(t("Saving\u{2026}"), 12.0, FontWeight::NORMAL)
            },
            profile: 8.0
                + wide(
                    limits.map_or(t(crate::profiles::FULL), |p| &p.name),
                    12.0,
                    FontWeight::NORMAL,
                )
                .min(110.0),
            pills: outputs
                .iter()
                .map(|o| 50.0 + wide(&pill_text(o).1, 12.0, FontWeight::NORMAL))
                .sum(),
            few: 50.0
                + wide(
                    &tf("{count} of {count} on", &[&count, &count]),
                    12.0,
                    FontWeight::MEDIUM,
                ),
            clock: wide(clock, 16.0, FontWeight::SEMIBOLD),
            // The search and the lock.
            icons: 2 + usize::from(updates) + usize::from(self.has_equipment(cx)),
            all_outputs: self.can_switch_all(cx),
            profiles: !settings.profiles.is_empty(),
            limited: limits.is_some(),
        };
        Plan::for_width(f32::from(self.viewport.width), &parts)
    }

    /// Whether there are several outputs to turn on and off together.
    fn can_switch_all(&self, cx: &Context<Self>) -> bool {
        let outputs = self.outputs.read(cx).list();
        outputs.iter().filter(|o| o.has_place()).count() >= 2
    }

    /// Whether people see something now: an output is on and has something to
    /// show.
    pub(crate) fn on_screens(&self, cx: &Context<Self>) -> bool {
        let outputs = self.outputs.read(cx).list();
        outputs.iter().any(|o| {
            matches!(
                o.status,
                crate::outputs::Status::Opening | crate::outputs::Status::Live(_)
            )
        }) && (self.live.read(cx).snapshot().shows_anything()
            || self.timers.read(cx).any_on_screen())
    }

    /// Whether the screens still show something as it was before it was
    /// edited.
    fn screens_wait(&self, cx: &Context<Self>) -> bool {
        let live = self.live.read(cx).snapshot();
        live.has_edits()
            // Words of the shown item that are still in their box.
            || self.words_pending && live.shown_cursor().is_some()
            || self.outputs.read(cx).layouts_waiting(cx)
            || crate::messages::any_changed(&self.live, cx)
    }

    /// Shows every edit on the screens.
    fn update_screens(&mut self, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.document.update(cx, |d, cx| d.flush(cx));
        self.bench.update(cx, |d, cx| d.flush(cx));
        self.live
            .update(cx, |l, cx| l.apply(lucerna_core::Command::ShowEdits, cx));
        crate::layouts::show_latest(|_| true, cx);
        crate::messages::show_changes(&self.live, &self.settings, cx);
        cx.notify();
    }

    /// The button that puts edits on the screens, while there are any.
    fn update_screens_button(&self, named: bool, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        self.screens_wait(cx).then(|| {
            let name = if named { t("Update screens") } else { "" };
            push_button("update-screens", Some("refresh-cw"), name, true)
                .when(!named, |d| d.w(px(34.0)).px_0().gap_0())
                .tooltip(|_, cx| {
                    tooltip_view(
                        t("The screens still show what was there before your edits. \
                         Click to show the edits now. Going to another slide and \
                         back shows them too.")
                        .into(),
                        cx,
                    )
                })
                .on_click(cx.listener(|this, _, _, cx| this.update_screens(cx)))
        })
    }

    /// What a click on an output's switch does, in words.
    fn output_tip(&self, output: &OutputInfo, cx: &Context<Self>) -> String {
        let name = &output.name;
        match (&output.status, output.has_place()) {
            (_, false) => tf(
                "{name} ({}): no display chosen yet. Click to choose one in Outputs.",
                &[
                    &name,
                    &crate::layouts::find(&output.layout, cx).name.to_lowercase(),
                ],
            ),
            (Status::Off, true) => tf(
                "Click to turn {name} on. Right-click for output settings.",
                &[&name],
            ),
            _ => tf(
                "Click to turn {name} off. Right-click for output settings.",
                &[&name],
            ),
        }
    }

    /// Makes `button` turn an output on or off, or choose its display if it
    /// has none. A right-click opens its settings.
    fn switches_output(
        &self,
        button: Stateful<Div>,
        output: &OutputInfo,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = output.id;
        let has_display = output.has_place();
        let tip = self.output_tip(output, cx);
        let settings = move |this: &mut Self, cx: &mut Context<Self>| {
            this.go_to(Section::Outputs, cx);
            this.ui.picked_id = Some(id);
        };
        button
            .cursor_pointer()
            .tooltip(move |_, cx| tooltip_view(tip.clone(), cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if has_display {
                    this.change_outputs(cx, |o, cx| o.toggle(id, cx));
                    cx.notify();
                } else {
                    settings(this, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    settings(this, cx)
                }),
            )
    }

    /// The switch of an output under its picture in Present.
    pub(crate) fn output_switch(
        &self,
        output: &OutputInfo,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (on, text) = match output.status {
            _ if !output.has_place() => (false, t("No display")),
            Status::Off => (false, t("Off")),
            Status::Opening => (false, t("Opening")),
            Status::Live(_) => (true, t("On")),
            Status::Lost => (false, t("Display lost")),
        };
        let button = power_pill(format!("switch-{}", output.id), on, text);
        self.switches_output(button, output, cx)
    }

    /// An output's name with a light: a click turns it on or off.
    fn output_pill(&self, output: &OutputInfo, cx: &mut Context<Self>) -> Stateful<Div> {
        let (on, text) = pill_text(output);
        let button = div()
            .id(ElementId::Name(format!("pill-{}", output.id).into()))
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .rounded_full()
            .border_1()
            .border_color(if on {
                theme::warm_gold()
            } else {
                theme::line_strong()
            })
            .text_size(px(12.0))
            .text_color(if on {
                theme::soft_white()
            } else {
                theme::mist()
            })
            .child(light(on))
            .child(text);
        self.switches_output(button, output, cx)
    }

    /// The outputs the top bar lists: all of them, but in Present only those
    /// without a picture there, which has its own switch.
    fn bar_outputs(&self, cx: &Context<Self>) -> Vec<OutputInfo> {
        let mut outputs = self.outputs.read(cx).list();
        if self.screen == Screen::Present {
            let shown = self.pictured_outputs(&outputs, cx);
            outputs.retain(|o| !shown.contains(&o.id));
        }
        outputs
    }

    /// Turns every output that has a display on, or all of them off when
    /// they are all on. Only with more than one: a single output has its own
    /// button.
    fn all_outputs_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !self.can_switch_all(cx) {
            return None;
        }
        let mut ready = self.outputs.read(cx).list();
        ready.retain(|o| o.has_place());
        let off: Vec<_> = ready
            .iter()
            .filter(|o| matches!(o.status, Status::Off))
            .map(|o| o.id)
            .collect();
        let all_on = off.is_empty();
        let ids: Vec<_> = ready.iter().map(|o| o.id).collect();
        Some(
            crate::ui::icon_button(
                "outputs-all",
                "monitor",
                if all_on {
                    t("Turn every output off")
                } else {
                    t("Turn every output on")
                },
                all_on,
                true,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change_outputs(cx, |o, cx| {
                    for id in if all_on { &ids } else { &off } {
                        o.toggle(*id, cx);
                    }
                });
                cx.notify();
            })),
        )
    }

    /// Whether the outputs are locked against changes by hand.
    pub(crate) fn outputs_locked(&self, cx: &gpui::App) -> bool {
        let settings = self.settings.read(cx).get();
        settings.outputs_locked || !settings.may(Right::SwitchOutputs)
    }

    pub(crate) fn toggle_outputs_lock(&mut self, cx: &mut Context<Self>) {
        if !self.may(Right::SwitchOutputs, cx) {
            let said = t("This profile can\u{2019}t change the outputs.");
            return self.document.update(cx, |d, cx| d.tell(said.into(), cx));
        }
        self.settings.update(cx, |s, cx| {
            s.update(|s| s.outputs_locked = !s.outputs_locked, cx)
        });
    }

    /// Changes the outputs for a click of the operator, unless they are
    /// locked.
    pub(crate) fn change_outputs(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut crate::outputs::Outputs, &mut Context<crate::outputs::Outputs>),
    ) {
        if self.outputs_locked(cx) {
            let said = if self.may(Right::SwitchOutputs, cx) {
                t("The outputs are locked. The lock at the top right unlocks them.")
            } else {
                t("This profile can\u{2019}t change the outputs.")
            };
            self.document.update(cx, |d, cx| d.tell(said.into(), cx));
        } else {
            self.outputs.update(cx, change);
        }
    }

    /// The button that locks the outputs.
    fn lock_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let locked = self.outputs_locked(cx);
        crate::ui::icon_button(
            "outputs-lock",
            if locked { "lock" } else { "lock-open" },
            if locked {
                t(
                    "The outputs are locked: a click can\u{2019}t turn them on or off or change \
                 their settings. Actions still can. Click to unlock.",
                )
            } else {
                t(
                    "Lock the outputs, so that a stray click can\u{2019}t turn them off or change \
                 them. Slides still go on.",
                )
            },
            locked,
            true,
        )
        .on_click(cx.listener(|this, _, _, cx| this.toggle_outputs_lock(cx)))
    }

    /// Says on the pages for the outputs that they are locked.
    pub(crate) fn locked_note(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.outputs_locked(cx).then(|| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                .py_2()
                .rounded_md()
                .border_1()
                .border_color(theme::warm_gold())
                .child(icon("lock", 16.0, theme::warm_gold()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.0))
                        .child(t("The outputs are locked, so nothing here changes them.")),
                )
                .child(
                    push_button("outputs-unlock", Some("lock-open"), t("Unlock"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_outputs_lock(cx))),
                )
        })
    }

    /// The outputs, when the top bar has no room for them.
    pub(crate) fn outputs_popover(&self, cx: &mut Context<Self>) -> Div {
        let outputs = self.bar_outputs(cx);
        let mut list = float()
            .top(px(BAR_HEIGHT))
            .right(px(12.0))
            .p_3()
            .flex()
            .flex_col()
            .gap_2();
        for output in &outputs {
            list = list.child(self.output_pill(output, cx));
        }
        // The bar leaves this one out when it has little room.
        list.children(self.all_outputs_button(cx))
    }

    pub(crate) fn top_bar(&self, cx: &mut Context<Self>) -> Div {
        let outputs = self.bar_outputs(cx);
        let clock = jiff::Zoned::now().strftime("%-I:%M").to_string();
        // Nobody updates during a service.
        let update = match self.updates.read(cx).known() {
            Known::Newer(newer) if !self.on_screens(cx) && self.may(Right::Setup, cx) => {
                Some(newer.version.clone())
            }
            _ => None,
        };
        let plan = self.bar_plan(&outputs, &clock, update.is_some(), cx);
        let button = self.update_screens_button(plan.button_named, cx);
        let profile = self.profile_button(plan.profile_named, cx);
        let document = self.document.read(cx);
        let closed = document.is_closed();
        let name = if closed {
            t("Nothing open").to_string()
        } else {
            document.display_name()
        };
        let (state, state_color) = if closed {
            ("", theme::mist())
        } else if document.dirty() {
            (t("Saving\u{2026}"), theme::soft_gold())
        } else {
            (t("Saved"), theme::mist())
        };
        // A new run of show gets its name here. The Library has its own box
        // for that, in the list.
        let naming = self.screen != Screen::Library
            && matches!(&self.ui.field, Some(Field::ShowName(p)) if document.path() == Some(p));
        let open = self.ui.popover == Some(Popover::Switcher);
        let name_button = if naming {
            div()
                .id("show-naming")
                .w(px(plan.switcher))
                .flex_none()
                .child(self.field_editor.clone())
        } else {
            div()
                .id("show-switcher")
                .h(px(38.0))
                .w(px(plan.switcher))
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .rounded_md()
                .border_1()
                .border_color(if open {
                    theme::preview_blue()
                } else {
                    theme::line_strong()
                })
                .bg(theme::raised())
                .cursor_pointer()
                .hover(|s| s.border_color(theme::mist()))
                .tooltip(|_, cx| {
                    tooltip_view(
                        tf("Switch to another run of show ({})", &[&shortcut("O")]),
                        cx,
                    )
                })
                .on_click(cx.listener(|this, _, window, cx| this.open_switcher(window, cx)))
                .child(icon("list-ordered", 18.0, theme::mist()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name),
                )
                .child(icon("chevron-down", 16.0, theme::mist()))
        };

        let mut tabs = div().flex().flex_none().gap_1().ml_3();
        for screen in Screen::ALL {
            // Prepare shows what is on the bench, which may be a layout.
            if !self.may_open(screen, cx) {
                continue;
            }
            let active = self.screen == screen;
            tabs = tabs.child(
                div()
                    .id(ElementId::Name(format!("tab-{}", screen.label()).into()))
                    .px(px(plan.tab_pad))
                    .py(px(7.0))
                    .rounded_md()
                    .cursor_pointer()
                    .when(active, |d| {
                        d.bg(theme::selected())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::soft_white())
                    })
                    .when(!active, |d| {
                        d.text_color(theme::mist())
                            .hover(|s| s.text_color(theme::soft_white()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.finish_typing(cx);
                        // The show takes over what was changed in the library.
                        if screen == Screen::Present {
                            this.leave_bench(cx);
                        }
                        match screen {
                            Screen::Library | Screen::Setup | Screen::Outputs => {
                                this.open_sections(screen, cx)
                            }
                            _ => this.screen = screen,
                        }
                        this.ui.popover = None;
                        cx.notify();
                    }))
                    .child(screen.label()),
            );
        }

        let pills = if plan.pills || outputs.is_empty() {
            outputs
                .iter()
                .fold(div().flex().flex_none().gap_2(), |row, output| {
                    row.child(self.output_pill(output, cx))
                })
        } else {
            let on = outputs
                .iter()
                .filter(|o| matches!(o.status, Status::Live(_)))
                .count();
            div().flex_none().child(
                push_button(
                    "outputs-menu",
                    None,
                    tf("{on} of {} on", &[&on, &outputs.len()]),
                    false,
                )
                .text_size(px(12.0))
                .tooltip(|_, cx| tooltip_view(t("Turn single outputs on or off").into(), cx))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_popover(Popover::Outputs, cx)))
                .child(icon("chevron-down", 14.0, theme::mist())),
            )
        };

        div()
            .h(px(BAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(plan.gap))
            .px_4()
            .bg(theme::deep_navy())
            .border_b_1()
            .border_color(theme::line())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .child(img(self.logo[usize::from(theme::is_light())].clone()).size(px(28.0))),
            )
            .child(name_button)
            .child(tabs)
            .child(div().flex_1())
            .children(button)
            .children(update.map(|version| {
                crate::ui::icon_button(
                    "update-out",
                    "download",
                    tf("Version {version} is out", &[&version]),
                    false,
                    true,
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_switcher(window, cx)))
            }))
            .child(
                crate::ui::icon_button(
                    "find",
                    "search",
                    tf("Find anything ({})", &[&shortcut("F")]),
                    self.ui.popover == Some(Popover::Search),
                    true,
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_search(window, cx))),
            )
            .children(plan.state.then(|| {
                div()
                    .flex_none()
                    .text_size(px(12.0))
                    .text_color(state_color)
                    .child(state)
            }))
            .children(self.equipment_button(cx))
            .children(self.all_outputs_button(cx).filter(|_| plan.all_outputs))
            .child(self.lock_button(cx))
            .child(pills)
            .children(profile)
            .child(
                div()
                    .flex_none()
                    // Always as wide, so nothing beside it moves.
                    .min_w(px(48.0))
                    .text_right()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(clock),
            )
    }

    /// Opens the run-of-show switcher with the keyboard in its search box.
    pub(crate) fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_popover(Popover::Switcher, cx);
        if self.ui.popover == Some(Popover::Switcher) {
            self.document.update(cx, |d, cx| d.reload_shows(cx));
            self.show_search.update(cx, |e, cx| e.set_text("", cx));
            let handle = self.show_search.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    /// Opens the run of show in `path`. What is on the screens stays there
    /// until a slide of the new one is shown.
    pub(crate) fn open_show(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        self.ui.popover = None;
        self.design = None;
        self.selected_item = 0;
        if self.document.read(cx).path() != Some(path) || self.document.read(cx).is_closed() {
            self.document.update(cx, |d, cx| d.open(path, cx));
        }
        cx.notify();
    }

    /// Starts a new run of show and goes to Prepare with its name ready to
    /// type.
    pub(crate) fn new_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ui.popover = None;
        if !self.document.update(cx, |d, cx| d.may_change(cx)) {
            return cx.notify();
        }
        self.design = None;
        self.selected_item = 0;
        self.document.update(cx, |d, cx| d.start_new(cx));
        self.screen = Screen::Prepare;
        let (path, name) = {
            let d = self.document.read(cx);
            (d.path().map(|p| p.to_path_buf()), d.display_name())
        };
        if let Some(path) = path {
            self.edit_field(Field::ShowName(path), &name, window, cx);
        }
        cx.notify();
    }

    /// The runs of show the switcher lists: the next ones by date, then the
    /// ones changed last.
    pub(crate) fn switcher_shows(&self, cx: &Context<Self>) -> [(&'static str, Vec<ShowEntry>); 2] {
        let query = self.show_search.read(cx).text().to_string();
        let today = today();
        let found: Vec<ShowEntry> = self
            .document
            .read(cx)
            .shows()
            .iter()
            .filter(|s| s.matches(&query))
            .cloned()
            .collect();
        let mut coming: Vec<ShowEntry> = found
            .iter()
            .filter(|s| s.date.as_deref().is_some_and(|d| d >= today.as_str()))
            .cloned()
            .collect();
        coming.sort_by(|a, b| a.date.cmp(&b.date));
        coming.truncate(4);
        let recent: Vec<ShowEntry> = found
            .into_iter()
            .filter(|s| !coming.iter().any(|c| c.path == s.path))
            .take(6)
            .collect();
        [(t("Coming up"), coming), (t("Recent"), recent)]
    }

    /// The switcher: find a run of show and open it.
    pub(crate) fn switcher(&self, cx: &mut Context<Self>) -> Div {
        let changes = self.may(Right::Slides, cx);
        let query = self.show_search.read(cx).text().to_string();
        let open = self.document.read(cx).path().map(|p| p.to_path_buf());
        let groups = self.switcher_shows(cx);
        let mut list = div()
            .id("switcher-list")
            .flex()
            .flex_col()
            .max_h(px((f32::from(self.viewport.height) - 220.0).max(160.0)))
            .scrolls_over("switcher-list");
        let nothing = groups.iter().all(|(_, shows)| shows.is_empty());
        for (title, entries) in groups {
            if entries.is_empty() {
                continue;
            }
            list = list.child(heading(title).px_2().pt_3().pb_1());
            for entry in entries {
                let is_open = open.as_deref() == Some(entry.path.as_path());
                let path = entry.path.clone();
                let mut under = entry.date.as_deref().map(show_date).unwrap_or_default();
                if is_open {
                    under = t("Open now").into();
                } else if under.is_empty() {
                    under = tf("Changed {}", &[&changed_on(entry.changed)]);
                }
                list = list.child(
                    div()
                        .id(ElementId::Name(
                            format!("switch-{}", entry.path.display()).into(),
                        ))
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_2()
                        .py_2()
                        .rounded_md()
                        .cursor_pointer()
                        .when(is_open, |d| d.bg(theme::selected()))
                        .when(!is_open, |d| d.hover(|s| s.bg(theme::line())))
                        .on_click(cx.listener(move |this, _, _, cx| this.open_show(&path, cx)))
                        .child(icon("calendar", 18.0, theme::mist()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(entry.name.clone()),
                                )
                                .child(detail(under)),
                        ),
                );
            }
        }
        if nothing {
            list = list.child(
                detail(if query.trim().is_empty() {
                    t("No saved runs of show yet.")
                } else {
                    t("No run of show matches.")
                })
                .p_3(),
            );
        }
        float()
            .top(px(BAR_HEIGHT + 4.0))
            .left(px(52.0))
            .w(px(400.0))
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(search_box(&self.show_search))
            .child(list)
            .child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme::line_strong())
                    .flex()
                    .gap_2()
                    .children(changes.then(|| {
                        push_button("switch-new", Some("plus"), t("New"), false)
                            .flex_1()
                            .on_click(cx.listener(|this, _, window, cx| this.new_show(window, cx)))
                    }))
                    .child(
                        push_button("switch-file", None, t("Open a file\u{2026}"), false)
                            .flex_1()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.ui.popover = None;
                                this.choose_show(cx);
                                cx.notify();
                            })),
                    )
                    .children(changes.then(|| {
                        push_button("switch-all", None, t("See all"), false)
                            .flex_1()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.go_to(crate::library_screen::Section::Shows, cx);
                            }))
                    })),
            )
            .children((changes && self.has_planning(cx)).then(|| {
                crate::ui::menu_row(
                    "switch-planning",
                    "download",
                    t("New from Planning Center\u{2026}"),
                )
                .on_click(cx.listener(|this, _, _, cx| this.open_planning(cx)))
            }))
            .children((changes && self.has_plan(cx)).then(|| {
                crate::ui::menu_row(
                    "switch-planning-update",
                    "refresh-cw",
                    t("Update from Planning Center\u{2026}"),
                )
                .on_click(cx.listener(|this, _, _, cx| this.open_plan_update(cx)))
            }))
            .children(open.filter(|_| changes).map(|path| {
                crate::ui::menu_row(
                    "switch-export",
                    "upload",
                    t("Export for another computer\u{2026}"),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.open_export(&path, cx)))
            }))
            .children(self.may(Right::Setup, cx).then(|| self.version_row(cx)))
    }

    /// This version, and whether there is a newer one.
    fn version_row(&self, cx: &mut Context<Self>) -> Div {
        let row = || div().flex().items_center().gap_2();
        let kind = updates::kind();
        if kind == updates::Kind::Store {
            return row().child(detail(tf("Lucerna {VERSION}", &[&VERSION])));
        }
        let updates = self.updates.read(cx);
        let known = updates.known().clone();
        let getting = updates.getting().clone();
        let asking = updates.asking();
        let settings = self.settings.read(cx).get();
        let daily = settings.check_updates;
        let text = match (&known, &getting) {
            _ if asking => t("Looking for a newer version\u{2026}").to_string(),
            (Known::Newer(newer), Getting::Percent(percent)) => tf(
                "Getting version {}, {percent}%",
                &[&newer.version, &percent],
            ),
            (Known::Newer(newer), Getting::Ready(_)) if updates::for_everyone() => tf(
                "Version {} is ready. Windows will ask for an administrator.",
                &[&newer.version],
            ),
            (Known::Newer(newer), Getting::Ready(_)) => {
                tf("Version {} is ready", &[&newer.version])
            }
            (_, Getting::Failed) => t("The download didn\u{2019}t work").into(),
            (Known::Newer(newer), Getting::No) => tf("Version {} is out", &[&newer.version]),
            (Known::Newest, _) => tf("Lucerna {VERSION}, the newest version", &[&VERSION]),
            (Known::NoAnswer, _) => t("Could not check for updates").into(),
            (Known::Nothing, _) => tf("Lucerna {VERSION}", &[&VERSION]),
        };
        let button = match (known, getting) {
            (Known::Newer(_), Getting::Percent(_)) => None,
            (Known::Newer(_), Getting::Ready(path)) => Some(
                push_button(
                    "update-run",
                    Some("refresh-cw"),
                    t("Restart and update"),
                    true,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    let path = path.clone();
                    let document = this.document.clone();
                    crate::file_actions::save_then(document.clone(), window, cx, move |cx| {
                        match updates::run(&path) {
                            Ok(()) => cx.quit(),
                            Err(error) => document.update(cx, |d, cx| {
                                d.tell(tf("The update could not start: {error}", &[&error]), cx)
                            }),
                        }
                    });
                })),
            ),
            (Known::Newer(newer), _) => Some(
                push_button("update-get", Some("download"), t("Download"), true).on_click(
                    cx.listener(move |this, _, _, cx| match &newer.setup {
                        Some(setup) if kind == updates::Kind::Installed => {
                            this.updates.update(cx, |u, cx| u.get(setup.clone(), cx));
                        }
                        _ => {
                            this.ui.popover = None;
                            cx.open_url(&newer.page);
                            cx.notify();
                        }
                    }),
                ),
            ),
            _ => Some(
                crate::ui::icon_button(
                    "update-check",
                    "refresh-cw",
                    t("Check for a newer version"),
                    false,
                    !asking,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.updates.update(cx, |u, cx| u.ask(cx));
                })),
            ),
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                row()
                    .child(detail(text).flex_1().min_w_0())
                    .children(button),
            )
            .child(row().gap_4().child(
                crate::ui::switch("update-daily", t("Check daily"), daily).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.settings.update(cx, |s, cx| {
                            s.update(|s| s.check_updates = !s.check_updates, cx)
                        });
                    },
                )),
            ))
    }

    /// What Present and Prepare show with no run of show open.
    pub(crate) fn start_screen(&self, cx: &mut Context<Self>) -> Div {
        let message = self.document.read(cx).message().map(str::to_string);
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .child(
                div()
                    .text_size(px(22.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t("No run of show is open")),
            )
            .children(message.map(detail))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        push_button(
                            "start-switch",
                            Some("list-ordered"),
                            t("Open\u{2026}"),
                            true,
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| this.open_switcher(window, cx)),
                        ),
                    )
                    .child(
                        push_button("start-new", Some("plus"), t("New run of show"), false)
                            .on_click(cx.listener(|this, _, window, cx| this.new_show(window, cx))),
                    ),
            )
    }
}

/// A file shortcut as this system writes it: "⌘O" or "Ctrl+O".
pub(crate) fn shortcut(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("\u{2318}{key}")
    } else {
        tf("Ctrl+{key}", &[&key])
    }
}

/// Today as "2026-12-27".
pub(crate) fn today() -> String {
    jiff::Zoned::now().strftime("%Y-%m-%d").to_string()
}

/// "2026-12-27" as "Sun, Dec 27", with the year when it isn't this one.
pub(crate) fn show_date(date: &str) -> String {
    let Ok(day) = date.parse::<jiff::civil::Date>() else {
        return date.to_string();
    };
    let format = if day.year() == jiff::Zoned::now().year() {
        tr!("%a, %b %-d")
    } else {
        tr!("%a, %b %-d, %Y")
    };
    crate::language::date(day, format)
}

/// A file's change time as "Dec 24".
pub(crate) fn changed_on(seconds: u64) -> String {
    jiff::Timestamp::from_second(seconds as i64)
        .map(|t| {
            let day = t.to_zoned(jiff::tz::TimeZone::system()).datetime();
            crate::language::date(day, tr!("%b %-d"))
        })
        .unwrap_or_default()
}
