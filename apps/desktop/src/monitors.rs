//! The right side of Present: the operator view (the operator's own
//! arrangement of what each output shows), the clear bar, Back and Next,
//! and the Timers, Actions and Messages tabs.

use gpui::{Context, Div, ElementId, FontWeight, Stateful, div, prelude::*, px, size};
use lucerna_core::Command;

use crate::{
    docks::Dock,
    icons::icon,
    layout_view,
    library_screen::Section,
    operator::{OperatorWindow, Screen},
    outputs::{OutputId, OutputInfo, Status},
    present::tooltip_view,
    run_list::Ghost,
    slide, theme,
    ui::{Field, SideTab, detail, float, icon_button, menu_row, push_button, tab, tab_row},
};

/// What a box of the operator view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// What an output shows now, video included.
    Output(OutputId),
    /// The slide shown next.
    Next,
}

/// One box of the operator view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ViewBox {
    source: Source,
    /// Half the width, so two sit side by side.
    half: bool,
}

impl ViewBox {
    fn key(self) -> String {
        let source = match self.source {
            Source::Output(id) => format!("output:{id}"),
            Source::Next => "next".into(),
        };
        if self.half {
            format!("{source}|half")
        } else {
            source
        }
    }

    /// Reads a saved box. Older settings named roles ("audience", "stage"):
    /// those become the first output with that role. Boxes that aren't
    /// pictures any more (the old mixer and timers boxes) are dropped.
    fn from_key(key: &str, outputs: &[OutputInfo], cx: &gpui::App) -> Option<ViewBox> {
        let (key, half) = match key.strip_suffix("|half") {
            Some(key) => (key, true),
            None => (key, false),
        };
        let source = if key == "next" {
            Source::Next
        } else if let Some(id) = key.strip_prefix("output:") {
            Source::Output(id.parse().ok()?)
        } else {
            let slides = match key {
                "audience" => true,
                "stage" => false,
                _ => return None,
            };
            Source::Output(outputs.iter().find(|o| o.shows_slides(cx) == slides)?.id)
        };
        Some(ViewBox { source, half })
    }
}

/// A box being dragged to a new place.
#[derive(Debug, Clone, Copy)]
struct BoxDrag(usize);

/// The room between boxes.
const GAP: f32 = 10.0;

impl OperatorWindow {
    fn view_boxes(&self, outputs: &[OutputInfo], cx: &Context<Self>) -> Vec<ViewBox> {
        self.settings
            .read(cx)
            .get()
            .monitor_boxes
            .iter()
            .filter_map(|k| ViewBox::from_key(k, outputs, cx))
            .filter(|b| match b.source {
                Source::Output(id) => outputs.iter().any(|o| o.id == id),
                Source::Next => true,
            })
            .collect()
    }

    fn set_boxes(&mut self, boxes: Vec<ViewBox>, cx: &mut Context<Self>) {
        let keys = boxes.into_iter().map(ViewBox::key).collect();
        self.settings
            .update(cx, |s, cx| s.update(|s| s.monitor_boxes = keys, cx));
        cx.notify();
    }

    pub(crate) fn live_side(&self, cx: &mut Context<Self>) -> Div {
        let error = self.live.read(cx).last_error().map(str::to_string);
        div()
            .w(px(self.dock_width(Dock::PresentRight, cx)))
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .py_3()
            .bg(theme::deep_navy())
            .border_l_1()
            .border_color(theme::line())
            .child(self.operator_view(cx))
            .child(self.clear_bar(cx))
            .child(self.step_buttons(cx))
            .child(self.next_preview(cx))
            .children(error.map(|e| {
                div()
                    .text_size(px(12.0))
                    .text_color(theme::gold_light())
                    .child(e)
            }))
            .child(self.side_tabs(cx))
    }

    /// The operator's own arrangement of pictures of the outputs.
    fn operator_view(&self, cx: &mut Context<Self>) -> Div {
        let outputs = self.outputs.read(cx).list();
        let boxes = self.view_boxes(&outputs, cx);
        let arranging = self.ui.arranging;
        let width = self.dock_width(Dock::PresentRight, cx) - 34.0;
        let mut pictures = div().flex().flex_wrap().gap(px(GAP));
        for (index, view) in boxes.iter().enumerate() {
            let w = if view.half {
                ((width - GAP) / 2.0).floor()
            } else {
                width
            };
            pictures = pictures.child(self.view_box(index, *view, w, &outputs, cx));
        }
        let nothing = boxes.is_empty();
        let mut title = div()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .child(crate::ui::heading("Operator view"))
            .child(
                icon_button(
                    "arrange-view",
                    if arranging {
                        "check"
                    } else {
                        "layout-dashboard"
                    },
                    if arranging {
                        "Done arranging"
                    } else {
                        "Arrange: choose which outputs show here, their size and order"
                    },
                    arranging,
                    true,
                )
                .size(px(28.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ui.arranging = !this.ui.arranging;
                    this.box_menu = None;
                    cx.notify();
                })),
            );
        if arranging {
            title = title.child(
                div().absolute().right(px(36.0)).child(
                    icon_button(
                        "add-view",
                        "plus",
                        "Add an output or the next slide",
                        false,
                        true,
                    )
                    .size(px(28.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.box_menu = match this.box_menu {
                            None => Some(0),
                            Some(_) => None,
                        };
                        cx.notify();
                    })),
                ),
            );
        }
        if self.box_menu.is_some() {
            title = title.child(gpui::deferred(self.add_box_menu(&outputs, cx)).with_priority(1));
        }
        div()
            .flex_shrink_1()
            .min_h(px(120.0))
            .max_h(px(f32::from(self.viewport.height) * 0.56))
            .flex()
            .flex_col()
            .gap_2()
            .child(title.flex_none())
            .child(
                div()
                    .id("operator-view")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(pictures)
                    .when(nothing, |d| {
                        d.child(detail(
                            "Nothing here yet. Click the button above to add your outputs.",
                        ))
                    }),
            )
    }

    fn add_box_menu(&self, outputs: &[OutputInfo], cx: &mut Context<Self>) -> Div {
        let mut menu = float().top(px(32.0)).right_0().w(px(230.0)).p_1();
        let choices = outputs
            .iter()
            .map(|o| (Source::Output(o.id), "monitor", o.name.clone()))
            .chain([(Source::Next, "skip-forward", "Next slide".to_string())]);
        for (n, (source, picture, name)) in choices.enumerate() {
            menu = menu.child(menu_row(format!("view-add-{n}"), picture, name).on_click(
                cx.listener(move |this, _, _, cx| {
                    let outputs = this.outputs.read(cx).list();
                    let mut boxes = this.view_boxes(&outputs, cx);
                    let half = !boxes.is_empty();
                    boxes.push(ViewBox { source, half });
                    this.box_menu = None;
                    this.set_boxes(boxes, cx);
                }),
            ));
        }
        menu
    }

    fn view_box(
        &self,
        index: usize,
        view: ViewBox,
        width: f32,
        outputs: &[OutputInfo],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let inner = width - 4.0;
        let area = size(px(inner), px(inner / slide::ASPECT));
        let snapshot = self.live.read(cx).snapshot();
        let output = match view.source {
            Source::Output(id) => outputs.iter().find(|o| o.id == id),
            Source::Next => None,
        };
        let (name, state, frame, canvas) = match view.source {
            Source::Output(_) => {
                let state = match output.map(|o| &o.status) {
                    Some(Status::Live(_)) => "",
                    Some(Status::Opening) => "Opening",
                    Some(Status::Lost) => "Display lost",
                    _ => "Off",
                };
                let live = state.is_empty() && snapshot.shows_slide();
                (
                    output.map(|o| o.name.clone()).unwrap_or_default(),
                    state,
                    if live && output.is_some_and(|o| o.shows_slides(cx)) {
                        theme::warm_gold()
                    } else {
                        theme::line_strong()
                    },
                    self.output_canvas(output, area, cx),
                )
            }
            Source::Next => (
                "Next slide".to_string(),
                "",
                theme::line_strong(),
                self.next_canvas(area, cx),
            ),
        };
        let arranging = self.ui.arranging;
        let ghost = name.clone();
        let mut card = div()
            .id(ElementId::Name(format!("view-{index}").into()))
            .w(px(width))
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex_none()
                    .p(px(2.0))
                    .rounded_md()
                    .bg(frame)
                    .child(canvas),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.0))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(div().text_color(theme::mist()).child(state)),
            );
        if arranging {
            card = card
                .relative()
                .cursor_grab()
                .on_drag(BoxDrag(index), move |_, _, _, cx| {
                    let name = ghost.clone();
                    cx.new(|_| Ghost(name))
                })
                .drag_over::<BoxDrag>(|s, _, _, _| s.bg(theme::selected()))
                .on_drop(cx.listener(move |this, drag: &BoxDrag, _, cx| {
                    let outputs = this.outputs.read(cx).list();
                    let mut boxes = this.view_boxes(&outputs, cx);
                    if drag.0 < boxes.len() {
                        let moved = boxes.remove(drag.0);
                        boxes.insert(index.min(boxes.len()), moved);
                        this.set_boxes(boxes, cx);
                    }
                }))
                .child(
                    div()
                        .absolute()
                        .top(px(6.0))
                        .right(px(6.0))
                        .flex()
                        .rounded_md()
                        .bg(theme::raised())
                        .child(
                            icon_button(
                                format!("view-size-{index}"),
                                if view.half { "maximize" } else { "columns-2" },
                                if view.half {
                                    "Full width"
                                } else {
                                    "Half width"
                                },
                                false,
                                true,
                            )
                            .size(px(28.0))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let outputs = this.outputs.read(cx).list();
                                    let mut boxes = this.view_boxes(&outputs, cx);
                                    if let Some(b) = boxes.get_mut(index) {
                                        b.half = !b.half;
                                    }
                                    this.set_boxes(boxes, cx);
                                },
                            )),
                        )
                        .child(
                            icon_button(
                                format!("view-remove-{index}"),
                                "x",
                                "Take it out of the operator view. The output stays as it is.",
                                false,
                                true,
                            )
                            .size(px(28.0))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let outputs = this.outputs.read(cx).list();
                                    let mut boxes = this.view_boxes(&outputs, cx);
                                    if index < boxes.len() {
                                        boxes.remove(index);
                                    }
                                    this.set_boxes(boxes, cx);
                                },
                            )),
                        ),
                );
        }
        card
    }

    fn next_canvas(&self, area: gpui::Size<gpui::Pixels>, cx: &mut Context<Self>) -> Div {
        let presentation = self.document.read(cx).presentation().clone();
        let next = self
            .live
            .read(cx)
            .preview()
            .and_then(|c| presentation.slide(c.item, c.slide));
        match next {
            Some(s) => {
                let backdrop = self.slide_backdrop(s, cx);
                slide::canvas_with_video(&s.elements, s.fill, backdrop, area)
            }
            None => slide::canvas(&[], None, area),
        }
    }

    /// One lit icon per layer that shows something; a click clears it.
    fn clear_bar(&self, cx: &mut Context<Self>) -> Div {
        let snapshot = self.live.read(cx).snapshot();
        let background = snapshot.background.is_some();
        let slide = snapshot.shows_slide();
        let overlays = !snapshot.overlays.is_empty();
        let timers = self.timers.read(cx).any_on_screen();
        let music = self.music.read(cx).active();
        let any = background || slide || overlays || timers || music || snapshot.blanked;
        div()
            .flex_none()
            .flex()
            .gap(px(5.0))
            .child(clear_button(
                "clear-background",
                "image",
                "Clear the background (video, picture or web page). The words stay.",
                background,
                cx,
                |this, cx| this.media.update(cx, |m, cx| m.clear_background(cx)),
            ))
            .child(clear_button(
                "clear-slide",
                "type",
                "Clear the slide (C). The background keeps playing.",
                slide,
                cx,
                |this, cx| {
                    this.live
                        .update(cx, |l, cx| l.apply(Command::ClearSlide, cx))
                },
            ))
            .child(clear_button(
                "clear-overlays",
                "layers",
                "Clear messages and logos",
                overlays,
                cx,
                |this, cx| {
                    this.live
                        .update(cx, |l, cx| l.apply(Command::ClearOverlays, cx))
                },
            ))
            .child(clear_button(
                "clear-music",
                "music",
                "Stop the music",
                music,
                cx,
                |this, cx| this.music.update(cx, |m, cx| m.stop(cx)),
            ))
            .child(clear_button(
                "clear-timers",
                "timer",
                "Take timers off the audience\u{2019}s screens. They keep counting on stage.",
                timers,
                cx,
                |this, cx| this.timers.update(cx, |t, cx| t.clear_screen(cx)),
            ))
            .child(clear_button(
                "black",
                "monitor-off",
                "Black (B): turns the screens black without clearing anything. Press again to \
                 bring them back.",
                snapshot.blanked,
                cx,
                |this, cx| this.live.update(cx, |l, cx| l.toggle_blank(cx)),
            ))
            .child(
                div()
                    .id("clear-all")
                    .flex_1()
                    .min_w(px(66.0))
                    .h(px(38.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .border_1()
                    .border_color(theme::line_strong())
                    .bg(theme::raised())
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .when(!any, |d| d.text_color(theme::slate()))
                    .when(any, |d| {
                        d.cursor_pointer().hover(|s| s.border_color(theme::mist()))
                    })
                    .tooltip(|_, cx| {
                        tooltip_view(
                            "Clear everything on every screen: slide, background, messages, timers \
                             and music. Running actions stop too. Clocks and timers on stage \
                             keep going."
                                .into(),
                            cx,
                        )
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.clear_all(cx)))
                    .child("Clear all"),
            )
    }

    pub(crate) fn clear_all(&mut self, cx: &mut Context<Self>) {
        self.sequences.update(cx, |s, cx| s.clear_everything(cx));
        cx.notify();
    }

    fn step_buttons(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex_none()
            .flex()
            .gap_2()
            .child(
                push_button("step-back", None, "Back", false)
                    .h(px(42.0))
                    .w(px(100.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.live.update(cx, |l, cx| l.apply(Command::Previous, cx))
                    })),
            )
            .child(
                push_button("step-next", None, "Next slide", true)
                    .h(px(42.0))
                    .flex_1()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.live.update(cx, |l, cx| l.take(cx));
                    })),
            )
    }

    /// The slide that comes next, small, with its name.
    fn next_preview(&self, cx: &mut Context<Self>) -> Div {
        let presentation = self.document.read(cx).presentation().clone();
        let next = self.live.read(cx).preview();
        let words = next.map_or("Nothing after this slide".to_string(), |c| {
            crate::present::describe_slide(&presentation, c)
        });
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .child(
                self.next_canvas(size(px(104.0), px(104.0 / slide::ASPECT)), cx)
                    .flex_none()
                    .rounded_sm(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(crate::ui::heading("Next"))
                    .child(div().text_size(px(13.0)).child(words)),
            )
    }

    fn side_tabs(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.ui.side_tab;
        let mut tabs = tab_row();
        for (which, picture, name) in [
            (SideTab::Timers, "timer", "Timers"),
            (SideTab::Actions, "zap", "Actions"),
            (SideTab::Messages, "message-square", "Messages"),
        ] {
            tabs = tabs.child(
                tab(format!("side-{name}"), Some(picture), name, chosen == which).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.ui.side_tab = which;
                        cx.notify();
                    }),
                ),
            );
        }
        let (list, section) = match chosen {
            SideTab::Timers => (self.timer_rows(cx), Section::Timers),
            SideTab::Actions => (self.action_rows(cx), Section::Actions),
            SideTab::Messages => (self.message_rows(cx), Section::Messages),
        };
        div()
            .flex_1()
            .min_h(px(130.0))
            .flex()
            .flex_col()
            .gap_2()
            .child(tabs)
            .child(
                div()
                    .id("side-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(list)
                    .child(
                        div()
                            .id("side-setup")
                            .py_2()
                            .text_size(px(12.0))
                            .text_color(theme::mist())
                            .cursor_pointer()
                            .hover(|s| s.text_color(theme::soft_white()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.ui.section = section;
                                this.screen = Screen::Library;
                                cx.notify();
                            }))
                            .child("Set these up in Library\u{2026}"),
                    ),
            )
    }

    fn timer_rows(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col();
        for timer in self.timers.read(cx).list() {
            let id = timer.id;
            let on = timer.on_screen;
            list = list.child(
                side_row(
                    timer.name.clone(),
                    timer.text.clone(),
                    timer.running,
                    timer.overtime,
                )
                .child(
                    icon_button(
                        format!("timer-reset-{id}"),
                        "skip-back",
                        "Back to the start",
                        false,
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.timers.update(cx, |t, cx| t.reset(id, cx))
                    })),
                )
                .child(
                    icon_button(
                        format!("timer-screen-{id}"),
                        "monitor",
                        if on {
                            "On the audience\u{2019}s screens. Click to take it off."
                        } else {
                            "Show it to the audience too. Stage screens always show it."
                        },
                        on,
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.timers.update(cx, |t, cx| t.toggle_screen(id, cx))
                    })),
                )
                .child(
                    icon_button(
                        format!("timer-run-{id}"),
                        if timer.running { "pause" } else { "play" },
                        if timer.running { "Pause" } else { "Start" },
                        timer.running,
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.timers.update(cx, |t, cx| t.toggle_run(id, cx))
                    })),
                ),
            );
        }
        list
    }

    fn action_rows(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col();
        let sequences = self.sequences.read(cx);
        let rows: Vec<_> = sequences
            .list()
            .iter()
            .map(|s| {
                let state = match (sequences.run_of(s.id), sequences.wait_left_ms(s.id)) {
                    (Some(_), Some(left)) => format!("Waiting {} s", left / 1000 + 1),
                    (Some(run), None) => {
                        if run.state() == lucerna_core::RunState::WaitingForGo {
                            "Waiting for you: click to go on".into()
                        } else {
                            "Running".into()
                        }
                    }
                    (None, _) => match sequences.outcome(s.id) {
                        Some(outcome) => outcome.to_string(),
                        None if s.steps.len() == 1 => "1 step".into(),
                        None => format!("{} steps", s.steps.len()),
                    },
                };
                let held = sequences
                    .run_of(s.id)
                    .is_some_and(|r| r.state() == lucerna_core::RunState::WaitingForGo);
                (
                    s.id,
                    s.name.clone(),
                    state,
                    sequences.run_of(s.id).is_some(),
                    held,
                )
            })
            .collect();
        if rows.is_empty() {
            return list.child(detail("No actions yet.").py_2());
        }
        for (id, name, state, running, held) in rows {
            list = list.child(
                side_row(name, state, running, false)
                    .when(running, |d| {
                        d.child(
                            icon_button(format!("action-stop-{id}"), "square", "Stop", false, true)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.sequences.update(cx, |s, cx| s.stop(id, cx))
                                })),
                        )
                    })
                    .child(
                        icon_button(
                            format!("action-run-{id}"),
                            "play",
                            if held { "Go on" } else { "Run" },
                            held,
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sequences
                                .update(cx, |s, cx| if held { s.go(id, cx) } else { s.run(id, cx) })
                        })),
                    ),
            );
        }
        list
    }

    fn message_rows(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col();
        let messages = self.settings.read(cx).get().messages.clone();
        let shown: Vec<u32> = self
            .live
            .read(cx)
            .snapshot()
            .overlays
            .iter()
            .map(|o| o.id)
            .collect();
        if messages.is_empty() {
            return list.child(detail("No messages yet.").py_2());
        }
        for message in messages {
            let id = message.id;
            let on = shown.contains(&id);
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(theme::line())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(message.name.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .text_size(px(12.0))
                                    .text_color(theme::mist())
                                    .child(self.field(
                                        Field::MessageText(id),
                                        &message.text,
                                        "Type the message",
                                        cx,
                                    )),
                            ),
                    )
                    .child(
                        icon_button(
                            format!("message-{id}"),
                            if on { "eye-off" } else { "eye" },
                            if on { "Take it off" } else { "Show it" },
                            on,
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if on {
                                this.live
                                    .update(cx, |l, cx| l.apply(Command::HideOverlay(id), cx));
                            } else {
                                crate::messages::show(&this.live, &this.settings, id, cx);
                            }
                            cx.notify();
                        })),
                    ),
            );
        }
        list
    }

    /// A small copy of what `output` shows, drawn from its layout at the
    /// shape of its resolution.
    pub(crate) fn output_canvas(
        &self,
        output: Option<&OutputInfo>,
        area: gpui::Size<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) -> Div {
        let snapshot = self.live.read(cx).snapshot();
        let layout = crate::layouts::find(
            output.map_or(lucerna_core::DEFAULT_LAYOUT, |o| o.layout.as_str()),
            cx,
        );
        let outputs = self.outputs.read(cx).layouts(cx);
        let backdrop = if snapshot.blanked {
            None
        } else {
            self.media.update(cx, |media, cx| media.backdrop(cx))
        };
        let screen = layout_view::screen_size(area, output.and_then(|o| o.resolution));
        let timers = self.timers.read(cx).list();
        // It moves as the output does.
        let shows_slides = layout.boxes.iter().any(|b| {
            matches!(
                b.content,
                lucerna_core::BoxContent::Slide | lucerna_core::BoxContent::OutputCopy(_)
            )
        });
        let motion = output.filter(|_| shows_slides).and_then(|o| {
            let mut followers = self.previews.borrow_mut();
            let follower = followers.entry(o.id).or_default();
            follower.follow(&snapshot, &backdrop, o.fade_ms, cx)
        });
        if motion.is_some() {
            self.previews_moving.set(true);
        }
        div()
            .w(area.width)
            .h(area.height)
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::output_black())
            .child(layout_view::draw(
                &layout,
                layout_view::Inputs {
                    snapshot: &snapshot,
                    backdrop,
                    timers: &timers,
                    outputs: &outputs,
                    motion: motion.as_ref(),
                },
                screen,
            ))
    }
}

/// A row of the Timers and Actions tabs: name, state, then its buttons.
fn side_row(name: String, state: String, lit: bool, late: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .py_1()
        .border_b_1()
        .border_color(theme::line())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.0))
                        .text_color(if late {
                            theme::alert()
                        } else if lit {
                            theme::warm_gold()
                        } else {
                            theme::mist()
                        })
                        .child(state),
                ),
        )
}

fn clear_button(
    id: &'static str,
    picture: &'static str,
    tip: &'static str,
    on: bool,
    cx: &mut Context<OperatorWindow>,
    run: impl Fn(&mut OperatorWindow, &mut Context<OperatorWindow>) + 'static,
) -> Stateful<Div> {
    // Black is a switch, so it works while it is off too.
    let enabled = on || id == "black";
    div()
        .id(id)
        .size(px(38.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .border_1()
        .border_color(if on {
            theme::warm_gold()
        } else {
            theme::line_strong()
        })
        .when(on, |d| d.bg(theme::warm_gold()))
        .tooltip(move |_, cx| tooltip_view(tip.into(), cx))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.border_color(theme::mist()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    run(this, cx);
                    cx.notify();
                }))
        })
        .child(icon(
            picture,
            18.0,
            if on {
                theme::ink()
            } else if enabled {
                theme::mist()
            } else {
                theme::slate()
            },
        ))
}
