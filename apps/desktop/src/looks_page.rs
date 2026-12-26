//! Looks: how every output is set, under one name. The list is in the
//! middle; the picked one is changed at the right, and the outputs follow
//! only when it is used.

use gpui::{Context, Div, FontWeight, Stateful, div, prelude::*, px};
use lucerna_storage::settings::{LookOutput, LookSetting};

use crate::{
    library_screen::{Section, labeled, side},
    operator::OperatorWindow,
    outputs::{OutputInfo, RESOLUTIONS, resolution_label},
    outputs_screen::{FADES, fade_label, listed_row, section_page, title},
    present::tooltip_view,
    theme,
    ui::{Field, choice, detail, push_button},
};

/// Width of the drop-down lists at the right.
const WIDTH: f32 = 172.0;

/// What a look does with an output, as it keeps it.
fn kept(output: &OutputInfo, on: bool) -> LookOutput {
    LookOutput {
        id: output.id,
        on,
        layout: output.layout.clone(),
        display: output.target.clone(),
        resolution: output.resolution.map(|(w, h)| [w, h]),
        fade_ms: Some(output.fade_ms),
    }
}

impl OperatorWindow {
    /// The saved looks, and at the right what the picked one sets.
    pub(crate) fn saved_looks_section(&self, cx: &mut Context<Self>) -> Div {
        let looks = self.settings.read(cx).get().looks.clone();
        let picked = looks
            .iter()
            .find(|l| Some(l.id) == self.ui.picked_id)
            .or(looks.first());
        let mut rows = div().flex().flex_col().gap_2();
        if looks.is_empty() {
            rows = rows.child(detail(
                "No looks yet. New look keeps how the outputs are set now.",
            ));
        }
        for look in &looks {
            let on = picked.is_some_and(|p| p.id == look.id);
            rows = rows.child(self.look_row(look, on, cx));
        }
        let head = title(
            "Looks",
            "A look keeps how every output is set: on or off, its display, its layout, its size \
             and its fade. Change it at the right; the outputs only change when you use it. An \
             action can use it too.",
        )
        .child(
            push_button("add-look", Some("plus"), "New look", false)
                .tooltip(|_, cx| {
                    tooltip_view("It starts with how the outputs are set now".into(), cx)
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    let outputs = this.outputs.read(cx).current_look();
                    let mut id = 1;
                    this.settings.update(cx, |s, cx| {
                        s.update(
                            |s| {
                                id += s.looks.iter().map(|l| l.id).max().unwrap_or(0);
                                s.looks.push(LookSetting {
                                    id,
                                    name: format!("Look {id}"),
                                    outputs,
                                });
                            },
                            cx,
                        )
                    });
                    this.ui.picked_id = Some(id);
                })),
        );
        div()
            .size_full()
            .flex()
            .child(
                section_page("looks-main")
                    .child(div().flex().flex_col().gap_3().child(head).child(rows)),
            )
            .children(picked.map(|look| self.look_side(look, cx)))
    }

    /// A look in the list: its name and what it does in a few words.
    fn look_row(&self, look: &LookSetting, picked: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = look.id;
        let outputs = self.outputs.read(cx);
        let words: Vec<String> = outputs
            .list()
            .iter()
            .filter_map(|o| {
                let set = look.outputs.iter().find(|s| s.id == o.id)?;
                Some(if set.on {
                    format!("{}: {}", o.name, crate::layouts::find(&set.layout, cx).name)
                } else {
                    format!("{} off", o.name)
                })
            })
            .collect();
        let on = outputs.is_look(look);
        let use_it = look.clone();
        listed_row(format!("look-{id}"), picked)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ui.picked_id = Some(id);
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(look.name.clone()),
                    )
                    .child(detail(words.join(" \u{00b7} ")).truncate()),
            )
            .child(
                push_button(
                    format!("look-use-{id}"),
                    None,
                    if on { "In use" } else { "Use" },
                    !on,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.outputs.update(cx, |o, cx| o.use_look(&use_it, cx));
                })),
            )
    }

    fn change_look(
        &mut self,
        id: u32,
        change: impl FnOnce(&mut LookSetting),
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if let Some(look) = s.looks.iter_mut().find(|l| l.id == id) {
                        change(look);
                    }
                },
                cx,
            )
        });
        cx.notify();
    }

    /// Changes what a look does with an output. What it didn't keep yet
    /// starts as the output is now.
    fn change_look_output(
        &mut self,
        id: u32,
        output: &OutputInfo,
        change: impl FnOnce(&mut LookOutput),
        cx: &mut Context<Self>,
    ) {
        self.change_look(
            id,
            |look| {
                let at = look.outputs.iter().position(|o| o.id == output.id);
                let at = at.unwrap_or_else(|| {
                    look.outputs.push(kept(output, true));
                    look.outputs.len() - 1
                });
                let set = &mut look.outputs[at];
                if set.fade_ms.is_none() {
                    // From before looks kept these.
                    *set = LookOutput {
                        layout: set.layout.clone(),
                        ..kept(output, set.on)
                    };
                }
                change(set);
            },
            cx,
        );
    }

    /// What the picked look does with every output.
    fn look_side(&self, look: &LookSetting, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = look.id;
        let outputs = self.outputs.read(cx).list();
        let mut column = side("look-side", 340.0)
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
                            .child(self.field(Field::LookName(id), &look.name, "Name", cx)),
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
            )
            .child(
                div().flex().child(
                    push_button(
                        format!("look-keep-{id}"),
                        Some("refresh-cw"),
                        "Take over how it is now",
                        false,
                    )
                    .tooltip(|_, cx| {
                        tooltip_view("Sets this look to how the outputs are set now".into(), cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let outputs = this.outputs.read(cx).current_look();
                        this.change_look(id, |l| l.outputs = outputs, cx);
                    })),
                ),
            );
        for output in &outputs {
            let set = look.outputs.iter().find(|o| o.id == output.id);
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .pt_4()
                    .border_t_1()
                    .border_color(theme::line())
                    .child(self.look_output(id, output, set, cx)),
            );
        }
        column
    }

    /// What a look does with one output.
    fn look_output(
        &self,
        id: u32,
        output: &OutputInfo,
        set: Option<&LookOutput>,
        cx: &mut Context<Self>,
    ) -> Div {
        let key = format!("{id}-{}", output.id);
        // A choice that sets something of it.
        let sets = |label: String, change: Box<dyn Fn(&mut LookOutput)>| {
            let output = output.clone();
            choice(label, move |this: &mut Self, _, cx| {
                this.change_look_output(id, &output, &change, cx)
            })
        };
        let state = match set {
            None => "Leave as it is",
            Some(o) if o.on => "On",
            Some(_) => "Off",
        };
        let gone = output.id;
        let states = vec![
            sets("On".into(), Box::new(|o| o.on = true)),
            sets("Off".into(), Box::new(|o| o.on = false)),
            choice("Leave as it is", move |this: &mut Self, _, cx| {
                this.change_look(id, |l| l.outputs.retain(|o| o.id != gone), cx)
            }),
        ];
        let block = div().flex().flex_col().gap_3().child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(output.name.clone()),
                )
                .child(self.dropdown(format!("look-on-{key}"), state, WIDTH, states, cx)),
        );
        // Also while it's off: turning the output on later uses these.
        let Some(set) = set else {
            return block;
        };
        let displays = self.outputs.read(cx).displays().to_vec();
        let old = set.fade_ms.is_none();
        let wanted = if old { &output.target } else { &set.display };
        let display = match wanted {
            None => "Choose a display".to_string(),
            Some(key) => displays
                .iter()
                .find(|d| &d.key == key)
                .map_or("Not connected".into(), |d| d.name.clone()),
        };
        let screens = displays
            .iter()
            .map(|d| {
                let key = d.key.clone();
                sets(
                    format!("{} ({})", d.name, d.number),
                    Box::new(move |o| o.display = Some(key.clone())),
                )
            })
            .collect();
        let mut layouts: Vec<_> = crate::layouts::all(cx)
            .into_iter()
            .map(|l| sets(l.name, Box::new(move |o| o.layout = l.id.clone())))
            .collect();
        layouts.push(choice("Edit layouts\u{2026}", |this: &mut Self, _, cx| {
            this.go_to(Section::Layouts, cx)
        }));
        let resolution = if old {
            output.resolution
        } else {
            set.resolution.map(|[w, h]| (w, h))
        };
        let sizes = RESOLUTIONS
            .into_iter()
            .map(|r| {
                sets(
                    resolution_label(r),
                    Box::new(move |o| o.resolution = r.map(|(w, h)| [w, h])),
                )
            })
            .collect();
        let fades = FADES
            .into_iter()
            .map(|ms| sets(fade_label(ms), Box::new(move |o| o.fade_ms = Some(ms))))
            .collect();
        let layout = crate::layouts::find(&set.layout, cx).name;
        block
            .child(labeled(
                "Layout",
                self.dropdown(format!("look-layout-{key}"), layout, WIDTH, layouts, cx),
            ))
            .child(labeled(
                "On display",
                self.dropdown(format!("look-display-{key}"), display, WIDTH, screens, cx),
            ))
            .child(labeled(
                "Drawn at",
                self.dropdown(
                    format!("look-size-{key}"),
                    resolution_label(resolution),
                    WIDTH,
                    sizes,
                    cx,
                ),
            ))
            .child(labeled(
                "Between slides",
                self.dropdown(
                    format!("look-fade-{key}"),
                    fade_label(set.fade_ms.unwrap_or(output.fade_ms)),
                    WIDTH,
                    fades,
                    cx,
                ),
            ))
    }
}
