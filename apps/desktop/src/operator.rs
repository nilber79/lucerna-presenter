//! The operator window: the presentation's slides, the live preview,
//! transport controls, output setup and the display event log.

use std::sync::Arc;

use gpui::{
    AnyElement, Context, Div, ElementId, Entity, FontWeight, Hsla, Image, ImageFormat,
    SharedString, Stateful, Subscription, Window, div, img, prelude::*, px, size,
};
use lucerna_core::{AudienceView, Cursor, Element};

use crate::{
    live::Live,
    outputs::{Outputs, Role, Status, describe},
    slide, theme,
};

const THUMB_WIDTH: f32 = 208.0;
const SIDE_WIDTH: f32 = 380.0;

/// Root view of the operator window.
pub struct OperatorWindow {
    live: Entity<Live>,
    outputs: Entity<Outputs>,
    logo: Arc<Image>,
    _observers: [Subscription; 2],
}

impl OperatorWindow {
    /// Creates the view, redrawing when live state or outputs change.
    pub fn new(live: Entity<Live>, outputs: Entity<Outputs>, cx: &mut Context<Self>) -> Self {
        let observers = [
            cx.observe(&live, |_, _, cx| cx.notify()),
            cx.observe(&outputs, |_, _, cx| cx.notify()),
        ];
        Self {
            live,
            outputs,
            logo: Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("../assets/lucerna-symbol.svg").to_vec(),
            )),
            _observers: observers,
        }
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let snapshot = self.live.read(cx).snapshot();
        let (state, color) = if !snapshot.is_live() {
            ("Not live", theme::slate())
        } else if snapshot.blanked {
            ("Live · Blank", theme::gold_light())
        } else if snapshot.slide_cleared {
            ("Live · Cleared", theme::gold_light())
        } else {
            ("Live", theme::warm_gold())
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .py_2()
            .bg(theme::deep_navy())
            .border_b_1()
            .border_color(theme::midnight_navy())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(img(self.logo.clone()).size(px(28.0)))
                    .child(
                        div()
                            .text_size(px(20.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Lucerna"),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::mist())
                            .child("PRESENTER"),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(color)
                    .text_color(color)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(state),
            )
    }

    fn slides(&self, cx: &Context<Self>) -> Stateful<Div> {
        let snapshot = self.live.read(cx).snapshot();
        let mut list = div()
            .id("slides")
            .flex_1()
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .overflow_y_scroll();
        let Some(presentation) = snapshot.presentation.clone() else {
            return list.child("No presentation loaded");
        };
        list = list.child(
            div()
                .text_size(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(presentation.name.clone()),
        );
        let thumb = size(px(THUMB_WIDTH), px(THUMB_WIDTH / slide::ASPECT));
        for (item_index, item) in presentation.items.iter().enumerate() {
            let mut row = div().flex().flex_wrap().gap_3();
            for (slide_index, s) in item.slides.iter().enumerate() {
                let cursor = Cursor::new(item_index, slide_index);
                let is_live = snapshot.is_live() && snapshot.cursor == Some(cursor);
                let live = self.live.clone();
                row = row.child(
                    div()
                        .id(ElementId::Name(
                            format!("slide-{item_index}-{slide_index}").into(),
                        ))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_1()
                        .rounded_md()
                        .border_2()
                        .border_color(if is_live {
                            theme::warm_gold()
                        } else {
                            theme::deep_navy()
                        })
                        .hover(|style| style.border_color(theme::slate()))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            live.update(cx, |live, cx| live.show(cursor, cx));
                        })
                        .child(slide::canvas(&s.elements, thumb))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(if is_live {
                                    theme::warm_gold()
                                } else {
                                    theme::mist()
                                })
                                .child(format!("{}", slide_index + 1)),
                        ),
                );
            }
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::mist())
                            .child(item.name.clone()),
                    )
                    .child(row),
            );
        }
        list
    }

    fn preview(&self, cx: &Context<Self>) -> Div {
        let snapshot = self.live.read(cx).snapshot();
        let view = AudienceView::from_snapshot(&snapshot);
        let canvas = size(
            px(SIDE_WIDTH - 32.0),
            px((SIDE_WIDTH - 32.0) / slide::ASPECT),
        );
        let elements: &[Element] = if view.blanked { &[] } else { &view.elements };
        section("Audience sees").child(slide::canvas(elements, canvas))
    }

    fn controls(&self, cx: &Context<Self>) -> Div {
        let snapshot = self.live.read(cx).snapshot();
        let error = self.live.read(cx).last_error().map(str::to_string);
        let live = &self.live;
        let go_label = if snapshot.is_live() {
            "End show"
        } else {
            "Go live"
        };
        let mut col = section("Controls").child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(action_button("go", go_label, !snapshot.is_live(), {
                    let live = live.clone();
                    move |cx| live.update(cx, |l, cx| l.toggle_live(cx))
                }))
                .child(action_button("prev", "◀ Previous", false, {
                    let live = live.clone();
                    move |cx| live.update(cx, |l, cx| l.apply(lucerna_core::Command::Previous, cx))
                }))
                .child(action_button("next", "Next ▶", false, {
                    let live = live.clone();
                    move |cx| live.update(cx, |l, cx| l.apply(lucerna_core::Command::Next, cx))
                }))
                .child(action_button("clear", "Clear", snapshot.slide_cleared, {
                    let live = live.clone();
                    move |cx| {
                        live.update(cx, |l, cx| l.apply(lucerna_core::Command::ClearSlide, cx))
                    }
                }))
                .child(action_button("blank", "Blank", snapshot.blanked, {
                    let live = live.clone();
                    move |cx| live.update(cx, |l, cx| l.toggle_blank(cx))
                })),
        );
        col = col.child(
            div()
                .text_size(px(12.0))
                .text_color(theme::slate())
                .child("Keys: Enter go live · → / Space next · ← previous · C clear · B blank"),
        );
        if let Some(error) = error {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::gold_light())
                    .child(error),
            );
        }
        col
    }

    fn output_setup(&self, cx: &Context<Self>) -> Div {
        let outputs = self.outputs.read(cx);
        let mut col = section("Outputs");
        for role in Role::ALL {
            let target = outputs.target(role).map(str::to_string);
            let status = outputs.status(role).clone();
            let (status_text, status_color) = match status {
                Status::Off => ("Off", theme::slate()),
                Status::Opening => ("Opening…", theme::mist()),
                Status::Live(_) => ("Showing", theme::warm_gold()),
                Status::Lost => ("Display lost", theme::gold_light()),
            };
            let mut choices = div().flex().flex_wrap().gap_1();
            for display in outputs.displays() {
                let selected = target.as_deref() == Some(display.key.as_str());
                let key = display.key.clone();
                let handle = self.outputs.clone();
                choices = choices.child(choice_button(
                    ElementId::Name(format!("{}-{}", role.label(), display.key).into()),
                    display.name.clone(),
                    selected,
                    move |cx| handle.update(cx, |o, cx| o.set_target(role, key.clone(), cx)),
                ));
            }
            let handle = self.outputs.clone();
            let is_on = !matches!(outputs.status(role), Status::Off);
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .bg(theme::midnight_navy())
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(div().font_weight(FontWeight::MEDIUM).child(role.label()))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(status_color)
                                            .child(status_text),
                                    )
                                    .child(action_button(
                                        SharedString::from(format!("toggle-{}", role.label())),
                                        if is_on { "Turn off" } else { "Turn on" },
                                        false,
                                        move |cx| handle.update(cx, |o, cx| o.toggle(role, cx)),
                                    )),
                            ),
                    )
                    .child(choices),
            );
        }
        col
    }

    fn display_log(&self, cx: &Context<Self>) -> Div {
        let outputs = self.outputs.read(cx);
        let handle = self.outputs.clone();
        let mut col = section("Displays").child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme::slate())
                        .child("Sizes are in scaled pixels"),
                )
                .child(action_button(
                    "copy-log",
                    "Copy list and log",
                    false,
                    move |cx| {
                        let text = handle.read(cx).report();
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                    },
                )),
        );
        for display in outputs.displays() {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::mist())
                    .child(describe(display)),
            );
        }
        col = col.child(
            div()
                .mt_1()
                .text_size(px(11.0))
                .text_color(theme::slate())
                .child("Event log"),
        );
        for line in outputs.log() {
            col = col.child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme::mist())
                    .child(line.clone()),
            );
        }
        col
    }
}

impl Render for OperatorWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::midnight_navy())
            .font_family(theme::FONT)
            .text_size(px(14.0))
            .text_color(theme::soft_white())
            .child(self.header(cx))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .min_h_0()
                    .child(self.slides(cx))
                    .child(
                        div()
                            .id("side")
                            .w(px(SIDE_WIDTH))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .p_4()
                            .bg(theme::deep_navy())
                            .overflow_y_scroll()
                            .child(self.preview(cx))
                            .child(self.controls(cx))
                            .child(self.output_setup(cx))
                            .child(self.display_log(cx)),
                    ),
            )
    }
}

fn section(title: &'static str) -> Div {
    div().flex().flex_col().gap_2().child(
        div()
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme::mist())
            .child(title.to_uppercase()),
    )
}

fn action_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    highlighted: bool,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> AnyElement {
    button(
        ElementId::Name(id.into()),
        label.into(),
        highlighted,
        on_click,
    )
}

fn choice_button(
    id: ElementId,
    label: String,
    selected: bool,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> AnyElement {
    button(id, label.into(), selected, on_click)
}

fn button(
    id: ElementId,
    label: SharedString,
    highlighted: bool,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> AnyElement {
    let (bg, fg, border): (Hsla, Hsla, Hsla) = if highlighted {
        (theme::warm_gold(), theme::ink(), theme::warm_gold())
    } else {
        (theme::deep_navy(), theme::soft_white(), theme::slate())
    };
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(move |style| style.border_color(theme::gold_light()))
        .on_click(move |_, _, cx| on_click(cx))
        .child(label)
        .into_any_element()
}
