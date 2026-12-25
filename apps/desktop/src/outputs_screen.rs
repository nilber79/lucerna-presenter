//! The Outputs screen: the displays this computer has, the outputs and how
//! each is set, saved looks, and access from phones and browsers.

use gpui::{Context, Div, ElementId, FontWeight, Stateful, div, point, prelude::*, px, size};
use lucerna_storage::settings::LookSetting;
use qrcodegen::{QrCode, QrCodeEcc};

use crate::{
    library_screen::{labeled, side},
    operator::OperatorWindow,
    outputs::{OutputInfo, RESOLUTIONS, Status, resolution_label},
    present::tooltip_view,
    slide, theme,
    ui::{Field, Popover, choice, detail, float, icon_button, push_button, switch},
};

/// How long an output can take to fade from slide to slide.
pub(crate) const FADES: [u32; 7] = [0, 200, 300, 500, 800, 1200, 2000];

pub(crate) fn fade_label(ms: u32) -> String {
    match ms {
        0 => "Cut".into(),
        ms => format!("Fade {} s", f64::from(ms) / 1000.0),
    }
}

/// The title of a part of the screen, what it is for, and its buttons.
pub(crate) fn title(name: &'static str, about: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex_none()
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(name),
        )
        .child(crate::present::info(name, about))
        .child(div().flex_1())
}

/// The scrolling middle of a page of the Outputs screen.
pub(crate) fn section_page(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .gap_8()
        .p_6()
        .overflow_y_scroll()
}

/// A row that can be picked, with a border around it.
pub(crate) fn listed_row(id: String, picked: bool) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap_4()
        .px_3()
        .py_2()
        .rounded_lg()
        .border_1()
        .cursor_pointer()
        .border_color(if picked {
            theme::preview_blue()
        } else {
            theme::line()
        })
        .bg(if picked {
            theme::selected()
        } else {
            theme::deep_navy()
        })
        .when(!picked, |d| d.hover(|s| s.border_color(theme::mist())))
}

/// An address with the button for its code beside it.
fn with_code(address: impl IntoElement, button: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(address)
        .child(button)
}

/// `text` as a QR code at most `width` pixels wide, black on white with the
/// margin that readers need.
fn qr_code(text: &str, width: f32) -> Option<Div> {
    let code = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let across = code.size() + 8;
    // Whole pixels, so the edges are sharp.
    let dot = (width / across as f32).floor().max(1.0);
    let squares = gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            for y in 0..code.size() {
                for x in (0..code.size()).filter(|x| code.get_module(*x, y)) {
                    let place = point(px((x + 4) as f32 * dot), px((y + 4) as f32 * dot));
                    let square = gpui::Bounds::new(bounds.origin + place, size(px(dot), px(dot)));
                    window.paint_quad(gpui::fill(square, gpui::black()));
                }
            }
        },
    );
    Some(
        div()
            .size(px(dot * across as f32))
            .rounded_md()
            .overflow_hidden()
            .bg(gpui::white())
            .child(squares.size_full()),
    )
}

impl OperatorWindow {
    fn code_button(&self, remote: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        icon_button(
            format!("code-{remote}"),
            "qr-code",
            "Show a code to scan with a phone",
            self.ui.popover == Some(Popover::Code(remote)),
            true,
        )
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_popover(Popover::Code(remote), cx)))
    }

    /// A large code to scan. The remote's brings the PIN along.
    pub(crate) fn code_popover(&self, remote: bool, cx: &mut Context<Self>) -> Div {
        let addresses = self.remote.read(cx).addresses().unwrap_or_default();
        let pin = self.settings.read(cx).get().remote_pin.clone();
        let width = 380.0;
        let left = (f32::from(self.viewport.width) - width) / 2.0;
        let (title, page, about) = if remote {
            (
                "Phone remote",
                format!("#pin={pin}"),
                "Scan it with a phone on this network. It connects without asking for the PIN, \
                 so show it only to people who may run the show.",
            )
        } else {
            (
                "Stage screen",
                "stage".to_string(),
                "Scan it with a phone or tablet on this network to see the stage screen there.",
            )
        };
        float()
            .top(px(90.0))
            .left(px(left))
            .w(px(width))
            .p_5()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .child(
                div()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .children(
                addresses
                    .first()
                    .and_then(|main| qr_code(&format!("{main}/{page}"), 320.0)),
            )
            .child(detail(about).text_center())
    }

    /// The displays, what Lucerna sends to each, and at the right the
    /// settings of the output picked.
    pub(crate) fn outputs_section(&self, cx: &mut Context<Self>) -> Div {
        let outputs = self.outputs.read(cx).list();
        let picked = outputs
            .iter()
            .find(|o| Some(o.id) == self.ui.picked_id)
            .or(outputs.first());
        let mut rows = div().flex().flex_col().gap_2();
        if outputs.is_empty() {
            rows = rows.child(detail("No outputs. Add one to show slides on a display."));
        }
        for output in &outputs {
            let on = picked.is_some_and(|p| p.id == output.id);
            rows = rows.child(self.output_row(output, on, cx));
        }
        let measuring = self.media.read(cx).overlay();
        div()
            .size_full()
            .flex()
            .child(
                section_page("outputs-main")
                    .child(self.displays_part(&outputs, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                title("Outputs", "What Lucerna sends to each display.").child(
                                    push_button("add-output", Some("plus"), "Add output", false)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.outputs.update(cx, |o, cx| {
                                                o.add(cx);
                                            });
                                            let added =
                                                this.outputs.read(cx).list().last().map(|o| o.id);
                                            this.ui.picked_id = added;
                                            cx.notify();
                                        })),
                                ),
                            )
                            .child(rows),
                    )
                    .children(measuring.then(|| self.display_log(cx))),
            )
            .children(picked.map(|output| self.output_side(output, cx)))
    }

    /// The saved looks.
    pub(crate) fn saved_looks_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .size_full()
            .flex()
            .child(section_page("looks-main").child(self.looks_part(cx)))
    }

    /// Phones and browsers that connect.
    pub(crate) fn browsers_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .size_full()
            .flex()
            .child(section_page("browsers-main").child(self.browser_access(cx)))
    }

    /// Every display, drawn to scale, with a name the operator can change.
    fn displays_part(&self, outputs: &[OutputInfo], cx: &mut Context<Self>) -> Div {
        let displays = self.outputs.read(cx).displays().to_vec();
        let widest = displays
            .iter()
            .map(|d| d.pixels.0)
            .max()
            .unwrap_or(1)
            .max(1) as f32;
        let mut row = div().flex().flex_wrap().items_end().gap_6();
        for display in displays {
            let (w, h) = (
                display.pixels.0.max(1) as f32,
                display.pixels.1.max(1) as f32,
            );
            // To scale, but never too small to read.
            let width = (200.0 * w / widest).max(130.0);
            let area = size(px(width), px(width * h / w));
            let showing = outputs.iter().find(|o| {
                o.target.as_deref() == Some(display.key.as_str()) && o.status != Status::Off
            });
            let given = self
                .settings
                .read(cx)
                .get()
                .displays
                .iter()
                .any(|d| d.key == display.key);
            let system = if cfg!(windows) {
                format!("Windows display {}", display.number)
            } else {
                format!("Display {}", display.number)
            };
            let scale = w / f32::from(display.bounds.size.width).max(1.0);
            let mut about = format!("{} \u{00d7} {}", display.pixels.0, display.pixels.1);
            if (scale - 1.0).abs() > 0.01 {
                about.push_str(&format!(", scaled {:.0}%", scale * 100.0));
            }
            let picture = match showing {
                Some(output) => self.output_canvas(Some(output), area, cx),
                None => div()
                    .w(area.width)
                    .h(area.height)
                    .bg(theme::raised())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(28.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(display.number.to_string()),
            };
            row = row.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .rounded_md()
                            .overflow_hidden()
                            .border_2()
                            .border_color(if showing.is_some() {
                                theme::warm_gold()
                            } else {
                                theme::line_strong()
                            })
                            .child(picture),
                    )
                    .child(
                        div()
                            .pt_1()
                            .max_w(px(210.0))
                            .flex()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.field(
                                Field::DisplayName(display.key.clone()),
                                &display.name,
                                "Name this display",
                                cx,
                            )),
                    )
                    .child(detail(match showing {
                        Some(output) => format!("{system}, showing {}", output.name),
                        None if display.primary && !given => {
                            format!("{system}, where this window usually is")
                        }
                        None => system,
                    }))
                    .child(detail(about)),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                title(
                    "Displays",
                    "The screens your computer sees. Click a name to change it; Lucerna remembers \
                     it.",
                )
                .child(
                    push_button("show-numbers", None, "Show numbers on screens", false).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.outputs.update(cx, |o, cx| o.show_numbers(cx));
                        }),
                    ),
                ),
            )
            .child(row)
    }

    /// An output in the list, with the settings that tell it from others.
    fn output_row(
        &self,
        output: &OutputInfo,
        picked: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = output.id;
        let displays = self.outputs.read(cx).displays();
        let place = match &output.target {
            None => ", no display yet".to_string(),
            Some(key) => displays
                .iter()
                .find(|d| &d.key == key)
                .map_or(", its display isn\u{2019}t connected".into(), |d| {
                    format!(" on {}", d.name)
                }),
        };
        let layout = crate::layouts::find(&output.layout, cx).name;
        let area = size(px(96.0), px(96.0 / slide::ASPECT));
        listed_row(format!("output-{id}"), picked)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ui.picked_id = Some(id);
                cx.notify();
            }))
            .child(self.output_canvas(Some(output), area, cx).flex_none())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(output.name.clone()),
                    )
                    .child(detail(format!("{layout}{place}")).truncate()),
            )
            .child(self.output_switch(output, cx))
    }

    /// The settings of an output.
    fn output_side(&self, output: &OutputInfo, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = output.id;
        let displays = self.outputs.read(cx).displays().to_vec();
        let display = displays
            .iter()
            .find(|d| output.target.as_deref() == Some(d.key.as_str()));
        // What the size setting means on this display, in words.
        let about = match (display, output.resolution) {
            (None, _) if output.target.is_some() => "Its display isn\u{2019}t connected".into(),
            (None, _) => "No display yet".to_string(),
            (Some(d), None) => format!("{} \u{00d7} {}", d.pixels.0, d.pixels.1),
            (Some(d), Some((w, h))) => {
                let fit = (d.pixels.0 as f32 / w as f32).min(d.pixels.1 as f32 / h as f32);
                let (fw, fh) = (
                    (w as f32 * fit).round() as u32,
                    (h as f32 * fit).round() as u32,
                );
                if fw.abs_diff(d.pixels.0) < 2 && fh.abs_diff(d.pixels.1) < 2 {
                    format!("Fills a {} \u{00d7} {} screen", d.pixels.0, d.pixels.1)
                } else {
                    format!(
                        "Uses {fw} \u{00d7} {fh} of a {} \u{00d7} {} screen, black around it",
                        d.pixels.0, d.pixels.1
                    )
                }
            }
        };
        let screens = displays
            .iter()
            .map(|d| {
                let key = d.key.clone();
                choice(
                    format!("{} ({})", d.name, d.number),
                    move |this: &mut Self, _, cx| {
                        let key = key.clone();
                        this.outputs.update(cx, |o, cx| o.set_target(id, key, cx));
                    },
                )
            })
            .collect();
        let layouts = crate::layouts::all(cx);
        let layout_name = layouts
            .iter()
            .find(|l| l.id == output.layout)
            .map_or("Slides".to_string(), |l| l.name.clone());
        let mut layouts: Vec<_> = layouts
            .into_iter()
            .map(|l| {
                choice(l.name, move |this: &mut Self, _, cx| {
                    this.outputs.update(cx, |o, cx| o.set_layout(id, &l.id, cx));
                })
            })
            .collect();
        layouts.push(choice("Edit layouts\u{2026}", |this: &mut Self, _, cx| {
            this.go_to(crate::library_screen::Section::Layouts, cx)
        }));
        let sizes = RESOLUTIONS
            .into_iter()
            .map(|r| {
                choice(resolution_label(r), move |this: &mut Self, _, cx| {
                    this.outputs.update(cx, |o, cx| o.set_resolution(id, r, cx));
                })
            })
            .collect();
        let fades = FADES
            .into_iter()
            .map(|ms| {
                choice(fade_label(ms), move |this: &mut Self, _, cx| {
                    this.outputs.update(cx, |o, cx| o.set_fade(id, ms, cx));
                })
            })
            .collect();
        side("output-side", 340.0)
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
                            .child(self.field(Field::OutputName(id), &output.name, "Name", cx)),
                    )
                    .child(self.delete_button(
                        format!("output-remove-{id}"),
                        "Remove this output",
                        cx,
                        move |this, cx| this.outputs.update(cx, |o, cx| o.remove(id, cx)),
                    )),
            )
            .child(labeled(
                "On display",
                self.dropdown(
                    format!("output-display-{id}"),
                    display.map_or("Choose a display".into(), |d| d.name.clone()),
                    172.0,
                    screens,
                    cx,
                ),
            ))
            .child(labeled(
                "Layout",
                self.dropdown(
                    format!("output-layout-{id}"),
                    layout_name,
                    172.0,
                    layouts,
                    cx,
                ),
            ))
            .child(labeled(
                "Drawn at",
                self.dropdown(
                    format!("output-size-{id}"),
                    resolution_label(output.resolution),
                    172.0,
                    sizes,
                    cx,
                ),
            ))
            .child(labeled(
                "Between slides",
                self.dropdown(
                    format!("output-fade-{id}"),
                    fade_label(output.fade_ms),
                    172.0,
                    fades,
                    cx,
                ),
            ))
            .child(detail(about))
    }

    /// Looks: every output's layout, and whether it is on, under one name.
    fn looks_part(&self, cx: &mut Context<Self>) -> Div {
        let looks = self.settings.read(cx).get().looks.clone();
        let outputs = self.outputs.read(cx).list();
        let mut col = div().flex().flex_col().gap_3().child(
            title(
                "Looks",
                "A look keeps how every output is set: on or off, its display, what it shows, its \
                 size and its fade. Set the outputs, then save them as a look. Use puts them \
                 all back that way; an action can do it too.",
            )
            .child(
                push_button("add-look", Some("plus"), "Save how it is now", false).on_click(
                    cx.listener(|this, _, _, cx| {
                        let outputs = this.outputs.read(cx).current_look();
                        this.settings.update(cx, |s, cx| {
                            s.update(
                                |s| {
                                    let id = s.looks.iter().map(|l| l.id).max().unwrap_or(0) + 1;
                                    s.looks.push(LookSetting {
                                        id,
                                        name: format!("Look {id}"),
                                        outputs,
                                    });
                                },
                                cx,
                            )
                        });
                    }),
                ),
            ),
        );
        let displays = self.outputs.read(cx).displays().to_vec();
        for look in looks {
            let id = look.id;
            // Each output on a line of its own, with everything the look
            // sets.
            let mut sets = div().flex_1().min_w_0().flex().flex_col().gap_1();
            for o in &look.outputs {
                let Some(name) = outputs.iter().find(|x| x.id == o.id).map(|x| &x.name) else {
                    continue;
                };
                let mut words = vec![if o.on { "on" } else { "off" }.to_string()];
                if let Some(key) = &o.display {
                    words.push(
                        displays
                            .iter()
                            .find(|d| &d.key == key)
                            .map_or("a display that isn\u{2019}t connected".into(), |d| {
                                d.name.clone()
                            }),
                    );
                }
                words.push(crate::layouts::find(&o.layout, cx).name);
                if let Some(fade) = o.fade_ms {
                    words.push(resolution_label(o.resolution.map(|[w, h]| (w, h))));
                    words.push(fade_label(fade));
                }
                sets = sets.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_size(px(12.0))
                        .child(
                            div()
                                .w(px(110.0))
                                .flex_none()
                                .truncate()
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(theme::mist())
                                .child(words.join(" \u{00b7} ")),
                        ),
                );
            }
            let on = self.outputs.read(cx).is_look(&look);
            let use_it = look.clone();
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .px_4()
                    .py_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(if on {
                        theme::warm_gold()
                    } else {
                        theme::line()
                    })
                    .bg(theme::deep_navy())
                    .child(
                        div()
                            .w(px(190.0))
                            .flex_none()
                            .flex()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.field(Field::LookName(id), &look.name, "Name", cx)),
                    )
                    .child(sets)
                    .child(
                        push_button(format!("look-keep-{id}"), None, "Update", false)
                            .tooltip(|_, cx| {
                                tooltip_view("Make it how the outputs are now".into(), cx)
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let outputs = this.outputs.read(cx).current_look();
                                this.settings.update(cx, |s, cx| {
                                    s.update(
                                        |s| {
                                            if let Some(l) = s.looks.iter_mut().find(|l| l.id == id)
                                            {
                                                l.outputs = outputs;
                                            }
                                        },
                                        cx,
                                    )
                                });
                            })),
                    )
                    .child(
                        push_button(
                            format!("look-use-{id}"),
                            None,
                            if on { "In use" } else { "Use" },
                            !on,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.outputs.update(cx, |o, cx| o.use_look(&use_it, cx));
                        })),
                    )
                    .child(self.delete_button(
                        format!("look-delete-{id}"),
                        "Delete this look",
                        cx,
                        move |this, cx| {
                            this.settings.update(cx, |s, cx| {
                                s.update(|s| s.looks.retain(|l| l.id != id), cx)
                            })
                        },
                    )),
            );
        }
        col
    }

    /// Browser access: on or off, the addresses to open, and the PIN.
    fn browser_access(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get().clone();
        let remote = self.remote.read(cx);
        let on = settings.remote_enabled;
        let mut col = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(title(
                "Phones and browsers",
                "Run the show from a phone, Stream Deck or Companion, or show a stage screen in any \
                 browser on the same network.",
            ))
            .child(
                switch("remote-toggle", "Let them connect", on).on_click(cx.listener(
                    move |this, _, _, cx| {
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
                    },
                )),
            );
        if let Some(error) = remote.error() {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::alert())
                    .child(error.to_string()),
            );
        }
        let ports = remote.ports();
        if let Some(addresses) = remote.addresses() {
            let main = addresses[0].clone();
            let address = |a: String| {
                let copy = a.clone();
                div()
                    .id(ElementId::Name(format!("copy-{a}").into()))
                    .cursor_pointer()
                    .hover(|s| s.text_color(theme::soft_gold()))
                    .tooltip(|_, cx| tooltip_view("Click to copy".into(), cx))
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()))
                    })
                    .child(a)
            };
            col = col
                .child(labeled(
                    "Phone remote",
                    with_code(address(main.clone()), self.code_button(true, cx)),
                ))
                .child(labeled(
                    "Stage screen",
                    with_code(
                        address(format!("{main}/stage")),
                        self.code_button(false, cx),
                    ),
                ))
                .child(labeled("For programs", address(format!("{main}/api"))))
                .children(ports.0.map(|port| {
                    let host = main.rsplit_once(':').map_or(main.as_str(), |(h, _)| h);
                    labeled(
                        "WebSocket",
                        address(format!("{}:{port}", host.replacen("http", "ws", 1))),
                    )
                }))
                .child(labeled(
                    "PIN",
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(18.0))
                                .text_color(theme::warm_gold())
                                .child(settings.remote_pin.clone()),
                        )
                        .child(
                            push_button("remote-new-pin", None, "New PIN", false)
                                .tooltip(|_, cx| {
                                    tooltip_view(
                                        "Phones that knew the old one will ask for the new one."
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
                ));
            let osc = settings.osc_enabled;
            col =
                col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(switch("remote-osc", "Take OSC messages", osc).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.settings.update(cx, |s, cx| {
                                    s.update(|s| s.osc_enabled = !s.osc_enabled, cx)
                                });
                            }),
                        ))
                        .child(crate::present::info(
                            "osc-info",
                            "For lighting desks, Companion and show control. OSC has no PIN: \
                             anyone on this network can send it.",
                        ))
                        .children(
                            ports
                                .1
                                .map(|port| crate::ui::detail(format!("UDP port {port}"))),
                        ),
                );
        }
        col
    }
}
