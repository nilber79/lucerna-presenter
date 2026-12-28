//! Looks: how every output is set, under one name. A click on a look opens
//! it, with a row for each output. The outputs follow only when it is used.

use crate::language::{t, tf};
use gpui::{Context, Div, ElementId, FontWeight, div, prelude::*, px};
use lucerna_storage::settings::{LookOutput, LookSetting};

use crate::{
    icons::icon,
    library_screen::Section,
    operator::OperatorWindow,
    outputs::{OutputInfo, RESOLUTIONS, resolution_label},
    outputs_screen::{Columns, FADES, fade_label, section_page, title},
    present::tooltip_view,
    theme,
    ui::{Field, choice, detail, push_button},
};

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
    /// The saved looks, one under the other. One of them can be open.
    pub(crate) fn saved_looks_section(&self, cx: &mut Context<Self>) -> Div {
        let looks = self.settings.read(cx).get().looks.clone();
        let mut rows = div().flex().flex_col().gap_2();
        if looks.is_empty() {
            rows = rows.child(detail(t(
                "No looks yet. New look keeps how the outputs are set now.",
            )));
        }
        for look in &looks {
            rows = rows.child(self.look_card(look, self.ui.picked_id == Some(look.id), cx));
        }
        let head = title(
            t("Looks"),
            t("A look keeps how every output is set: on or off, its display, its layout, its size \
             and its fade. Click a look to change it; the outputs only change when you use it. \
             An action can use it too."),
        )
        .child(
            push_button("add-look", Some("plus"), t("New look"), false)
                .tooltip(|_, cx| {
                    tooltip_view(t("It starts with how the outputs are set now").into(), cx)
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
                                    name: tf("Look {id}", &[&id]),
                                    outputs,
                                });
                            },
                            cx,
                        )
                    });
                    this.ui.picked_id = Some(id);
                })),
        );
        div().size_full().flex().child(
            section_page("looks-main")
                .children(self.locked_note(cx))
                .child(div().flex().flex_col().gap_3().child(head).child(rows)),
        )
    }

    /// A look: its name and buttons, what it does in a few words, and when
    /// it is open a row for each output.
    fn look_card(&self, look: &LookSetting, open: bool, cx: &mut Context<Self>) -> Div {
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
                    tf("{} off", &[&o.name])
                })
            })
            .collect();
        let on = outputs.is_look(look);
        let list = outputs.list();
        let use_it = look.clone();
        let name = if open {
            div()
                .flex()
                .font_weight(FontWeight::SEMIBOLD)
                .child(self.field(Field::LookName(id), &look.name, t("Name"), cx))
        } else {
            div()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(look.name.clone())
        };
        let head = div()
            .id(ElementId::Name(format!("look-{id}").into()))
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ui.picked_id = (this.ui.picked_id != Some(id)).then_some(id);
                cx.notify();
            }))
            .child(icon(
                if open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                16.0,
                theme::mist(),
            ))
            .child(div().flex_1().min_w_0().child(name).when(!open, |d| {
                d.child(detail(words.join(" \u{00b7} ")).truncate())
            }))
            .child(
                push_button(
                    format!("look-keep-{id}"),
                    Some("refresh-cw"),
                    t("Take over"),
                    false,
                )
                .tooltip(|_, cx| {
                    tooltip_view(
                        t("Sets this look to how the outputs are set now").into(),
                        cx,
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let outputs = this.outputs.read(cx).current_look();
                    this.change_look(id, |l| l.outputs = outputs, cx);
                })),
            )
            .child(self.delete_button(
                format!("look-delete-{id}"),
                t("Delete this look"),
                cx,
                move |this, cx| {
                    this.settings
                        .update(cx, |s, cx| s.update(|s| s.looks.retain(|l| l.id != id), cx))
                },
            ))
            .child(
                push_button(
                    format!("look-use-{id}"),
                    None,
                    if on { t("In use") } else { t("Use") },
                    !on,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.change_outputs(cx, |o, cx| o.use_look(&use_it, cx));
                })),
            );
        let mut card = div()
            .flex()
            .flex_col()
            .rounded_lg()
            .border_1()
            .border_color(if open {
                theme::preview_blue()
            } else {
                theme::line()
            })
            .bg(theme::deep_navy())
            .when(!open, |d| d.hover(|s| s.border_color(theme::mist())))
            .child(head);
        if open {
            // The page's and the card's own edges.
            let columns = Columns::new(self.outputs_room() - 26.0, 1);
            let mut table = div()
                .flex()
                .flex_col()
                .gap_2()
                .px_3()
                .pb_3()
                .child(columns.names(None, t("On or off")));
            for output in &list {
                let set = look.outputs.iter().find(|o| o.id == output.id);
                table = table.child(self.look_output(id, output, set, &columns, cx));
            }
            card = card.child(table);
        }
        card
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

    /// What a look does with one output.
    fn look_output(
        &self,
        id: u32,
        output: &OutputInfo,
        set: Option<&LookOutput>,
        columns: &Columns,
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
            None => t("Leave as it is"),
            Some(o) if o.on => t("On"),
            Some(_) => t("Off"),
        };
        let gone = output.id;
        let states = vec![
            sets(t("On").into(), Box::new(|o| o.on = true)),
            sets(t("Off").into(), Box::new(|o| o.on = false)),
            choice(t("Leave as it is"), move |this: &mut Self, _, cx| {
                this.change_look(id, |l| l.outputs.retain(|o| o.id != gone), cx)
            }),
        ];
        let row = div()
            .flex()
            .items_center()
            .gap(px(Columns::GAP))
            .child(
                div()
                    .w(px(columns.name))
                    .flex_none()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(output.name.clone()),
            )
            .child(self.dropdown(format!("look-on-{key}"), state, columns.extra, states, cx));
        // Also while it's off: turning the output on later uses these.
        let Some(set) = set else {
            return row.child(detail(t("This look doesn\u{2019}t touch it.")));
        };
        let displays = self.outputs.read(cx).displays().to_vec();
        let old = set.fade_ms.is_none();
        let wanted = if old { &output.target } else { &set.display };
        let display = match wanted {
            None => t("Choose a display").to_string(),
            Some(key) => displays
                .iter()
                .find(|d| &d.key == key)
                .map_or(t("Not connected").into(), |d| d.name.clone()),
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
        layouts.push(choice(
            t("Edit layouts\u{2026}"),
            |this: &mut Self, _, cx| this.go_to(Section::Layouts, cx),
        ));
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
        // Dimmed while it's off, but still there to change.
        row.child(
            div()
                .flex()
                .gap(px(Columns::GAP))
                .when(!set.on, |d| d.opacity(0.55))
                .child(self.dropdown(
                    format!("look-display-{key}"),
                    display,
                    columns.display,
                    screens,
                    cx,
                ))
                .child(self.dropdown(
                    format!("look-layout-{key}"),
                    layout,
                    columns.layout,
                    layouts,
                    cx,
                ))
                .child(self.dropdown(
                    format!("look-size-{key}"),
                    resolution_label(resolution),
                    columns.size,
                    sizes,
                    cx,
                ))
                .child(self.dropdown(
                    format!("look-fade-{key}"),
                    fade_label(set.fade_ms.unwrap_or(output.fade_ms)),
                    columns.fade,
                    fades,
                    cx,
                )),
        )
    }
}
