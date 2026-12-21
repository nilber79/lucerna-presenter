//! The Timers box for the Present screen's right panel: each timer's time,
//! start and pause, reset, length, kind, and whether the audience sees it.

use gpui::{Context, Div, ElementId, FontWeight, Stateful, div, prelude::*, px};
use lucerna_core::TimerKind;

use crate::{
    operator::OperatorWindow,
    present::tooltip_view,
    theme,
    timers::{TimerView, time_of_day},
};

impl OperatorWindow {
    /// The timers, one row each, and a button to add one.
    pub(crate) fn timers_panel(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let timers = self.timers.read(cx).list();
        let mut col = div()
            .w(px(width))
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .rounded_md()
            .bg(theme::deep_navy());
        for timer in timers {
            col = col.child(self.timer_row(timer, cx));
        }
        col.child(
            tool(
                "timer-add",
                "+ Timer".into(),
                false,
                "Add a five-minute countdown",
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.timers.update(cx, |t, cx| t.add(cx));
            })),
        )
    }

    fn timer_row(&self, timer: TimerView, cx: &mut Context<Self>) -> Div {
        let id = timer.id;
        let kind = match timer.kind {
            TimerKind::Countdown(s) => format!("Countdown \u{00b7} {} min", s / 60),
            TimerKind::Until(s) => format!("Until {}", time_of_day(s)),
            TimerKind::CountUp => "Count up".to_string(),
        };
        let until = matches!(timer.kind, TimerKind::Until(_));
        let step_tip = if until {
            "Move the time it counts down to"
        } else {
            "Make the countdown longer or shorter (starts it over)"
        };
        let mut buttons = div().flex().items_center().gap_1();
        if !until {
            buttons = buttons
                .child(
                    tool(
                        ElementId::Name(format!("timer-run-{id}").into()),
                        if timer.running {
                            "\u{23f8}"
                        } else {
                            "\u{25b6}"
                        }
                        .into(),
                        timer.running,
                        if timer.running { "Pause" } else { "Start" },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.timers.update(cx, |t, cx| t.toggle_run(id, cx));
                    })),
                )
                .child(
                    tool(
                        ElementId::Name(format!("timer-reset-{id}").into()),
                        "\u{21ba}".into(),
                        false,
                        "Back to the start",
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.timers.update(cx, |t, cx| t.reset(id, cx));
                    })),
                );
        }
        if !matches!(timer.kind, TimerKind::CountUp) {
            let step = if until { 5 } else { 1 };
            buttons = buttons
                .child(
                    tool(
                        ElementId::Name(format!("timer-less-{id}").into()),
                        "\u{2212}".into(),
                        false,
                        step_tip,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.timers.update(cx, |t, cx| t.adjust(id, -step, cx));
                    })),
                )
                .child(
                    tool(
                        ElementId::Name(format!("timer-more-{id}").into()),
                        "+".into(),
                        false,
                        step_tip,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.timers.update(cx, |t, cx| t.adjust(id, step, cx));
                    })),
                );
        }
        buttons = buttons
            .child(
                tool(
                    ElementId::Name(format!("timer-screen-{id}").into()),
                    "Screen".into(),
                    timer.on_screen,
                    if timer.on_screen {
                        "The audience sees this timer over the slides. Click to take it off."
                    } else {
                        "Show this timer to the audience, over the slides"
                    },
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.timers.update(cx, |t, cx| t.toggle_screen(id, cx));
                })),
            )
            .child(
                tool(
                    ElementId::Name(format!("timer-remove-{id}").into()),
                    "\u{00d7}".into(),
                    false,
                    "Remove this timer",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.timers.update(cx, |t, cx| t.remove(id, cx));
                })),
            );
        div()
            .flex()
            .flex_col()
            .gap_1()
            .pb_2()
            .border_b_1()
            .border_color(theme::line())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id(ElementId::Name(format!("timer-kind-{id}").into()))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .cursor_pointer()
                            .tooltip(|_, cx| {
                                tooltip_view(
                                    "Click to switch between a countdown, a countdown to a \
                                     time of day, and a count up"
                                        .into(),
                                    cx,
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.timers.update(cx, |t, cx| t.cycle_kind(id, cx));
                            }))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(timer.name.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.0))
                                    .text_color(theme::mist())
                                    .child(kind),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .text_size(px(22.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if timer.overtime {
                                gpui::hsla(0.0, 0.75, 0.6, 1.0)
                            } else if timer.running {
                                theme::soft_white()
                            } else {
                                theme::mist()
                            })
                            .child(timer.text),
                    ),
            )
            .child(buttons)
    }
}

/// A small button; `on` fills it gold.
fn tool(id: impl Into<ElementId>, label: String, on: bool, tip: &str) -> Stateful<Div> {
    let tip = tip.to_string();
    div()
        .id(id.into())
        .flex_none()
        .px(px(6.0))
        .py(px(2.0))
        .rounded_sm()
        .border_1()
        .text_size(px(12.0))
        .cursor_pointer()
        .when(on, |d| {
            d.bg(theme::warm_gold())
                .border_color(theme::warm_gold())
                .text_color(theme::ink())
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!on, |d| {
            d.border_color(theme::slate())
                .text_color(theme::soft_white())
                .hover(|s| s.border_color(theme::gold_light()))
        })
        .tooltip(move |_, cx| tooltip_view(tip.clone(), cx))
        .child(label)
}
