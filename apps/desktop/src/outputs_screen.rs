//! The Outputs screen: the operator's outputs as cards (name, layout,
//! resolution, which display, on or off, and a small picture of it), and
//! the displays this computer has.

use gpui::{Context, Div, ElementId, Focusable, FontWeight, Stateful, div, prelude::*, px, size};

use crate::{
    operator::OperatorWindow,
    outputs::{OutputInfo, RESOLUTIONS, Status, resolution_label},
    present::{caption_info, tooltip_view},
    slide,
    text_edit::EditorEvent,
    theme,
};

const CARD_WIDTH: f32 = 340.0;

impl OperatorWindow {
    /// The Outputs screen.
    pub(crate) fn outputs_screen(&mut self, cx: &mut Context<Self>) -> Div {
        let outputs = self.outputs.read(cx).list();
        let mut cards = div().flex().flex_wrap().gap_4();
        for output in &outputs {
            cards = cards.child(self.output_card(output, cx));
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(
                div()
                    .id("outputs-main")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_5()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(caption_info(
                                "Outputs",
                                "outputs-info",
                                "An output is a screen you send to, such as \"FOH TVs\" or \
                                 \"Stage monitor\". Give it a name, pick its layout (what \
                                 it shows) and its display. It stays off until you turn it on \
                                 here or with its button at the top.\n\nResolution sets the \
                                 shape it draws at: 1080p on a 4K display fills the display \
                                 at 16:9.",
                            ))
                            .child(add_button(cx)),
                    )
                    .child(cards),
            )
            .child(
                div()
                    .id("outputs-displays")
                    .w(px(360.0))
                    .flex_none()
                    .p_4()
                    .border_l_1()
                    .border_color(theme::line())
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_6()
                    .child(self.browser_access(cx))
                    .child(self.display_log(cx)),
            )
    }

    fn output_card(&self, output: &OutputInfo, cx: &mut Context<Self>) -> Div {
        let id = output.id;
        let outputs = self.outputs.read(cx);
        let displays = outputs.displays().to_vec();
        let (status, status_color) = match output.status {
            Status::Off => ("Off", theme::slate()),
            Status::Opening => ("Opening\u{2026}", theme::mist()),
            Status::Live(_) => ("On", theme::warm_gold()),
            Status::Lost => ("Display lost", theme::gold_light()),
        };
        let is_on = !matches!(output.status, Status::Off);
        let renaming = self.renaming_output == Some(id);
        let width = CARD_WIDTH - 24.0;
        let area = size(px(width), px(width / slide::ASPECT));

        let name: gpui::AnyElement = if renaming {
            div()
                .flex_1()
                .child(self.output_name_editor.clone())
                .into_any_element()
        } else {
            let name = output.name.clone();
            div()
                .id(ElementId::Name(format!("output-name-{id}").into()))
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(16.0))
                .cursor_pointer()
                .tooltip(|_, cx| tooltip_view("Click to rename this output".into(), cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.renaming_output = Some(id);
                    let name = name.clone();
                    this.output_name_editor
                        .update(cx, |e, cx| e.set_text(&name, cx));
                    let handle = this.output_name_editor.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                    cx.notify();
                }))
                .child(output.name.clone())
                .into_any_element()
        };

        let mut layouts = div().flex().flex_wrap().gap_1();
        for layout in crate::layouts::all(cx) {
            let on = output.layout == layout.id;
            let purpose = layout.purpose.to_string();
            layouts = layouts.child(
                choice(
                    ElementId::Name(format!("output-layout-{id}-{}", layout.id).into()),
                    layout.name.to_string(),
                    on,
                )
                .tooltip(move |_, cx| tooltip_view(purpose.clone(), cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.outputs
                        .update(cx, |o, cx| o.set_layout(id, &layout.id, cx));
                })),
            );
        }
        let mut sizes = div().flex().flex_wrap().gap_1();
        for (index, resolution) in RESOLUTIONS.into_iter().enumerate() {
            let on = output.resolution == resolution;
            sizes = sizes.child(
                choice(
                    ElementId::Name(format!("output-size-{id}-{index}").into()),
                    resolution_label(resolution),
                    on,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.outputs
                        .update(cx, |o, cx| o.set_resolution(id, resolution, cx));
                })),
            );
        }
        let mut screens = div().flex().flex_wrap().gap_1();
        for display in displays {
            let on = output.target.as_deref() == Some(display.key.as_str());
            let key = display.key.clone();
            screens = screens.child(
                choice(
                    ElementId::Name(format!("output-display-{id}-{}", display.key).into()),
                    display.name.clone(),
                    on,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let key = key.clone();
                    this.outputs.update(cx, |o, cx| o.set_target(id, key, cx));
                })),
            );
        }
        if output.target.is_none() {
            screens = screens.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::gold_light())
                    .child("Choose a display"),
            );
        }

        div()
            .w(px(CARD_WIDTH))
            .flex()
            .flex_col()
            .gap_3()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(if is_on {
                theme::warm_gold()
            } else {
                theme::line()
            })
            .bg(theme::deep_navy())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(name)
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(status_color)
                            .child(status),
                    )
                    .child(
                        div()
                            .id(ElementId::Name(format!("output-toggle-{id}").into()))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .border_1()
                            .border_color(theme::line_strong())
                            .bg(theme::raised())
                            .text_size(px(12.0))
                            .cursor_pointer()
                            .hover(|s| s.border_color(theme::mist()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.outputs.update(cx, |o, cx| o.toggle(id, cx));
                            }))
                            .child(if is_on { "Turn off" } else { "Turn on" }),
                    )
                    .child(
                        div()
                            .id(ElementId::Name(format!("output-remove-{id}").into()))
                            .px_1()
                            .text_color(theme::slate())
                            .cursor_pointer()
                            .hover(|s| s.text_color(theme::soft_white()))
                            .tooltip(|_, cx| {
                                tooltip_view(
                                    "Remove this output. Its window closes; nothing else \
                                     changes."
                                        .into(),
                                    cx,
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.outputs.update(cx, |o, cx| o.remove(id, cx));
                            }))
                            .child("\u{00d7}"),
                    ),
            )
            .child(
                div()
                    .p(px(2.0))
                    .rounded_md()
                    .bg(theme::line())
                    .child(self.output_canvas(Some(output), area, cx)),
            )
            .child(row("Layout", layouts))
            .child(row("Display", screens))
            .child(row("Size", sizes))
    }

    /// Browser access: on or off, the addresses to open, and the PIN.
    fn browser_access(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get().clone();
        let remote = self.remote.read(cx);
        let on = settings.remote_enabled;
        let mut col = div().flex().flex_col().gap_2().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(caption_info(
                    "Browser access",
                    "browser-info",
                    "Run the show from a phone or tablet, show a stage screen in any \
                     browser, or control Lucerna from other programs (the API). Devices \
                     must be on the same network. Changing the show needs the PIN; \
                     looking doesn't.",
                ))
                .child(
                    choice(
                        "remote-toggle".into(),
                        if on { "On" } else { "Off" }.into(),
                        on,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings.update(cx, |s, cx| {
                            s.update(
                                |s| {
                                    s.remote_enabled = !s.remote_enabled;
                                    if s.remote_pin.is_empty() {
                                        s.remote_pin = crate::remote::new_pin();
                                    }
                                },
                                cx,
                            )
                        });
                    })),
                ),
        );
        if let Some(error) = remote.error() {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::gold_light())
                    .child(error.to_string()),
            );
        }
        if let Some(addresses) = remote.addresses() {
            let main = addresses[0].clone();
            col = col
                .child(link_row("Remote", main.clone()))
                .child(link_row("Stage", format!("{main}/stage")))
                .child(link_row("API", format!("{main}/api")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(56.0))
                                .text_size(px(12.0))
                                .text_color(theme::mist())
                                .child("PIN"),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(18.0))
                                .text_color(theme::warm_gold())
                                .child(settings.remote_pin.clone()),
                        )
                        .child(
                            choice("remote-new-pin".into(), "New PIN".into(), false)
                                .tooltip(|_, cx| {
                                    tooltip_view(
                                        "Make a new PIN. Phones that knew the old one will \
                                         ask for the new one."
                                            .into(),
                                        cx,
                                    )
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.update(cx, |s, cx| {
                                        s.update(|s| s.remote_pin = crate::remote::new_pin(), cx)
                                    });
                                })),
                        ),
                );
        }
        col
    }

    pub(crate) fn output_name_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        let Some(id) = self.renaming_output else {
            return;
        };
        match event {
            EditorEvent::Changed => {
                let name = self.output_name_editor.read(cx).text().to_string();
                self.outputs.update(cx, |o, cx| o.rename(id, &name, cx));
            }
            EditorEvent::Done | EditorEvent::Left => self.renaming_output = None,
            EditorEvent::Entered => {}
        }
        cx.notify();
    }
}

fn row(label: &'static str, content: Div) -> Div {
    div()
        .flex()
        .gap_3()
        .child(
            div()
                .w(px(56.0))
                .flex_none()
                .pt_1()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .child(label),
        )
        .child(div().flex_1().min_w_0().child(content))
}

fn choice(id: ElementId, label: String, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .text_size(px(12.0))
        .cursor_pointer()
        .when(on, |d| {
            d.bg(theme::soft_white())
                .border_color(theme::soft_white())
                .text_color(theme::midnight_navy())
        })
        .when(!on, |d| {
            d.border_color(theme::line_strong())
                .text_color(theme::mist())
                .hover(|s| s.border_color(theme::mist()))
        })
        .child(label)
}

fn add_button(cx: &mut Context<OperatorWindow>) -> Stateful<Div> {
    div()
        .id("add-output")
        .px_3()
        .py(px(6.0))
        .rounded_md()
        .bg(theme::raised())
        .border_1()
        .border_color(theme::line_strong())
        .text_size(px(12.0))
        .cursor_pointer()
        .hover(|s| s.border_color(theme::mist()))
        .tooltip(|_, cx| {
            tooltip_view(
                "Add an output. It starts off, with no display, until you choose one.".into(),
                cx,
            )
        })
        .on_click(cx.listener(|this, _, _, cx| {
            this.outputs.update(cx, |o, cx| {
                o.add(cx);
            });
        }))
        .child("+ Output")
}

/// A labelled address the operator can read out or type on a phone.
fn link_row(label: &'static str, address: String) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .w(px(56.0))
                .flex_none()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .child(label),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(13.0))
                .text_color(theme::soft_white())
                .child(address),
        )
}
