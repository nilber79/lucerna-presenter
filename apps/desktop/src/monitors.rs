//! The right side of Present: the operator view (the operator's own
//! arrangement of what each output shows), the clear bar, and the
//! tabs under it.

use crate::language::{t, tf};
use gpui::{Context, Div, ElementId, FontWeight, Stateful, div, prelude::*, px, size};
use lucerna_core::{Command, OverlayKind};
use lucerna_storage::settings::Right;

use crate::{
    arrange::{Arranged, hidden_note},
    docks::Dock,
    icons::icon,
    layout_view,
    library_screen::Section,
    operator::OperatorWindow,
    outputs::{OutputId, OutputInfo, Status},
    present::tooltip_view,
    run_list::Ghost,
    scrollbar::Scrolls,
    slide, theme,
    ui::{SideTab, context_line, context_row, detail, float, icon_button, menu_row, tab, tab_row},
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

    /// The outputs with a picture in the operator view.
    pub(crate) fn pictured_outputs(
        &self,
        outputs: &[OutputInfo],
        cx: &Context<Self>,
    ) -> Vec<crate::outputs::OutputId> {
        self.view_boxes(outputs, cx)
            .into_iter()
            .filter_map(|b| match b.source {
                Source::Output(id) => Some(id),
                Source::Next => None,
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
            .children(error.map(|e| {
                div()
                    .text_size(px(12.0))
                    .text_color(theme::soft_gold())
                    .child(e)
            }))
            .children(self.coming_up(cx))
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
            .child(crate::ui::heading(t("Operator view")))
            .child(
                icon_button(
                    "arrange-view",
                    if arranging {
                        "check"
                    } else {
                        "layout-dashboard"
                    },
                    if arranging {
                        t("Done arranging")
                    } else {
                        t("Arrange: choose which outputs show here, their size and order")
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
                        t("Add an output or the next slide"),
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
        if !arranging {
            let drawing = self.ui.drawing.open;
            title = title.child(
                div().absolute().right(px(36.0)).child(
                    icon_button(
                        "draw-open",
                        "signature",
                        t("Draw on the live slide, point at it or zoom in"),
                        drawing,
                        true,
                    )
                    .size(px(28.0))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_drawing(cx))),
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
                    .scrolls("operator-view")
                    .child(pictures)
                    .when(nothing, |d| {
                        d.child(detail(t(
                            "Nothing here yet. Click the button above to add your outputs.",
                        )))
                    }),
            )
    }

    fn add_box_menu(&self, outputs: &[OutputInfo], cx: &mut Context<Self>) -> Div {
        let mut menu = float().top(px(32.0)).right_0().w(px(230.0)).p_1();
        let choices = outputs
            .iter()
            .map(|o| (Source::Output(o.id), "monitor", o.name.clone()))
            .chain([(Source::Next, "skip-forward", t("Next slide").to_string())]);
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
        let (name, frame, canvas) = match view.source {
            Source::Output(_) => {
                let live = output
                    .is_some_and(|o| matches!(o.status, Status::Live(_)) && o.shows_slides(cx))
                    && snapshot.shows_slide();
                (
                    output.map(|o| o.name.clone()).unwrap_or_default(),
                    if live {
                        theme::warm_gold()
                    } else {
                        theme::line_strong()
                    },
                    self.output_canvas(output, area, cx),
                )
            }
            Source::Next => (
                match self.sequences.read(cx).next_row(cx).and_then(|row| {
                    let items = &snapshot.presentation.as_ref()?.items;
                    Some(items.get(row)?.name.clone())
                }) {
                    Some(action) => tf("Next slide, after {action}", &[&action]),
                    None => t("Next slide").to_string(),
                },
                theme::line_strong(),
                self.next_canvas(area, cx),
            ),
        };
        let switch = output.map(|o| self.output_switch(o, cx));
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
            .when_some(output.map(|o| o.id), |d, id| {
                d.on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                        this.output_menu(id, e.position, cx)
                    }),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_h(px(24.0))
                    .text_size(px(12.0))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .children(switch),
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
                                    t("Full width")
                                } else {
                                    t("Half width")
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
                                t("Take it out of the operator view. The output stays as it is."),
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

    /// The right-click menu of an output's picture: the layouts it can show,
    /// and its settings.
    fn output_menu(
        &mut self,
        id: crate::outputs::OutputId,
        at: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        let outputs = self.outputs.read(cx).list();
        let Some(output) = outputs.iter().find(|o| o.id == id) else {
            return;
        };
        let mut rows: Vec<_> = crate::layouts::all(cx)
            .into_iter()
            .map(|layout| {
                let now = layout.id == output.layout;
                context_row(
                    if now { "check" } else { "layout-dashboard" },
                    layout.name,
                    move |this, _, cx| {
                        this.change_outputs(cx, |o, cx| o.set_layout(id, &layout.id, cx))
                    },
                )
            })
            .collect();
        rows.push(context_line());
        rows.push(context_row(
            "settings",
            t("Output settings"),
            move |this, _, cx| {
                this.go_to(crate::library_screen::Section::Outputs, cx);
            },
        ));
        let title = tf("Layout shown on {}", &[&output.name]);
        self.open_context(at, title, rows, cx);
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
        let slide = snapshot.shows_slide() || !self.live.read(cx).marks().is_empty();
        let has = |kind| snapshot.overlays.iter().any(|o| o.kind == kind);
        let messages = has(OverlayKind::Message) || has(OverlayKind::Audience);
        let overlays = has(OverlayKind::Design);
        let timers = self.timers.read(cx).any_on_screen();
        let music = self.music.read(cx).active() || self.music.read(cx).pads_play();
        let any =
            background || slide || messages || overlays || timers || music || snapshot.blanked;
        div()
            .flex_none()
            .flex()
            .gap(px(5.0))
            .child(clear_button(
                "clear-background",
                "image",
                t("Clear the background (video, picture or web page). The words stay."),
                background,
                cx,
                |this, cx| this.media.update(cx, |m, cx| m.clear_background(cx)),
            ))
            .child(clear_button(
                "clear-slide",
                "type",
                t("Clear the slide (C), on the stage too. The background keeps playing."),
                slide,
                cx,
                |this, cx| {
                    this.live
                        .update(cx, |l, cx| l.apply(Command::ClearSlide, cx))
                },
            ))
            .child(clear_button(
                "clear-messages",
                "message-square",
                t("Take every message off"),
                messages,
                cx,
                |this, cx| {
                    this.live.update(cx, |l, cx| {
                        l.apply(Command::ClearOverlays(OverlayKind::Message), cx);
                        l.apply(Command::ClearOverlays(OverlayKind::Audience), cx)
                    })
                },
            ))
            // Only while there are any: most never use them.
            .children(has(OverlayKind::Captions).then(|| {
                clear_button(
                    "clear-captions",
                    "captions",
                    t("Stop the live captions"),
                    true,
                    cx,
                    |this, cx| this.captions.update(cx, |c, cx| c.stop(cx)),
                )
            }))
            .child(clear_button(
                "clear-overlays",
                "layers",
                t("Take every overlay off"),
                overlays,
                cx,
                |this, cx| {
                    this.live.update(cx, |l, cx| {
                        l.apply(Command::ClearOverlays(OverlayKind::Design), cx)
                    })
                },
            ))
            .child(clear_button(
                "clear-music",
                "music",
                t("Stop the music and sounds"),
                music,
                cx,
                |this, cx| this.music.update(cx, |m, cx| m.stop(cx)),
            ))
            .child(clear_button(
                "clear-timers",
                "timer",
                t("Take timers off the audience\u{2019}s screens. They keep counting on stage."),
                timers,
                cx,
                |this, cx| this.timers.update(cx, |t, cx| t.clear_screen(cx)),
            ))
            .child(clear_button(
                "black",
                "monitor-off",
                t("Black (B): turns the screens black without clearing anything. Press again to \
                 bring them back."),
                snapshot.blanked,
                cx,
                |this, cx| this.live.update(cx, |l, cx| l.toggle_blank(cx)),
            ))
            .child(
                div()
                    .id("clear-all")
                    .flex_1()
                    .min_w(px(66.0))
                    .px_1()
                    .whitespace_nowrap()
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
                            t("Clear everything on every screen: slide, background, messages, \
                             overlays, timers and music. Running actions stop too. Clocks and timers on stage \
                             keep going.")
                                .into(),
                            cx,
                        )
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.clear_all(cx)))
                    .child(t("Clear all")),
            )
    }

    pub(crate) fn clear_all(&mut self, cx: &mut Context<Self>) {
        self.sequences.update(cx, |s, cx| s.clear_everything(cx));
        cx.notify();
    }

    fn side_tabs(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.ui.side_tab;
        // Only the open one says its name, so the bar can be narrow.
        let mut tabs = tab_row();
        for (which, picture, name) in [
            (SideTab::Timers, "timer", t("Timers")),
            (SideTab::Actions, "zap", t("Actions")),
            (SideTab::Messages, "message-square", t("Messages")),
            (SideTab::Overlays, "layers", t("Overlays")),
            (SideTab::Sounds, "volume-2", t("Sounds")),
        ] {
            tabs = tabs.child(
                tab(
                    format!("side-{name}"),
                    Some(picture),
                    if chosen == which { name } else { "" },
                    chosen == which,
                )
                .map(|d| {
                    if chosen == which {
                        d.flex_grow(2.5)
                    } else {
                        d.px_1()
                            .gap_0()
                            .tooltip(move |_, cx| tooltip_view(name.into(), cx))
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ui.side_tab = which;
                    cx.notify();
                })),
            );
        }
        let (list, section) = match chosen {
            SideTab::Timers => (self.timer_rows(cx), Some(Section::Timers)),
            SideTab::Actions => (self.action_rows(cx), Some(Section::Actions)),
            SideTab::Messages => (self.message_rows(cx), Some(Section::Messages)),
            SideTab::Overlays => (self.overlay_rows(cx), Some(Section::Overlays)),
            // Set up right there.
            SideTab::Sounds => (self.sound_pads(cx), None),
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
                    // Room for the scroll bar beside the buttons.
                    .pr_3()
                    .scrolls("side-list")
                    .child(list)
                    .children(
                        section
                            .filter(|_| self.may(Right::Setup, cx))
                            .map(|section| {
                                div()
                                    .id("side-setup")
                                    .py_2()
                                    .text_size(px(12.0))
                                    .text_color(theme::mist())
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(theme::soft_white()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.go_to(section, cx);
                                    }))
                                    .child(t("Set these up\u{2026}"))
                            }),
                    ),
            )
    }

    fn timer_rows(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col().children(self.timecode_row(cx));
        let timers = self.timers.read(cx).list();
        let hidden = timers.iter().filter(|t| t.hidden).count();
        for (index, timer) in timers.into_iter().enumerate().filter(|(_, t)| !t.hidden) {
            let id = timer.id;
            let on = timer.on_screen;
            let until = matches!(timer.kind, lucerna_core::TimerKind::Until(_));
            let state = match (until, timer.off, timer.running) {
                (true, true, _) => tf("{}, off", &[&timer.text]),
                (true, false, false) if timer.days == 0 => tf("{}, no days picked", &[&timer.text]),
                (true, false, false) => tf("{}, not counting now", &[&timer.text]),
                _ => timer.text.clone(),
            };
            let row = side_row(timer.name.clone(), state, timer.running, timer.overtime)
                .children((!until).then(|| {
                    icon_button(
                        format!("timer-reset-{id}"),
                        "skip-back",
                        t("Back to the start"),
                        false,
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.timers.update(cx, |t, cx| t.reset(id, cx))
                    }))
                }))
                .child(
                    icon_button(
                        format!("timer-screen-{id}"),
                        "monitor",
                        if on {
                            t("On the audience\u{2019}s screens. Click to take it off.")
                        } else {
                            t("Show it to the audience too. Stage screens always show it.")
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
                        if timer.off { "play" } else { "pause" },
                        match (until, timer.off) {
                            (true, true) => t("Turn it on"),
                            (true, false) => t("Turn it off"),
                            (false, true) => t("Start"),
                            (false, false) => t("Pause"),
                        },
                        timer.running,
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.timers.update(cx, |t, cx| t.toggle_run(id, cx))
                    })),
                );
            list = list.child(self.arranged(Arranged::Timers, index, &timer.name, row, cx));
        }
        list.children(hidden_note(hidden))
    }

    fn action_rows(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col();
        let sequences = self.sequences.read(cx);
        let hidden = sequences.list().iter().filter(|s| s.hidden).count();
        let rows: Vec<_> = sequences
            .list()
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.hidden)
            .map(|(index, s)| {
                let state = match (sequences.run_of(s.id), sequences.wait_left_ms(s.id)) {
                    (Some(_), Some(left)) => tf("Waiting {} s", &[&(left / 1000 + 1)]),
                    (Some(run), None) => {
                        if run.state() == lucerna_core::RunState::WaitingForGo {
                            t("Waiting for you: click to go on").into()
                        } else {
                            t("Running").into()
                        }
                    }
                    (None, _) => match sequences.outcome(s.id) {
                        Some(outcome) => outcome.to_string(),
                        None if s.steps.len() == 1 => t("1 step").into(),
                        None => tf("{} steps", &[&s.steps.len()]),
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
                    index,
                )
            })
            .collect();
        if rows.is_empty() && hidden == 0 {
            return list
                .child(detail(t("No actions yet.")).py_2())
                .children(self.scene_rows(cx));
        }
        for (id, name, state, running, held, index) in rows {
            let row = side_row(name.clone(), state, running, false)
                .when(running, |d| {
                    d.child(
                        icon_button(
                            format!("action-stop-{id}"),
                            "square",
                            t("Stop"),
                            false,
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sequences.update(cx, |s, cx| s.stop(id, cx))
                        })),
                    )
                })
                .child(
                    icon_button(
                        format!("action-run-{id}"),
                        "play",
                        if held { t("Go on") } else { t("Run") },
                        held,
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sequences
                            .update(cx, |s, cx| if held { s.go(id, cx) } else { s.run(id, cx) })
                    })),
                );
            list = list.child(self.arranged(Arranged::Actions, index, &name, row, cx));
        }
        list.children(hidden_note(hidden))
            .children(self.scene_rows(cx))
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
        let marks = self.live.read(cx).marks().clone();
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
        let shows_slides = layout.shows_slides();
        let id = output.map(|o| o.id);
        let motion = output.filter(|_| shows_slides).and_then(|o| {
            let mut followers = self.previews.borrow_mut();
            let follower = followers.entry(o.id).or_default();
            follower.follow(&snapshot, &backdrop, o.fade_ms)
        });
        let zooms = shows_slides && marks.is_moving();
        if motion.is_some() || zooms || layout_view::scrolls(&layout, &snapshot, id) {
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
                    output: id,
                    moving: true,
                    marks: Some(&marks),
                    bare: output.is_some_and(OutputInfo::is_bare),
                },
                screen,
            ))
    }
}

/// A row of the Timers and Actions tabs: name, state, then its buttons.
pub(crate) fn side_row(name: String, state: String, lit: bool, late: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1()
        .py_1()
        .min_h(px(50.0))
        .border_b_1()
        .border_color(theme::line())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                .children((!state.is_empty()).then(|| {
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
                        .child(state)
                })),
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
        // They give way in a narrow dock.
        .h(px(38.0))
        .flex_1()
        .min_w(px(22.0))
        .max_w(px(38.0))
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
