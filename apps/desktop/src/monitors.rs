//! The right side of the Present screen: a row of clear buttons, and the
//! operator's own stack of monitor boxes, each showing an output or the
//! slide that's up next. The boxes are kept in the app settings.

use gpui::{Context, Div, ElementId, FontWeight, Hsla, Stateful, div, prelude::*, px, size};
use lucerna_core::{AudienceView, Command, Element};

use crate::{operator::OperatorWindow, present::tooltip_view, slide, stage, theme};

/// Width of the right side.
pub const SIDE_WIDTH: f32 = 400.0;

/// What a monitor box can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// What the audience outputs show now, video included.
    Audience,
    /// The stage display.
    Stage,
    /// The slide Enter shows next.
    Next,
}

impl Source {
    const ALL: [Source; 3] = [Source::Audience, Source::Stage, Source::Next];

    fn key(self) -> &'static str {
        match self {
            Source::Audience => "audience",
            Source::Stage => "stage",
            Source::Next => "next",
        }
    }

    fn from_key(key: &str) -> Option<Source> {
        Source::ALL.into_iter().find(|s| s.key() == key)
    }

    fn label(self) -> &'static str {
        match self {
            Source::Audience => "Audience output",
            Source::Stage => "Stage output",
            Source::Next => "Next slide",
        }
    }

    fn color(self) -> Hsla {
        match self {
            Source::Audience => theme::warm_gold(),
            Source::Stage => theme::mist(),
            Source::Next => theme::preview_blue(),
        }
    }
}

/// Which box's source list is open; `ADD` for the add-a-box list.
pub const ADD: usize = usize::MAX;

impl OperatorWindow {
    pub(crate) fn live_side(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let boxes: Vec<Source> = self
            .settings
            .read(cx)
            .get()
            .monitor_boxes
            .iter()
            .filter_map(|k| Source::from_key(k))
            .collect();
        let error = self.live.read(cx).last_error().map(str::to_string);
        let mut side = div()
            .id("live-side")
            .w(px(SIDE_WIDTH))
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
            side = side.child(self.monitor_box(index, count, source, cx));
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

    /// One button per thing that can be cleared, each saying exactly what
    /// it does.
    fn clear_bar(&self, cx: &mut Context<Self>) -> Div {
        let snapshot = self.live.read(cx).snapshot();
        let cleared_bg = self.media.read(cx).background_cleared();
        let live = snapshot.is_live();
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::mist())
                            .child("CLEAR"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(if live {
                                theme::warm_gold()
                            } else {
                                theme::mist()
                            })
                            .child(if live { "Live" } else { "Not live" }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(clear_button(
                        "clear-text",
                        "Text",
                        "C",
                        snapshot.slide_cleared,
                        live,
                        "Clear text (C): hides the words on the audience outputs. The background \
                         keeps playing. Press again to bring the words back.",
                        cx,
                        |this, cx| {
                            this.live
                                .update(cx, |l, cx| l.apply(Command::ClearSlide, cx))
                        },
                    ))
                    .child(clear_button(
                        "clear-media",
                        "Media",
                        "",
                        cleared_bg,
                        live,
                        "Clear media: stops the video or web page behind the slides, so only \
                         the words show. It comes back when a slide with its own background \
                         goes live.",
                        cx,
                        |this, cx| {
                            if this.media.read(cx).background_cleared() {
                                this.media.update(cx, |m, cx| m.use_slide_backgrounds(cx));
                            } else {
                                this.media.update(cx, |m, cx| m.clear_background(cx));
                            }
                        },
                    ))
                    .child(clear_button(
                        "clear-black",
                        "Black",
                        "B",
                        snapshot.blanked,
                        live,
                        "Black screen (B): turns the audience outputs black, words and \
                         background. Video keeps running underneath so it comes back in step. \
                         Press again to show them.",
                        cx,
                        |this, cx| this.live.update(cx, |l, cx| l.toggle_blank(cx)),
                    ))
                    .child(clear_button(
                        "clear-all",
                        "All",
                        "",
                        false,
                        live,
                        "Clear all: hides the words and stops the background. The show stays \
                         live: click or step to a slide to show it again.",
                        cx,
                        |this, cx| {
                            if !this.live.read(cx).snapshot().slide_cleared {
                                this.live
                                    .update(cx, |l, cx| l.apply(Command::ClearSlide, cx));
                            }
                            this.media.update(cx, |m, cx| m.clear_background(cx));
                        },
                    ))
                    .child(clear_button(
                        "end-show",
                        "End",
                        "",
                        false,
                        live,
                        "End show: nothing is live any more and the outputs go black. Click a \
                         slide or press Enter to start again.",
                        cx,
                        |this, cx| this.live.update(cx, |l, cx| l.apply(Command::End, cx)),
                    )),
            )
    }

    fn monitor_box(
        &self,
        index: usize,
        count: usize,
        source: Source,
        cx: &mut Context<Self>,
    ) -> Div {
        let width = SIDE_WIDTH - 36.0;
        let area = size(px(width), px(width / slide::ASPECT));
        let presentation = self.document.read(cx).presentation().clone();
        let live = self.live.read(cx);
        let snapshot = live.snapshot();
        let preview = live.preview();
        let cued = live.is_cued();
        let (detail, canvas) = match source {
            Source::Audience => {
                let view = AudienceView::from_snapshot(&snapshot);
                let elements: &[Element] = if view.blanked { &[] } else { &view.elements };
                let frame = if view.blanked {
                    None
                } else {
                    self.media.update(cx, |media, cx| media.frame(cx))
                };
                let detail = match snapshot.cursor {
                    Some(c) => crate::present::describe_slide(&presentation, c),
                    None => "Not live".into(),
                };
                (detail, slide::canvas_with_video(elements, frame, area))
            }
            Source::Stage => {
                let unit = (f32::from(area.height) / 60.0).max(3.5);
                (String::new(), stage::stage_screen(&snapshot, area, unit))
            }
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
                    Some(s) => slide::canvas(&s.elements, area),
                    None => slide::canvas(&[], area),
                };
                (detail, canvas)
            }
        };
        let menu_open = self.box_menu == Some(index);
        let live_now = snapshot.is_live();
        let frame_color = match source {
            Source::Audience if live_now => theme::warm_gold(),
            Source::Next => theme::preview_blue(),
            _ => theme::line(),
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
                    .text_color(source.color())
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
                    .child(source.label())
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
                gpui::deferred(source_menu(cx, move |this, picked, cx| {
                    this.settings.update(cx, |s, cx| {
                        s.update(
                            |s| {
                                if let Some(slot) = s.monitor_boxes.get_mut(index) {
                                    *slot = picked.key().into();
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
                gpui::deferred(source_menu(cx, |this, picked, cx| {
                    this.settings.update(cx, |s, cx| {
                        s.update(|s| s.monitor_boxes.push(picked.key().into()), cx)
                    });
                }))
                .with_priority(1),
            );
        }
        holder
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
    for source in Source::ALL {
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
                .child(source.label()),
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
        .h(px(46.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .rounded_md()
        .border_1()
        .text_size(px(13.0))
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
