//! The right side of the Present screen: a row of clear buttons, and the
//! operator's own stack of monitor boxes, each showing an output or the
//! slide that's up next. The boxes are kept in the app settings.

use gpui::{Context, Div, ElementId, FontWeight, Stateful, div, prelude::*, px, size};
use lucerna_core::Command;

use crate::{
    docks::Dock,
    layout_view,
    operator::OperatorWindow,
    outputs::{OutputId, OutputInfo, Status},
    present::{info, tooltip_view},
    slide, theme,
};

/// What a monitor box can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// What an output shows now, video included.
    Output(OutputId),
    /// The slide Enter shows next.
    Next,
    /// A small mixer.
    Mixer,
    /// The timers.
    Timers,
    /// The sequences.
    Sequences,
    /// The variables.
    Variables,
}

impl Source {
    fn key(self) -> String {
        match self {
            Source::Output(id) => format!("output:{id}"),
            Source::Next => "next".into(),
            Source::Mixer => "mixer".into(),
            Source::Timers => "timers".into(),
            Source::Sequences => "sequences".into(),
            Source::Variables => "variables".into(),
        }
    }

    /// Reads a saved box. Older settings named roles ("audience", "stage"):
    /// those become the first output with that role.
    fn from_key(key: &str, outputs: &[OutputInfo]) -> Option<Source> {
        if key == "next" {
            return Some(Source::Next);
        }
        if key == "mixer" {
            return Some(Source::Mixer);
        }
        if key == "timers" {
            return Some(Source::Timers);
        }
        if key == "sequences" {
            return Some(Source::Sequences);
        }
        if key == "variables" {
            return Some(Source::Variables);
        }
        if let Some(id) = key.strip_prefix("output:") {
            return id.parse().ok().map(Source::Output);
        }
        let slides = match key {
            "audience" => true,
            "stage" => false,
            _ => return None,
        };
        outputs
            .iter()
            .find(|o| o.shows_slides() == slides)
            .map(|o| Source::Output(o.id))
    }
}

/// Which box's source list is open; `ADD` for the add-a-box list.
pub const ADD: usize = usize::MAX;

impl OperatorWindow {
    pub(crate) fn live_side(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let outputs = self.outputs.read(cx).list();
        let boxes: Vec<Source> = self
            .settings
            .read(cx)
            .get()
            .monitor_boxes
            .iter()
            .filter_map(|k| Source::from_key(k, &outputs))
            .collect();
        let error = self.live.read(cx).last_error().map(str::to_string);
        let mut side = div()
            .id("live-side")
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
            .overflow_y_scroll()
            .child(self.clear_bar(cx));
        let count = boxes.len();
        for (index, source) in boxes.into_iter().enumerate() {
            side = side.child(self.monitor_box(index, count, source, &outputs, cx));
        }
        side = side.child(self.add_box(cx));
        if let Some(error) = error {
            side = side.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::gold_light())
                    .child(error),
            );
        }
        side
    }

    /// One button per layer. A button is lit while its layer shows
    /// something, and a click clears that layer. Each tooltip says exactly
    /// what it clears.
    fn clear_bar(&self, cx: &mut Context<Self>) -> Div {
        let snapshot = self.live.read(cx).snapshot();
        let background = snapshot.background.is_some();
        let slide = snapshot.is_live() && !snapshot.slide_cleared;
        let timers = self.timers.read(cx).any_on_screen();
        let any = background || slide || timers || snapshot.blanked;
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::mist())
                            .child("CLEAR"),
                    )
                    .child(info(
                        "clear-info",
                        "Each button is lit while its layer shows something on the outputs. Click a lit button to clear that layer.",
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(clear_button(
                        "clear-background",
                        "Background",
                        "",
                        background,
                        background,
                        "Clear background: stops the video, image or web page behind the slides. \
                         The words stay. It stays cleared until a slide with another background \
                         goes live.",
                        cx,
                        |this, cx| this.media.update(cx, |m, cx| m.clear_background(cx)),
                    ))
                    .child(clear_button(
                        "clear-text",
                        "Slide",
                        "C",
                        slide,
                        slide,
                        "Clear slide (C): takes the words off the outputs. The background keeps \
                         playing. Click a slide or step to show words again.",
                        cx,
                        |this, cx| {
                            this.live
                                .update(cx, |l, cx| l.apply(Command::ClearSlide, cx))
                        },
                    ))
                    .child(clear_button(
                        "clear-overlay",
                        "Overlay",
                        "",
                        false,
                        false,
                        "Clear overlays: takes logos and lower thirds off the outputs. Nothing to \
                         clear: overlays aren't built yet.",
                        cx,
                        |_, _| {},
                    ))
                    .child(clear_button(
                        "clear-audio",
                        "Audio",
                        "",
                        false,
                        false,
                        "Clear audio: stops music and sounds played on their own. Nothing to \
                         clear: audio files come later. A video's sound clears with Background.",
                        cx,
                        |_, _| {},
                    ))
                    .child(clear_button(
                        "clear-timers",
                        "Timers",
                        "",
                        timers,
                        timers,
                        "Clear timers: takes timers off the audience's screens. They keep \
                         counting on stage screens and in the Timers box.",
                        cx,
                        |this, cx| this.timers.update(cx, |t, cx| t.clear_screen(cx)),
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        clear_button(
                            "clear-all",
                            "Clear all",
                            "",
                            any,
                            any,
                            "Clear all: clears every layer (background, slide, overlays, audio and \
                             timers) and ends black, so the outputs show nothing. Click a slide to \
                             show it again.",
                            cx,
                            |this, cx| {
                                this.timers.update(cx, |t, cx| t.clear_screen(cx));
                                this.live
                                    .update(cx, |l, cx| l.apply(Command::ClearAll, cx))
                            },
                        ),
                    )
                    .child(
                        clear_button(
                            "clear-black",
                            "Black",
                            "B",
                            snapshot.blanked,
                            true,
                            "Black (B): turns the audience outputs black without clearing anything. \
                             Video keeps running underneath so it comes back in step. Press again \
                             to show the outputs.",
                            cx,
                            |this, cx| this.live.update(cx, |l, cx| l.toggle_blank(cx)),
                        )
                        .w(px(110.0))
                        .flex_none(),
                    ),
            )
    }

    fn monitor_box(
        &self,
        index: usize,
        count: usize,
        source: Source,
        outputs: &[OutputInfo],
        cx: &mut Context<Self>,
    ) -> Div {
        let width = self.dock_width(Dock::PresentRight, cx) - 36.0;
        let area = size(px(width), px(width / slide::ASPECT));
        let presentation = self.document.read(cx).presentation().clone();
        let live = self.live.read(cx);
        let snapshot = live.snapshot();
        let preview = live.preview();
        let cued = live.is_cued();
        let output = match source {
            Source::Output(id) => outputs.iter().find(|o| o.id == id).cloned(),
            Source::Next
            | Source::Mixer
            | Source::Timers
            | Source::Sequences
            | Source::Variables => None,
        };
        let label = match (&source, &output) {
            (Source::Next, _) => "Next slide".to_string(),
            (Source::Mixer, _) => "Mixer".to_string(),
            (Source::Timers, _) => "Timers".to_string(),
            (Source::Sequences, _) => "Sequences".to_string(),
            (Source::Variables, _) => "Variables".to_string(),
            (_, Some(output)) => output.name.clone(),
            (_, None) => "Removed output".to_string(),
        };
        let (detail, canvas) = match source {
            Source::Output(_) => {
                let detail = match &output {
                    None => String::new(),
                    Some(o) => match o.status {
                        Status::Live(_) => "On".to_string(),
                        Status::Off => "Off".to_string(),
                        Status::Opening => "Opening".to_string(),
                        Status::Lost => "Display lost".to_string(),
                    },
                };
                (detail, self.output_canvas(output.as_ref(), area, cx))
            }
            Source::Mixer => (String::new(), self.mini_mixer(width, cx)),
            Source::Timers => (String::new(), self.timers_panel(width, cx)),
            Source::Sequences => (String::new(), self.sequences_panel(width, cx)),
            Source::Variables => (String::new(), self.variables_panel(width, cx)),
            Source::Next => {
                let slide = preview.and_then(|c| presentation.slide(c.item, c.slide));
                let detail = match preview {
                    Some(c) if cued => {
                        format!(
                            "Cued \u{00b7} {}",
                            crate::present::describe_slide(&presentation, c)
                        )
                    }
                    Some(c) => crate::present::describe_slide(&presentation, c),
                    None => "Nothing after this slide".into(),
                };
                let canvas = match slide {
                    Some(s) => slide::canvas(&s.elements, s.fill, area),
                    None => slide::canvas(&[], None, area),
                };
                (detail, canvas)
            }
        };
        let menu_open = self.box_menu == Some(index);
        let live_now = snapshot.is_live();
        let frame_color = match (&source, &output) {
            (Source::Next, _) => theme::preview_blue(),
            (_, Some(o)) if live_now && o.shows_slides() => theme::warm_gold(),
            _ => theme::line(),
        };
        let title_color = match (&source, &output) {
            (Source::Next, _) => theme::preview_blue(),
            (_, Some(o)) if o.shows_slides() => theme::warm_gold(),
            _ => theme::mist(),
        };
        let mut title = div()
            .relative()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .id(ElementId::Name(format!("box-source-{index}").into()))
                    .flex()
                    .items_center()
                    .gap_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(title_color)
                    .cursor_pointer()
                    .tooltip(|_, cx| tooltip_view("Choose what this box shows".into(), cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.box_menu = if this.box_menu == Some(index) {
                            None
                        } else {
                            Some(index)
                        };
                        cx.notify();
                    }))
                    .child(label)
                    .child(div().text_size(px(10.0)).child("\u{25be}")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(theme::mist())
                    .child(detail),
            )
            .child(box_tool(
                ElementId::Name(format!("box-up-{index}").into()),
                "\u{25b2}",
                index > 0,
                "Move this box up",
                cx,
                move |this, cx| this.move_box(index, index - 1, cx),
            ))
            .child(box_tool(
                ElementId::Name(format!("box-down-{index}").into()),
                "\u{25bc}",
                index + 1 < count,
                "Move this box down",
                cx,
                move |this, cx| this.move_box(index, index + 1, cx),
            ))
            .child(box_tool(
                ElementId::Name(format!("box-remove-{index}").into()),
                "\u{00d7}",
                true,
                "Remove this box from the panel",
                cx,
                move |this, cx| {
                    this.settings.update(cx, |s, cx| {
                        s.update(
                            |s| {
                                if index < s.monitor_boxes.len() {
                                    s.monitor_boxes.remove(index);
                                }
                            },
                            cx,
                        )
                    })
                },
            ));
        if menu_open {
            title = title.child(
                gpui::deferred(source_menu(outputs, cx, move |this, picked, cx| {
                    this.settings.update(cx, |s, cx| {
                        s.update(
                            |s| {
                                if let Some(slot) = s.monitor_boxes.get_mut(index) {
                                    *slot = picked.key();
                                }
                            },
                            cx,
                        )
                    });
                }))
                .with_priority(1),
            );
        }
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .child(title)
            .child(
                div()
                    .flex_none()
                    .p(px(2.0))
                    .rounded_md()
                    .bg(frame_color)
                    .child(canvas),
            )
    }

    fn add_box(&self, cx: &mut Context<Self>) -> Div {
        let open = self.box_menu == Some(ADD);
        let mut holder = div().relative().flex_none().child(
            div()
                .id("box-add")
                .py_2()
                .flex()
                .justify_center()
                .rounded_md()
                .border_1()
                .border_dashed()
                .border_color(theme::line_strong())
                .text_size(px(12.0))
                .text_color(theme::mist())
                .cursor_pointer()
                .hover(|s| {
                    s.border_color(theme::mist())
                        .text_color(theme::soft_white())
                })
                .tooltip(|_, cx| {
                    tooltip_view(
                        "Add a box showing an output or the next slide. You can add the same \
                         one twice."
                            .into(),
                        cx,
                    )
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.box_menu = if this.box_menu == Some(ADD) {
                        None
                    } else {
                        Some(ADD)
                    };
                    cx.notify();
                }))
                .child("+ Add box"),
        );
        if open {
            holder = holder.child(
                gpui::deferred(source_menu(
                    &self.outputs.read(cx).list(),
                    cx,
                    |this, picked, cx| {
                        this.settings.update(cx, |s, cx| {
                            s.update(|s| s.monitor_boxes.push(picked.key()), cx)
                        });
                    },
                ))
                .with_priority(1),
            );
        }
        holder
    }

    /// What an output with `role` shows now, drawn `area` big.
    /// A small copy of what `output` shows, drawn from its layout at the
    /// shape of its resolution.
    pub(crate) fn output_canvas(
        &self,
        output: Option<&OutputInfo>,
        area: gpui::Size<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) -> Div {
        let snapshot = self.live.read(cx).snapshot();
        let layout = lucerna_core::layout(
            output.map_or(lucerna_core::DEFAULT_LAYOUT, |o| o.layout.as_str()),
        );
        let backdrop = if snapshot.blanked {
            None
        } else {
            self.media.update(cx, |media, cx| media.backdrop(cx))
        };
        let screen = layout_view::screen_size(area, output.and_then(|o| o.resolution));
        let timers = self.timers.read(cx).list();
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
                },
                screen,
            ))
    }

    fn move_box(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if from < s.monitor_boxes.len() && to < s.monitor_boxes.len() {
                        s.monitor_boxes.swap(from, to);
                    }
                },
                cx,
            )
        });
    }
}

/// The list of sources, as a menu below its button.
fn source_menu(
    outputs: &[OutputInfo],
    cx: &mut Context<OperatorWindow>,
    pick: impl Fn(&mut OperatorWindow, Source, &mut Context<OperatorWindow>) + Clone + 'static,
) -> Stateful<Div> {
    let mut menu = div()
        .id("box-menu")
        .absolute()
        .top(px(36.0))
        .left_0()
        .w(px(200.0))
        .py_1()
        .rounded_md()
        .bg(theme::raised())
        .border_1()
        .border_color(theme::line_strong())
        .shadow_lg()
        .occlude();
    let sources = outputs
        .iter()
        .map(|o| {
            (
                Source::Output(o.id),
                format!(
                    "{} ({})",
                    o.name,
                    lucerna_core::layout(&o.layout).name.to_lowercase()
                ),
            )
        })
        .chain([
            (Source::Next, "Next slide".to_string()),
            (Source::Mixer, "Mixer".to_string()),
            (Source::Timers, "Timers".to_string()),
            (Source::Sequences, "Sequences".to_string()),
            (Source::Variables, "Variables".to_string()),
        ]);
    for (source, label) in sources {
        let pick = pick.clone();
        menu = menu.child(
            div()
                .id(ElementId::Name(format!("box-menu-{}", source.key()).into()))
                .px_3()
                .py_1()
                .cursor_pointer()
                .hover(|s| s.bg(theme::line()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.box_menu = None;
                    pick(this, source, cx);
                    cx.notify();
                }))
                .child(label),
        );
    }
    menu
}

#[allow(clippy::too_many_arguments)]
fn clear_button(
    id: &'static str,
    label: &'static str,
    key: &'static str,
    on: bool,
    enabled: bool,
    tip: &'static str,
    cx: &mut Context<OperatorWindow>,
    run: impl Fn(&mut OperatorWindow, &mut Context<OperatorWindow>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .h(px(42.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .rounded_md()
        .border_1()
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .tooltip(move |_, cx| tooltip_view(tip.into(), cx))
        .when(on, |d| {
            d.bg(theme::warm_gold())
                .border_color(theme::warm_gold())
                .text_color(theme::midnight_navy())
        })
        .when(!on, |d| {
            d.bg(theme::raised()).border_color(theme::line_strong())
        })
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.border_color(theme::mist()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    run(this, cx);
                    cx.notify();
                }))
        })
        .when(!enabled, |d| d.text_color(theme::slate()))
        .child(label)
        .children((!key.is_empty()).then(|| {
            div()
                .text_size(px(10.0))
                .font_weight(FontWeight::NORMAL)
                .opacity(0.7)
                .child(key)
        }))
}

fn box_tool(
    id: ElementId,
    label: &'static str,
    enabled: bool,
    tip: &'static str,
    cx: &mut Context<OperatorWindow>,
    run: impl Fn(&mut OperatorWindow, &mut Context<OperatorWindow>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .px_1()
        .text_size(px(11.0))
        .tooltip(move |_, cx| tooltip_view(tip.into(), cx))
        .when(enabled, |d| {
            d.text_color(theme::mist())
                .cursor_pointer()
                .hover(|s| s.text_color(theme::soft_white()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    run(this, cx);
                    cx.notify();
                }))
        })
        .when(!enabled, |d| d.text_color(theme::line_strong()))
        .child(label)
}
