//! The Sequences box for the Present screen's right panel: run, Go and
//! stop each sequence, see which step it is on, click a step to run it on
//! its own (unless the sequence runs in order), and edit the steps.

use gpui::{Context, Div, ElementId, FontWeight, Stateful, div, prelude::*, px};
use lucerna_core::{RunState, Sequence, Step};

use crate::{operator::OperatorWindow, present::tooltip_view, text_edit::EditorEvent, theme};

/// The steps "+ Step" offers, by label.
const STEP_CHOICES: [&str; 14] = [
    "Show the live slide",
    "Next slide",
    "Clear slide",
    "Clear background",
    "Clear all",
    "Black on",
    "Black off",
    "Start loop",
    "Stop loop",
    "Start timer",
    "Timer on screen",
    "Set variable",
    "Wait 5 s",
    "Wait for Go",
];

impl OperatorWindow {
    /// The sequences and a button to add one.
    pub(crate) fn sequences_panel(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let list = self.sequences.read(cx).list().to_vec();
        let mut col = div()
            .w(px(width))
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .rounded_md()
            .bg(theme::deep_navy());
        if list.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::mist())
                    .child("No sequences yet."),
            );
        }
        for sequence in list {
            col = col.child(self.sequence_card(sequence, cx));
        }
        col.child(
            tool(
                "sequence-add",
                "+ Sequence".into(),
                false,
                "Add a sequence: steps run with one click",
            )
            .on_click(cx.listener(|this, _, _, cx| {
                let id = this.sequences.update(cx, |s, cx| s.add(cx));
                this.editing_sequence = Some(id);
                cx.notify();
            })),
        )
    }

    fn sequence_card(&self, sequence: Sequence, cx: &mut Context<Self>) -> Div {
        let id = sequence.id;
        let sequences = self.sequences.read(cx);
        let run = sequences.run_of(id).cloned();
        let wait_left = sequences.wait_left_ms(id);
        let editing = self.editing_sequence == Some(id);
        let renaming = self.renaming_sequence == Some(id);
        let count = sequence.steps.len();

        let status = match run.as_ref().map(|r| r.state()) {
            None => {
                let steps = format!("{count} step{}", if count == 1 { "" } else { "s" });
                match sequences.outcome(id) {
                    Some(outcome) => format!("{steps} \u{00b7} {outcome}"),
                    None => steps,
                }
            }
            Some(RunState::WaitingForGo) => "Waiting for Go".into(),
            Some(RunState::WaitingUntil(_)) => {
                format!("Waiting {} s", wait_left.map_or(0, |ms| (ms + 999) / 1000))
            }
            Some(_) => "Running".into(),
        };
        let waiting = matches!(
            run.as_ref().map(|r| r.state()),
            Some(RunState::WaitingForGo | RunState::WaitingUntil(_))
        );

        let name: gpui::AnyElement = if renaming {
            div()
                .flex_1()
                .child(self.sequence_name_editor.clone())
                .into_any_element()
        } else {
            let name = sequence.name.clone();
            div()
                .id(ElementId::Name(format!("seq-name-{id}").into()))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .tooltip(|_, cx| tooltip_view("Click to rename".into(), cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.renaming_sequence = Some(id);
                    let name = name.clone();
                    this.sequence_name_editor
                        .update(cx, |e, cx| e.set_text(&name, cx));
                    let handle =
                        gpui::Focusable::focus_handle(this.sequence_name_editor.read(cx), cx);
                    window.focus(&handle, cx);
                    cx.notify();
                }))
                .child(sequence.name.clone())
                .into_any_element()
        };

        let mut header = div().flex().items_center().gap_1().child(name);
        if waiting {
            header = header.child(
                tool(
                    ElementId::Name(format!("seq-go-{id}").into()),
                    "Go".into(),
                    true,
                    "Carry on past the wait",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sequences.update(cx, |s, cx| s.go(id, cx));
                })),
            );
        }
        if run.is_some() {
            header = header.child(
                tool(
                    ElementId::Name(format!("seq-stop-{id}").into()),
                    "Stop".into(),
                    false,
                    "Stop the sequence where it is",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sequences.update(cx, |s, cx| s.stop(id, cx));
                })),
            );
        } else {
            header = header.child(
                tool(
                    ElementId::Name(format!("seq-run-{id}").into()),
                    "\u{25b6} Run".into(),
                    false,
                    "Run every step from the first",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sequences.update(cx, |s, cx| s.run(id, cx));
                })),
            );
        }
        header = header.child(
            tool(
                ElementId::Name(format!("seq-edit-{id}").into()),
                "Edit".into(),
                editing,
                "Change the steps",
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.editing_sequence = if this.editing_sequence == Some(id) {
                    None
                } else {
                    Some(id)
                };
                this.step_menu_open = false;
                cx.notify();
            })),
        );

        let in_order = sequence.in_order;
        let mut info = div()
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(11.0))
            .text_color(theme::mist())
            .child(div().flex_1().child(status));
        info = info.child(
            tool(
                ElementId::Name(format!("seq-order-{id}").into()),
                if in_order { "In order" } else { "Any step" }.into(),
                in_order,
                if in_order {
                    "Steps only run in turn, so nothing skips a wait. Click to also let a \
                     click on a step run just that step."
                } else {
                    "A click on a step runs just that step. Click to make steps run only \
                     in turn."
                },
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sequences
                    .update(cx, |s, cx| s.edit(id, |q| q.in_order ^= true, cx));
            })),
        );

        let next = run.as_ref().map(|r| r.next_step());
        let mut steps = div().flex().flex_col().gap(px(2.0));
        for (index, step) in sequence.steps.iter().enumerate() {
            steps = steps.child(self.step_row(&sequence, index, step, next, editing, cx));
        }

        let mut card = div()
            .flex()
            .flex_col()
            .gap_1()
            .pb_2()
            .border_b_1()
            .border_color(theme::line())
            .child(header)
            .child(info)
            .child(steps);
        if editing {
            let mut add = div().relative().flex().gap_1().child(
                tool(
                    ElementId::Name(format!("seq-add-step-{id}").into()),
                    "+ Step \u{25be}".into(),
                    false,
                    "Add a step at the end",
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.step_menu_open = !this.step_menu_open;
                    cx.notify();
                })),
            );
            add = add.child(
                tool(
                    ElementId::Name(format!("seq-remove-{id}").into()),
                    "Delete sequence".into(),
                    false,
                    "Remove this sequence",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sequences.update(cx, |s, cx| s.remove(id, cx));
                    this.editing_sequence = None;
                    cx.notify();
                })),
            );
            if self.step_menu_open {
                add = add.child(gpui::deferred(self.step_menu(id, cx)).with_priority(1));
            }
            card = card.child(add);
        }
        card
    }

    fn step_row(
        &self,
        sequence: &Sequence,
        index: usize,
        step: &Step,
        next: Option<usize>,
        editing: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = sequence.id;
        let alone = lucerna_core::may_run_alone(sequence, index);
        let is_next = next == Some(index);
        let label = format!("{}. {}", index + 1, self.step_label(step, cx));
        let mut row = div()
            .id(ElementId::Name(format!("seq-{id}-step-{index}").into()))
            .flex()
            .items_center()
            .gap_1()
            .px_1()
            .rounded_sm()
            .text_size(px(12.0))
            .when(is_next, |d| {
                d.bg(theme::raised()).text_color(theme::warm_gold())
            })
            .when(!is_next && step.is_wait(), |d| d.text_color(theme::mist()))
            .child(div().flex_1().min_w_0().truncate().child(label));
        if !editing && alone {
            row = row
                .cursor_pointer()
                .hover(|s| s.bg(theme::line()))
                .tooltip(|_, cx| tooltip_view("Click to run just this step".into(), cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.sequences.update(cx, |s, cx| s.run_step(id, index, cx));
                }));
        }
        if editing {
            let count = sequence.steps.len();
            if let Step::Wait(_) = step {
                row = row
                    .child(small(id, index, "less", "\u{2212}").on_click(
                        cx.listener(move |this, _, _, cx| this.change_step(id, index, -1, cx)),
                    ))
                    .child(small(id, index, "more", "+").on_click(
                        cx.listener(move |this, _, _, cx| this.change_step(id, index, 1, cx)),
                    ));
            }
            if matches!(
                step,
                Step::StartLoop(_)
                    | Step::StartTimer(_)
                    | Step::TimerOnScreen(..)
                    | Step::Black(_)
                    | Step::SetVariable(..)
            ) {
                row = row.child(small(id, index, "cycle", "\u{21c4}").on_click(
                    cx.listener(move |this, _, _, cx| this.change_step(id, index, 1, cx)),
                ));
            }
            row = row
                .child(small(id, index, "up", "\u{25b2}").when(index > 0, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.sequences.update(cx, |s, cx| {
                            s.edit(id, |q| q.steps.swap(index, index - 1), cx)
                        });
                    }))
                }))
                .child(
                    small(id, index, "down", "\u{25bc}").when(index + 1 < count, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            this.sequences.update(cx, |s, cx| {
                                s.edit(id, |q| q.steps.swap(index, index + 1), cx)
                            });
                        }))
                    }),
                )
                .child(small(id, index, "x", "\u{00d7}").on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.sequences.update(cx, |s, cx| {
                            s.edit(
                                id,
                                |q| {
                                    q.steps.remove(index);
                                },
                                cx,
                            )
                        });
                    },
                )));
        }
        row
    }

    /// Changes a step's value: a wait's seconds by `delta`, or the next
    /// folder, timer, or on/off.
    fn change_step(&mut self, id: u32, index: usize, delta: i64, cx: &mut Context<Self>) {
        let folders = self.settings.read(cx).get().media_folders.clone();
        let timers: Vec<u32> = self.timers.read(cx).list().iter().map(|t| t.id).collect();
        let variables = self.live.read(cx).snapshot().variables.clone();
        let next_of = |list: &[u32], now: u32| {
            let at = list.iter().position(|&t| t == now).map_or(0, |i| i + 1);
            list.get(at % list.len().max(1)).copied().unwrap_or(now)
        };
        self.sequences.update(cx, |s, cx| {
            s.edit(
                id,
                |q| {
                    let Some(step) = q.steps.get_mut(index) else {
                        return;
                    };
                    *step = match step.clone() {
                        Step::Wait(s) => Step::Wait((i64::from(s) + delta).clamp(1, 600) as u32),
                        Step::Black(on) => Step::Black(!on),
                        // The next variable, with the value it has now.
                        Step::SetVariable(name, value) => variables
                            .iter()
                            .skip_while(|(n, _)| **n != name)
                            .nth(1)
                            .or_else(|| variables.iter().next())
                            .map_or(Step::SetVariable(name, value), |(n, v)| {
                                Step::SetVariable(n.clone(), v.clone())
                            }),
                        Step::StartTimer(t) => Step::StartTimer(next_of(&timers, t)),
                        Step::TimerOnScreen(t, on) => {
                            // On, off, then the next timer.
                            if on {
                                Step::TimerOnScreen(t, false)
                            } else {
                                Step::TimerOnScreen(next_of(&timers, t), true)
                            }
                        }
                        Step::StartLoop(folder) => {
                            let at = folders
                                .iter()
                                .position(|f| f.to_string_lossy() == folder)
                                .map_or(0, |i| i + 1);
                            folders
                                .get(at % folders.len().max(1))
                                .map_or(Step::StartLoop(folder), |f| {
                                    Step::StartLoop(f.to_string_lossy().into_owned())
                                })
                        }
                        other => other,
                    };
                },
                cx,
            )
        });
    }

    fn step_menu(&self, id: u32, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut menu = div()
            .id("step-menu")
            .absolute()
            .top(px(24.0))
            .left_0()
            .w(px(200.0))
            .py_1()
            .rounded_md()
            .bg(theme::raised())
            .border_1()
            .border_color(theme::line_strong())
            .shadow_lg()
            .occlude();
        for (n, label) in STEP_CHOICES.iter().enumerate() {
            menu = menu.child(
                div()
                    .id(ElementId::Name(format!("step-choice-{n}").into()))
                    .px_3()
                    .py(px(3.0))
                    .text_size(px(12.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::line()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let step = this.new_step(n, cx);
                        this.sequences
                            .update(cx, |s, cx| s.edit(id, |q| q.steps.push(step), cx));
                        this.step_menu_open = false;
                        cx.notify();
                    }))
                    .child(*label),
            );
        }
        menu
    }

    fn new_step(&self, choice: usize, cx: &mut Context<Self>) -> Step {
        let first_timer = self.timers.read(cx).list().first().map_or(1, |t| t.id);
        let first_folder = self
            .settings
            .read(cx)
            .get()
            .media_folders
            .first()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let live = self.live.read(cx);
        let cursor = live.snapshot().cursor.or(live.preview());
        match choice {
            0 => cursor.map_or(Step::Next, |c| Step::ShowSlide {
                item: c.item,
                slide: c.slide,
            }),
            1 => Step::Next,
            2 => Step::ClearSlide,
            3 => Step::ClearBackground,
            4 => Step::ClearAll,
            5 => Step::Black(true),
            6 => Step::Black(false),
            7 => Step::StartLoop(first_folder),
            8 => Step::StopLoop,
            9 => Step::StartTimer(first_timer),
            10 => Step::TimerOnScreen(first_timer, true),
            11 => {
                // The first variable, set to the value it has now.
                let vars = &self.live.read(cx).snapshot().variables;
                vars.iter().next().map_or(Step::Wait(5), |(n, v)| {
                    Step::SetVariable(n.clone(), v.clone())
                })
            }
            12 => Step::Wait(5),
            _ => Step::WaitForGo,
        }
    }

    /// A step in words, with the names of what it uses.
    fn step_label(&self, step: &Step, cx: &mut Context<Self>) -> String {
        let timer_name = |id: u32, cx: &mut Context<Self>| {
            self.timers
                .read(cx)
                .list()
                .into_iter()
                .find(|t| t.id == id)
                .map_or_else(|| "a removed timer".to_string(), |t| t.name)
        };
        match step {
            Step::ShowSlide { item, slide } => {
                let presentation = self.document.read(cx).presentation();
                match presentation.items.get(*item) {
                    Some(i) => format!("Show {} \u{00b7} slide {}", i.name, slide + 1),
                    None => format!("Show item {} slide {}", item + 1, slide + 1),
                }
            }
            Step::Next => "Next slide".into(),
            Step::ClearSlide => "Clear slide".into(),
            Step::ClearBackground => "Clear background".into(),
            Step::ClearAll => "Clear all".into(),
            Step::Black(true) => "Black on".into(),
            Step::Black(false) => "Black off".into(),
            Step::StartLoop(folder) => {
                let name = std::path::Path::new(folder)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "(no media folder)".into());
                format!("Loop {name}")
            }
            Step::StopLoop => "Stop loop".into(),
            Step::StartTimer(id) => format!("Start {}", timer_name(*id, cx)),
            Step::TimerOnScreen(id, true) => format!("{} on screen", timer_name(*id, cx)),
            Step::TimerOnScreen(id, false) => format!("{} off screen", timer_name(*id, cx)),
            Step::SetVariable(name, value) => format!("Set {{{name}}} to \"{value}\""),
            Step::Wait(seconds) => format!("Wait {seconds} s"),
            Step::WaitForGo => "Wait for Go".into(),
        }
    }

    pub(crate) fn sequence_name_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        let Some(id) = self.renaming_sequence else {
            return;
        };
        match event {
            EditorEvent::Changed => {
                let name = self.sequence_name_editor.read(cx).text().trim().to_string();
                if !name.is_empty() {
                    self.sequences
                        .update(cx, |s, cx| s.edit(id, |q| q.name = name, cx));
                }
            }
            EditorEvent::Done | EditorEvent::Left => self.renaming_sequence = None,
        }
        cx.notify();
    }
}

fn small(id: u32, index: usize, what: &str, label: &'static str) -> Stateful<Div> {
    div()
        .id(ElementId::Name(format!("seq-{id}-{index}-{what}").into()))
        .flex_none()
        .px(px(4.0))
        .rounded_sm()
        .text_size(px(11.0))
        .text_color(theme::mist())
        .cursor_pointer()
        .hover(|s| s.text_color(theme::soft_white()).bg(theme::line()))
        .child(label)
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
