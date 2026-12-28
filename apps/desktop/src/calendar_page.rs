//! The Library's calendar: a month with the runs of show on their dates
//! and what Lucerna does by itself.

use crate::language::{date, t, tf, tr};
use gpui::{Context, Div, ElementId, FontWeight, Stateful, Window, div, prelude::*, px};
use jiff::{
    ToSpan,
    civil::{Date, DateTime},
};
use lucerna_storage::settings::{EventSetting, RepeatSetting};

use crate::{
    actions_screen::{DAYS, Home, event_steps, step_icon},
    calendar::{WEEKS, falls_on, next, runs_on, when},
    icons::icon,
    library_lists::{new_id, parse_time},
    library_screen::{Section, labeled, page, parse_date, side},
    operator::{OperatorWindow, Screen},
    sequences::{to_step, to_step_setting},
    shell::show_date,
    theme,
    timers::time_of_day,
    ui::{Choice, Field, choice, detail, heading, icon_button, pill, push_button, switch},
};

/// How long before an event Present says it is coming, in minutes.
const SOON: i64 = 60;

impl OperatorWindow {
    pub(crate) fn change_event(
        &mut self,
        id: u32,
        change: impl FnOnce(&mut EventSetting),
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if let Some(e) = s.events.iter_mut().find(|e| e.id == id) {
                        change(e);
                    }
                },
                cx,
            )
        });
        cx.notify();
    }

    /// Adds an event on `day` and starts typing its name.
    fn new_event(&mut self, day: String, window: &mut Window, cx: &mut Context<Self>) {
        let id = new_id(self.settings.read(cx).get().events.iter().map(|e| e.id));
        self.ui.picked_day = Some(day.clone());
        self.ui.picked_id = Some(id);
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    s.events.push(EventSetting {
                        id,
                        name: t("New event").into(),
                        seconds: 10 * 3600,
                        repeat: RepeatSetting::Once(day),
                        ..Default::default()
                    })
                },
                cx,
            )
        });
        self.edit_field(Field::EventName(id), t("New event"), window, cx);
    }

    pub(crate) fn calendar_section(&self, cx: &mut Context<Self>) -> Div {
        let today = jiff::Zoned::now().date();
        let month = self.ui.calendar;
        let first = today
            .first_of_month()
            .checked_add(month.months())
            .unwrap_or(today.first_of_month());
        let picked: Date = self
            .ui
            .picked_day
            .as_ref()
            .and_then(|d| d.parse().ok())
            .unwrap_or(today);
        let go = |to: i32| {
            move |this: &mut Self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.ui.calendar = to;
                cx.notify();
            }
        };
        div()
            .size_full()
            .flex()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_5()
                    .child(
                        page(
                            t("Calendar"),
                            t("Your runs of show on their dates, and what Lucerna does by itself: \
                             start the pre-service loop every Sunday, or show a presentation. \
                             Lucerna has to be open at the time. What it missed, it leaves."),
                        )
                        .child(div().flex_1())
                        .child(
                            icon_button(
                                "month-back",
                                "chevron-left",
                                t("The month before"),
                                false,
                                true,
                            )
                            .on_click(cx.listener(go(month - 1))),
                        )
                        .child(
                            div()
                                .w(px(150.0))
                                .flex()
                                .justify_center()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(date(first, tr!("%B %Y"))),
                        )
                        .child(
                            icon_button(
                                "month-next",
                                "chevron-right",
                                t("The next month"),
                                false,
                                true,
                            )
                            .on_click(cx.listener(go(month + 1))),
                        )
                        .child(push_button("month-today", None, t("Today"), false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.ui.calendar = 0;
                                this.ui.picked_day = None;
                                this.ui.picked_id = None;
                                cx.notify();
                            }),
                        ))
                        .child(
                            push_button("event-new", Some("plus"), t("New event"), true).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.new_event(picked.to_string(), window, cx)
                                }),
                            ),
                        ),
                    )
                    .child(self.month(first, picked, today, cx)),
            )
            .child(match self.picked_event(cx) {
                Some(event) => self.event_side(event, picked, cx),
                None => self.day_side(picked, cx),
            })
    }

    fn picked_event(&self, cx: &Context<Self>) -> Option<EventSetting> {
        let events = &self.settings.read(cx).get().events;
        events
            .iter()
            .find(|e| Some(e.id) == self.ui.picked_id)
            .cloned()
    }

    fn month(&self, first: Date, picked: Date, today: Date, cx: &mut Context<Self>) -> Div {
        // Weeks start on Sunday.
        let lead = i64::from(first.weekday().to_sunday_zero_offset());
        let start = first.checked_sub(lead.days()).unwrap_or(first);
        let weeks = (lead + i64::from(first.days_in_month()) + 6) / 7;
        let shows = self.document.read(cx).shows().to_vec();
        let mut events = self.settings.read(cx).get().events.clone();
        events.sort_by_key(|e| e.seconds);
        let mut grid = div().flex_1().min_h_0().flex().flex_col().child(
            div().flex().flex_none().children(
                [
                    t("Sun"),
                    t("Mon"),
                    t("Tue"),
                    t("Wed"),
                    t("Thu"),
                    t("Fri"),
                    t("Sat"),
                ]
                .map(|d| detail(d).flex_1().px_2().pb_1()),
            ),
        );
        for week in 0..weeks {
            let mut row = div().flex().flex_1().min_h(px(84.0));
            for day in 0..7i64 {
                let date = start.checked_add((week * 7 + day).days()).unwrap_or(start);
                let text = date.to_string();
                let on = date == picked;
                let (pick, add) = (text.clone(), text.clone());
                let mut cell = div()
                    .id(ElementId::Name(format!("day-{text}").into()))
                    .flex_1()
                    .min_w_0()
                    .p_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .overflow_hidden()
                    .cursor_pointer()
                    .border_1()
                    .border_color(if on {
                        theme::preview_blue()
                    } else {
                        theme::line()
                    })
                    .when(date == today, |d| d.bg(theme::raised()))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                        if e.click_count() == 2 {
                            this.new_event(add.clone(), window, cx);
                            return;
                        }
                        this.ui.picked_day = Some(pick.clone());
                        this.ui.picked_id = None;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(if date.month() == first.month() {
                                theme::soft_white()
                            } else {
                                theme::slate()
                            })
                            .child(date.day().to_string()),
                    );
                for show in shows.iter().filter(|s| s.date.as_deref() == Some(&text)) {
                    let path = show.path.clone();
                    cell = cell.child(
                        entry(
                            format!("cal-{}", path.display()),
                            "list-video",
                            &show.name,
                            false,
                        )
                        .bg(theme::selected())
                        .on_click(cx.listener(
                            move |this, e: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                if e.click_count() >= 2 {
                                    this.open_show(&path, cx);
                                    this.screen = Screen::Present;
                                } else {
                                    this.ui.picked_day = Some(text_of(date));
                                    this.ui.picked_id = None;
                                }
                                cx.notify();
                            },
                        )),
                    );
                }
                for event in events.iter().filter(|e| falls_on(e, date)) {
                    let id = event.id;
                    let label = format!("{} {}", time_of_day(event.seconds), event.name);
                    cell = cell.child(
                        entry(
                            format!("cal-{text}-{id}"),
                            "zap",
                            &label,
                            !runs_on(event, date),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.ui.picked_day = Some(text_of(date));
                            this.ui.picked_id = Some(id);
                            cx.notify();
                        })),
                    );
                }
                row = row.child(cell);
            }
            grid = grid.child(row);
        }
        grid
    }

    /// What there is on a day.
    fn day_side(&self, day: Date, cx: &mut Context<Self>) -> Stateful<Div> {
        let text = day.to_string();
        let mut list = div().flex().flex_col().gap_1();
        let mut empty = true;
        for show in self.document.read(cx).shows() {
            if show.date.as_deref() != Some(&text) {
                continue;
            }
            empty = false;
            let path = show.path.clone();
            list = list.child(
                crate::ui::menu_row(
                    format!("day-show-{}", path.display()),
                    "list-video",
                    show.name.clone(),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.go_to(Section::Shows, cx);
                    this.ui.picked_show = Some(path.clone());
                })),
            );
        }
        let mut events = self.settings.read(cx).get().events.clone();
        events.sort_by_key(|e| e.seconds);
        for event in events.into_iter().filter(|e| falls_on(e, day)) {
            empty = false;
            let id = event.id;
            let name = format!("{}  {}", time_of_day(event.seconds), event.name);
            list = list.child(
                crate::ui::menu_row(format!("day-event-{id}"), "zap", name).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.ui.picked_id = Some(id);
                        cx.notify();
                    },
                )),
            );
        }
        side("calendar-side", 350.0)
            .child(
                div()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(show_date(&text)),
            )
            .children(empty.then(|| {
                detail(t(
                    "Nothing on this day. Double-click a day to add an event.",
                ))
            }))
            .child(list)
            .child(div().flex().child(
                push_button("day-event-new", Some("plus"), t("New event"), false).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.new_event(text.clone(), window, cx)
                    }),
                ),
            ))
    }

    fn repeat_choices(&self, event: &EventSetting, day: Date) -> (String, Vec<Choice>) {
        let id = event.id;
        let bit = 1u8 << day.weekday().to_monday_zero_offset();
        let days = match &event.repeat {
            RepeatSetting::Weekly { days, .. } => *days,
            _ => bit,
        };
        let set = |name: &str, repeat: RepeatSetting| {
            choice(name.to_string(), move |this: &mut Self, _, cx| {
                let repeat = repeat.clone();
                this.change_event(id, |e| e.repeat = repeat, cx)
            })
        };
        let weekly = |every| RepeatSetting::Weekly {
            days,
            every,
            from: day.to_string(),
        };
        let week = ((day.day() - 1) / 7 + 1) as u8;
        let monthly = |week| RepeatSetting::Monthly {
            week,
            day: day.weekday().to_monday_zero_offset() as u8,
        };
        let of_month = |week: u8| {
            tf(
                "{} {} of the month",
                &[&t(WEEKS[usize::from(week)]), &date(day, "%A")],
            )
        };
        let shown = match &event.repeat {
            RepeatSetting::Once(_) => t("Only once").to_string(),
            RepeatSetting::Weekly { every: 0 | 1, .. } => t("Every week").into(),
            RepeatSetting::Weekly { every: 2, .. } => t("Every other week").into(),
            RepeatSetting::Weekly { every, .. } => tf("Every {every} weeks", &[&every]),
            RepeatSetting::Monthly { week, day } => tf(
                "{} {} of the month",
                &[
                    &t(WEEKS[usize::from(*week).min(4)]),
                    &t(DAYS[usize::from(*day).min(6)]),
                ],
            ),
        };
        let mut choices = vec![
            set(t("Only once"), RepeatSetting::Once(day.to_string())),
            set(t("Every week"), weekly(1)),
            set(t("Every other week"), weekly(2)),
            set(t("Every 4 weeks"), weekly(4)),
        ];
        if week <= 4 {
            choices.push(set(&of_month(week), monthly(week)));
        }
        if day.day() + 7 > day.days_in_month() {
            choices.push(set(&of_month(0), monthly(0)));
        }
        (shown, choices)
    }

    fn event_side(&self, event: EventSetting, day: Date, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = event.id;
        let (repeats, choices) = self.repeat_choices(&event, day);
        let mut panel = side("calendar-side", 350.0)
            .child(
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
                            .child(self.field(Field::EventName(id), &event.name, t("Name"), cx)),
                    )
                    .child(self.delete_button(
                        "event-delete",
                        t("Delete this event, on every day"),
                        cx,
                        move |this, cx| {
                            this.settings.update(cx, |s, cx| {
                                s.update(|s| s.events.retain(|e| e.id != id), cx)
                            });
                            this.ui.picked_id = None;
                            cx.notify();
                        },
                    )),
            )
            .child(detail(when(&event)))
            .child(labeled(
                t("Time"),
                self.boxed_field(
                    Field::EventTime(id),
                    &time_of_day(event.seconds),
                    "10:00",
                    cx,
                ),
            ))
            .child(labeled(
                t("Repeats"),
                self.dropdown("event-repeats", repeats, 188.0, choices, cx),
            ));
        match &event.repeat {
            RepeatSetting::Once(date) => {
                panel = panel.child(labeled(
                    t("Date"),
                    self.boxed_field(Field::EventDate(id), &show_date(date), t("Set a date"), cx),
                ));
            }
            RepeatSetting::Weekly { days, from, .. } => {
                let mut row = div().flex().flex_wrap().gap_1();
                // From Sunday, as the calendar.
                for n in [6usize, 0, 1, 2, 3, 4, 5] {
                    let on = days & (1 << n) != 0;
                    row = row.child(
                        pill(format!("event-day-{n}"), t(DAYS[n]), on)
                            .px(px(7.0))
                            .text_size(px(12.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change_event(
                                    id,
                                    |e| {
                                        if let RepeatSetting::Weekly { days, .. } = &mut e.repeat {
                                            *days ^= 1 << n;
                                        }
                                    },
                                    cx,
                                )
                            })),
                    );
                }
                panel = panel.child(row).child(labeled(
                    t("Starting"),
                    self.boxed_field(
                        Field::EventDate(id),
                        &if from.is_empty() {
                            String::new()
                        } else {
                            show_date(from)
                        },
                        t("Any day"),
                        cx,
                    ),
                ));
            }
            RepeatSetting::Monthly { .. } => {}
        }
        let mut steps = div().flex().flex_col().gap_2();
        for (index, setting) in event.steps.iter().enumerate() {
            let Some(step) = to_step(setting) else {
                continue;
            };
            let name = event_steps()
                .into_iter()
                .find(|(_, s)| std::mem::discriminant(s) == std::mem::discriminant(&step))
                .map_or(t("Do this"), |(name, _)| name);
            steps = steps.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(theme::line())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(icon(step_icon(&step), 15.0, theme::mist()))
                            .child(div().flex_1().min_w_0().truncate().child(name))
                            .child(
                                icon_button(
                                    format!("event-step-remove-{index}"),
                                    "x",
                                    t("Remove this"),
                                    false,
                                    true,
                                )
                                .size(px(26.0))
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.change_event(
                                            id,
                                            |e| {
                                                if index < e.steps.len() {
                                                    e.steps.remove(index);
                                                }
                                            },
                                            cx,
                                        )
                                    },
                                )),
                            ),
                    )
                    .child(self.step_controls(Home::Event(id), index, &step, cx)),
            );
        }
        let lights = self.settings.read(cx).get().lights.on;
        let adds = event_steps()
            .into_iter()
            .filter(|(_, step)| lights || !matches!(step, lucerna_core::Step::Lights(_)))
            .map(|(name, step)| {
                choice(name, move |this: &mut Self, _, cx| {
                    let step = this.with_first_choice(step.clone(), cx);
                    this.change_event(id, |e| e.steps.push(to_step_setting(&step)), cx)
                })
            })
            .collect();
        let text = day.to_string();
        let here = !matches!(event.repeat, RepeatSetting::Once(_)) && falls_on(&event, day);
        let skipped = event.skip.contains(&text);
        let (on, run) = (!event.off, event.clone());
        panel
            .child(heading(t("What it does")))
            .child(steps)
            .child(self.dropdown("event-step-new", t("Add something"), 200.0, adds, cx))
            .child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme::line())
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        switch("event-on", if on { t("On") } else { t("Off") }, on).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.change_event(id, |e| e.off = !e.off, cx)
                            }),
                        ),
                    )
                    .child(div().flex_1())
                    .children(here.then(|| {
                        push_button(
                            "event-skip",
                            None,
                            if skipped {
                                tf("Run it on {}", &[&show_date(&text)])
                            } else {
                                tf("Skip {}", &[&show_date(&text)])
                            },
                            false,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.skip_event(id, &text, cx)))
                    }))
                    .child(
                        icon_button("event-run", "play", t("Do it now, to try it"), false, true)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.sequences.update(cx, |s, cx| s.run_event(&run, cx))
                            })),
                    ),
            )
    }

    /// Leaves an event out on one day, or puts it back.
    fn skip_event(&mut self, id: u32, day: &str, cx: &mut Context<Self>) {
        self.change_event(
            id,
            |e| {
                if e.skip.iter().any(|d| d == day) {
                    e.skip.retain(|d| d != day);
                } else {
                    e.skip.push(day.to_string());
                }
            },
            cx,
        );
    }

    /// In Present, the next thing the calendar will do, if it is soon.
    pub(crate) fn coming_up(&self, cx: &mut Context<Self>) -> Option<Div> {
        let now = jiff::Zoned::now().datetime();
        let left = |at: DateTime| {
            now.until(at).map_or(i64::MAX, |s| {
                i64::from(s.get_hours()) * 60 + s.get_minutes()
            })
        };
        let (at, event) = self
            .settings
            .read(cx)
            .get()
            .events
            .iter()
            .filter_map(|e| Some((next(e, now)?, e.clone())))
            .filter(|(at, _)| left(*at) < SOON)
            .min_by_key(|(at, _)| *at)?;
        let (id, day) = (event.id, at.date().to_string());
        let minutes = left(at);
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .rounded_md()
                .bg(theme::raised())
                .text_size(px(12.0))
                .child(icon("calendar", 14.0, theme::warm_gold()))
                .child(div().flex_1().min_w_0().truncate().child(format!(
                    "{} {}, {}",
                    time_of_day(event.seconds),
                    event.name,
                    match minutes {
                        0 => t("in less than a minute").into(),
                        1 => t("in 1 minute").to_string(),
                        n => tf("in {n} minutes", &[&n]),
                    }
                )))
                .child(
                    icon_button("event-skip-now", "x", t("Skip it this time"), false, true)
                        .size(px(24.0))
                        .on_click(cx.listener(move |this, _, _, cx| this.skip_event(id, &day, cx))),
                ),
        )
    }

    /// Puts what was typed for an event where it belongs.
    pub(crate) fn event_field_typed(&mut self, field: Field, text: String, cx: &mut Context<Self>) {
        match field {
            Field::EventName(id) if !text.trim().is_empty() => {
                self.change_event(id, |e| e.name = text.trim().to_string(), cx)
            }
            Field::EventTime(id) => {
                if let Some(time) = parse_time(&text) {
                    self.change_event(id, |e| e.seconds = time, cx);
                }
            }
            Field::EventDate(id) => {
                let day = parse_date(&text, jiff::Zoned::now().date());
                self.change_event(
                    id,
                    |e| match (&mut e.repeat, day) {
                        (RepeatSetting::Once(date), Some(day)) => *date = day,
                        (RepeatSetting::Weekly { from, .. }, Some(day)) => *from = day,
                        (RepeatSetting::Weekly { from, .. }, None) if text.trim().is_empty() => {
                            from.clear()
                        }
                        _ => {}
                    },
                    cx,
                );
            }
            _ => {}
        }
    }
}

fn text_of(date: Date) -> String {
    date.to_string()
}

fn entry(id: String, name: &'static str, label: &str, off: bool) -> Stateful<Div> {
    let full = if off {
        tf("{label} (doesn\u{2019}t run)", &[&label])
    } else {
        label.to_string()
    };
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .px_1()
        .rounded_sm()
        .text_size(px(11.0))
        .cursor_pointer()
        .hover(|s| s.bg(theme::line()))
        .when(off, |d| d.opacity(0.5).line_through())
        .tooltip(move |_, cx| crate::present::tooltip_view(full.clone(), cx))
        .child(icon(name, 12.0, theme::mist()))
        .child(
            // The tooltip says which half of the day.
            div().truncate().child(
                label
                    .replacen(t(" AM "), " ", 1)
                    .replacen(t(" PM "), " ", 1),
            ),
        )
}
