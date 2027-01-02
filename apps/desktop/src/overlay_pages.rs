//! Messages and overlays for the operator: their pages in the Library and
//! their tabs in Present.

use crate::language::{t, tf, tr};
use gpui::{Context, Div, FontWeight, Stateful, div, prelude::*, px, size};
use lucerna_core::{Item, OverlayKind, OverlayPlace, Slide, Template};
use lucerna_storage::settings::{MessageSetting, OverlaySetting, PlaceSetting};

use crate::{
    arrange::{Arranged, hidden_note, listed_button},
    design_pages::{CARD, card},
    document::Bench,
    layout_view,
    library_lists::{listing, name_cell, row},
    library_screen::{labeled, page, side},
    messages,
    operator::OperatorWindow,
    overlays::Start,
    scrollbar::Scrolls,
    slide, theme,
    ui::{Field, choice, detail, icon_button, push_button},
};

/// What a message without a template looks like.
pub(crate) const BAR: &str = tr!("Bar at the bottom");

impl OperatorWindow {
    /// Changes a message or overlay's place, its seconds or whether
    /// Present lists it.
    fn change_shown(
        &mut self,
        kind: OverlayKind,
        id: u32,
        change: impl FnOnce(&mut PlaceSetting, &mut u32, &mut bool),
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| match kind {
                    OverlayKind::Message => {
                        if let Some(m) = s.messages.iter_mut().find(|m| m.id == id) {
                            change(&mut m.place, &mut m.hide_after, &mut m.hidden);
                        }
                    }
                    OverlayKind::Design => {
                        if let Some(o) = s.overlays.iter_mut().find(|o| o.id == id) {
                            change(&mut o.place, &mut o.hide_after, &mut o.hidden);
                        }
                    }
                    OverlayKind::Audience => change(&mut s.audience.place, &mut 0, &mut false),
                    OverlayKind::Captions => change(&mut s.captions.place, &mut 0, &mut false),
                },
                cx,
            )
        });
        if matches!(kind, OverlayKind::Message | OverlayKind::Design) {
            messages::refresh(&self.live, &self.settings, kind, id, cx);
        }
        cx.notify();
    }

    pub(crate) fn change_message(
        &mut self,
        id: u32,
        change: impl FnOnce(&mut MessageSetting),
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if let Some(m) = s.messages.iter_mut().find(|m| m.id == id) {
                        change(m);
                    }
                },
                cx,
            )
        });
        messages::refresh(&self.live, &self.settings, OverlayKind::Message, id, cx);
    }

    /// Which screens it is on: the audience's, the stage's, or outputs
    /// picked one by one.
    pub(crate) fn place_choice(
        &self,
        kind: OverlayKind,
        id: u32,
        place: &PlaceSetting,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let outputs = self.outputs.read(cx).list();
        let picked = match place {
            PlaceSetting::Outputs(ids) => ids.clone(),
            _ => Vec::new(),
        };
        let shown = match place {
            PlaceSetting::Audience => t("Audience").to_string(),
            PlaceSetting::Stage => t("Stage").into(),
            PlaceSetting::Outputs(_) => {
                let names: Vec<_> = outputs
                    .iter()
                    .filter(|o| picked.contains(&o.id))
                    .map(|o| o.name.clone())
                    .collect();
                if names.is_empty() {
                    t("Nowhere").into()
                } else {
                    names.join(", ")
                }
            }
        };
        let set = |place: PlaceSetting| {
            move |this: &mut Self, _: &mut gpui::Window, cx: &mut Context<Self>| {
                let place = place.clone();
                this.change_shown(kind, id, |p, _, _| *p = place, cx)
            }
        };
        let mut choices = vec![
            choice(t("Audience: over the slides"), set(PlaceSetting::Audience)),
            choice(
                t("Stage: screens with a stage layout"),
                set(PlaceSetting::Stage),
            ),
        ];
        for output in outputs {
            let on = picked.contains(&output.id);
            let mut ids = picked.clone();
            if on {
                ids.retain(|i| *i != output.id);
            } else {
                ids.push(output.id);
            }
            let name = if on {
                format!("\u{2713} {}", output.name)
            } else if picked.is_empty() {
                tf("Only {}", &[&output.name])
            } else {
                tf("Also {}", &[&output.name])
            };
            choices.push(choice(name, set(PlaceSetting::Outputs(ids))));
        }
        div().flex_none().child(self.dropdown(
            format!("place-{kind:?}-{id}"),
            shown,
            width,
            choices,
            cx,
        ))
    }

    /// How long it stays before it goes away by itself.
    fn stays(&self, kind: OverlayKind, id: u32, seconds: u32, cx: &mut Context<Self>) -> Div {
        div().flex_none().child(self.stepper(
            format!("stays-{kind:?}-{id}"),
            (seconds as f32, 1.0),
            if seconds == 0 {
                t("Never").to_string()
            } else {
                tf("{seconds} s", &[&seconds])
            },
            cx,
            move |this, to, cx| {
                this.change_shown(
                    kind,
                    id,
                    |_, stays, _| *stays = to.round().max(0.0) as u32,
                    cx,
                )
            },
        ))
    }

    /// Puts it on the screens, or takes it off. Lit while it is there.
    fn show_button(&self, kind: OverlayKind, id: u32, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = messages::is_shown(&self.live, kind, id, cx);
        icon_button(
            format!("show-{kind:?}-{id}"),
            "monitor",
            if on {
                t("On the screens. Click to take it off.")
            } else {
                t("Show it on the screens")
            },
            on,
            true,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if on {
                messages::hide(&this.live, kind, id, cx);
            } else {
                let problem = messages::show(&this.live, &this.settings, kind, id, cx)
                    .or_else(|| this.seen_nowhere(kind, id, cx));
                if let Some(problem) = problem {
                    this.document.update(cx, |d, cx| d.tell(problem, cx));
                }
            }
            cx.notify();
        }))
    }

    /// Says so when no output shows what was just put on.
    pub(crate) fn seen_nowhere(
        &self,
        kind: OverlayKind,
        id: u32,
        cx: &Context<Self>,
    ) -> Option<String> {
        let snapshot = self.live.read(cx).snapshot();
        let shown = snapshot
            .overlays
            .iter()
            .find(|o| (o.kind, o.id) == (kind, id))?;
        let seen = self.outputs.read(cx).layouts(cx).iter().any(|(id, l)| {
            l.takes_overlay(shown, Some(*id))
                || shown.place == OverlayPlace::Audience && l.shows_slides()
        });
        (!seen).then(|| {
            tf(
                "Nobody sees \u{201c}{}\u{201d}: no output has {}",
                &[
                    &shown.name,
                    &(match shown.place {
                        OverlayPlace::Audience => t("a layout that shows the slides"),
                        OverlayPlace::Stage => t("a stage layout. Choose one for it in Outputs"),
                        OverlayPlace::Outputs(_) => t("been chosen for it"),
                    }),
                ],
            )
        })
    }

    fn listed(
        &self,
        kind: OverlayKind,
        id: u32,
        hidden: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        listed_button(format!("listed-{kind:?}-{id}"), hidden).on_click(cx.listener(
            move |this, _, _, cx| {
                this.change_shown(kind, id, |_, _, hidden| *hidden = !*hidden, cx)
            },
        ))
    }

    /// The Messages tab in Present: type and show.
    pub(crate) fn message_rows(&self, cx: &mut Context<Self>) -> Div {
        let all = self.settings.read(cx).get().messages.clone();
        let mut list = div().flex().flex_col();
        if all.is_empty() {
            return list
                .child(detail(t("No messages yet.")).py_2())
                .children(self.captions_row(cx))
                .children(self.audience_rows(cx));
        }
        let hidden = all.iter().filter(|m| m.hidden).count();
        for (index, m) in all.into_iter().enumerate().filter(|(_, m)| !m.hidden) {
            let words = div()
                .flex()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .child(self.field(Field::MessageText(m.id), &m.text, t("Type the message"), cx));
            let row = self.present_row(OverlayKind::Message, m.id, &m.name, &m.place, words, cx);
            list = list.child(self.arranged(Arranged::Messages, index, &m.name, row, cx));
        }
        list.children(hidden_note(hidden))
            .children(self.captions_row(cx))
            .children(self.audience_rows(cx))
    }

    /// The Overlays tab in Present.
    pub(crate) fn overlay_rows(&self, cx: &mut Context<Self>) -> Div {
        let all = self.settings.read(cx).get().overlays.clone();
        let mut list = div().flex().flex_col();
        if all.is_empty() {
            return list
                .child(detail(t("No overlays yet: a logo, a lower third, a clock.")).py_2());
        }
        let hidden = all.iter().filter(|o| o.hidden).count();
        for (index, o) in all.into_iter().enumerate().filter(|(_, o)| !o.hidden) {
            let row = self.present_row(OverlayKind::Design, o.id, &o.name, &o.place, div(), cx);
            list = list.child(self.arranged(Arranged::Overlays, index, &o.name, row, cx));
        }
        list.children(hidden_note(hidden))
    }

    fn present_row(
        &self,
        kind: OverlayKind,
        id: u32,
        name: &str,
        place: &PlaceSetting,
        below: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        // Only what isn't for the audience says so.
        let away = match place {
            PlaceSetting::Audience => None,
            PlaceSetting::Stage => Some(t("Stage").to_string()),
            PlaceSetting::Outputs(ids) => Some(
                self.outputs
                    .read(cx)
                    .list()
                    .into_iter()
                    .filter(|o| ids.contains(&o.id))
                    .map(|o| o.name)
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        };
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
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(name.to_string()),
                            )
                            .children(away.map(|a| {
                                div()
                                    .flex_none()
                                    .max_w(px(120.0))
                                    .truncate()
                                    .px(px(6.0))
                                    .rounded_md()
                                    .bg(theme::raised())
                                    .text_size(px(11.0))
                                    .text_color(theme::mist())
                                    .child(a)
                            })),
                    )
                    .child(below),
            )
            .child(self.show_button(kind, id, cx))
    }

    pub(crate) fn messages_section(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let all = self.settings.read(cx).get().messages.clone();
        // The looks are those on Templates, Messages.
        let all_templates = self.document.read(cx).templates();
        let exists = |name: &String| all_templates.iter().any(|t| &t.name == name);
        let templates: Vec<String> = all_templates
            .iter()
            .filter(|t| crate::design_pages::for_messages(t))
            .map(|t| t.name.clone())
            .collect();
        // What each message is shown in: one whose template is gone is a bar.
        let shown_in: Vec<String> = all
            .iter()
            .map(|m| m.template.clone().filter(exists))
            .map(|name| name.unwrap_or_else(|| t(BAR).into()))
            .collect();
        let head = |label: &'static str| {
            div()
                .flex_none()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .child(label)
        };
        // In a small window each message takes two lines.
        let narrow = self.section_room(cx) < 1000.0;
        let mut list = div().flex().flex_col();
        if all.is_empty() {
            list = list.child(
                detail(t(
                    "No messages yet. Make one for a parked car, the nursery, or a word to the \
                     person on stage.",
                ))
                .p_3(),
            );
        } else if !narrow {
            list = list.child(
                row()
                    .min_h(px(30.0))
                    .pl(px(30.0))
                    .child(head(t("Name in Lucerna")).w(px(150.0)))
                    .child(head(t("What the screen says")).flex_1().min_w_0())
                    .child(head(t("Where")).w(px(150.0)))
                    .child(head(t("Look")).w(px(170.0)))
                    .child(head(t("Goes away after")).w(px(112.0)))
                    .child(div().flex_none().w(px(136.0))),
            );
        }
        for (index, m) in all.into_iter().enumerate() {
            let (kind, id) = (OverlayKind::Message, m.id);
            let look = {
                let set = |name: Option<String>| {
                    move |this: &mut Self, _: &mut gpui::Window, cx: &mut Context<Self>| {
                        let name = name.clone();
                        this.change_message(id, |m| m.template = name, cx)
                    }
                };
                let mut choices = vec![choice(t(BAR), set(None))];
                choices.extend(
                    templates
                        .iter()
                        .map(|name| choice(name.clone(), set(Some(name.clone())))),
                );
                choices.push(choice(
                    t("See or change the looks\u{2026}"),
                    |this: &mut Self, _, cx| {
                        this.go_to(crate::library_screen::Section::MessageLooks, cx)
                    },
                ));
                let shown = shown_in[index].clone();
                self.dropdown(format!("message-look-{id}"), shown, 170.0, choices, cx)
            };
            let row = row()
                .child(name_cell(150.0).child(self.field(
                    Field::MessageName(id),
                    &m.name,
                    t("Name"),
                    cx,
                )))
                .child(div().flex_1().min_w_0().flex().child(self.field(
                    Field::MessageText(id),
                    &m.text,
                    t("Type the message"),
                    cx,
                )));
            let place = self.place_choice(kind, id, &m.place, 150.0, cx);
            let stays = self.stays(kind, id, m.hide_after, cx).w(px(112.0));
            let buttons = div()
                .flex_none()
                .w(px(136.0))
                .flex()
                .gap_2()
                .child(self.show_button(kind, id, cx))
                .child(self.listed(kind, id, m.hidden, cx))
                .child(self.delete_button(
                    format!("message-delete-{id}"),
                    t("Delete this message"),
                    cx,
                    move |this, cx| {
                        messages::hide(&this.live, kind, id, cx);
                        this.settings.update(cx, |s, cx| {
                            s.update(|s| s.messages.retain(|m| m.id != id), cx)
                        });
                    },
                ));
            let row = if narrow {
                div()
                    .flex()
                    .flex_col()
                    .pb_2()
                    .border_b_1()
                    .border_color(theme::line())
                    .child(row.border_b_0().child(buttons))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_3()
                            .child(place)
                            .child(look)
                            .child(detail(t("Goes away after")))
                            .child(stays),
                    )
            } else {
                row.child(place).child(look).child(stays).child(buttons)
            };
            list = list.child(self.arranged(Arranged::Messages, index, &m.name, row, cx));
        }
        listing("messages-section")
            .child(
                page(
                    t("Messages"),
                    t("Words you type and show at once. For the audience they lie over the slides. \
                     On stage they show in a gold bar, or in a box that shows messages if the \
                     screen\u{2019}s layout has one. A template with a \u{201c}Words\u{201d} \
                     placeholder can be a message\u{2019}s look."),
                )
                .child(div().flex_1())
                .child(
                    push_button("message-new", Some("plus"), t("New message"), true).on_click(
                        cx.listener(|this, _, window, cx| {
                            let id =
                                this.settings.update(cx, |s, _| s.fresh_id());
                            this.settings.update(cx, |s, cx| {
                                s.update(
                                    |s| {
                                        s.messages.push(MessageSetting {
                                            id,
                                            name: t("New message").into(),
                                            ..Default::default()
                                        })
                                    },
                                    cx,
                                )
                            });
                            this.edit_field(Field::MessageName(id), t("New message"), window, cx);
                        }),
                    ),
                ),
            )
            .child(list)
    }

    /// An overlay as it looks now, over black or what is behind it.
    pub(crate) fn overlay_picture(
        &self,
        design: &Slide,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut snapshot = (*self.live.read(cx).snapshot()).clone();
        // Without music, its words show where they will be.
        for (name, _) in crate::variables::own(self.settings.read(cx).get()) {
            let value = snapshot.variables.entry(name.clone()).or_default();
            if value.is_empty() {
                *value = name;
            }
        }
        let timers = self.timers.read(cx).list();
        let screen = size(px(width), px(width / slide::ASPECT));
        let inputs = layout_view::Inputs {
            snapshot: &snapshot,
            backdrop: None,
            timers: &timers,
            outputs: &[],
            motion: None,
            output: None,
            moving: false,
            marks: None,
            bare: false,
        };
        slide::canvas(&[], None, screen).child(layout_view::over(&design.elements, &inputs, screen))
    }

    pub(crate) fn edit_overlay(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(slide) = crate::overlays::design(name, cx) {
            let item = Item::new(1, name, vec![slide]);
            self.put_on_bench(item, Bench::Overlay(name.to_string()), cx);
        }
    }

    /// Makes an overlay and opens it to design it.
    fn new_overlay(&mut self, name: &str, slide: Slide, cx: &mut Context<Self>) {
        match crate::overlays::add(&self.settings, name, slide, cx) {
            Ok(id) => {
                self.ui.picked_id = Some(id);
                let name = self
                    .settings
                    .read(cx)
                    .get()
                    .overlays
                    .iter()
                    .find(|o| o.id == id)
                    .map(|o| o.name.clone());
                if let Some(name) = name {
                    self.edit_overlay(&name, cx);
                }
            }
            Err(error) => self.document.update(cx, |d, cx| {
                d.tell(tf("Could not save the overlay: {error}", &[&error]), cx)
            }),
        }
    }

    pub(crate) fn rename_overlay(&mut self, id: u32, to: &str, cx: &mut Context<Self>) {
        let from = self
            .settings
            .read(cx)
            .get()
            .overlays
            .iter()
            .find(|o| o.id == id)
            .map(|o| o.name.clone());
        let Some(from) = from.filter(|from| !to.is_empty() && from != to) else {
            return;
        };
        let Some(slide) = crate::overlays::design(&from, cx) else {
            return;
        };
        let to = crate::overlays::free_name_for(&from, &self.settings, to, cx);
        let renamed = Template {
            name: to.clone(),
            slide,
        };
        if crate::overlays::rename(&from, &renamed, cx).is_ok() {
            self.settings.update(cx, |s, cx| {
                s.update(
                    |s| {
                        if let Some(o) = s.overlays.iter_mut().find(|o| o.id == id) {
                            o.name = to;
                        }
                    },
                    cx,
                )
            });
        }
        cx.notify();
    }

    pub(crate) fn overlays_section(&self, cx: &mut Context<Self>) -> Div {
        let query = self.show_search.read(cx).text().to_lowercase();
        let mut all = self.settings.read(cx).get().overlays.clone();
        all.retain(|o| o.name.to_lowercase().contains(query.trim()));
        let picked = all
            .iter()
            .find(|o| Some(o.id) == self.ui.picked_id)
            .or(all.first())
            .cloned();
        let mut grid = div().flex().flex_wrap().gap_4();
        if all.is_empty() {
            grid = grid.child(detail(if query.trim().is_empty() {
                t("No overlays yet: a logo, a lower third, a clock.")
            } else {
                t("Nothing matches.")
            }));
        }
        for o in &all {
            let (id, name) = (o.id, o.name.clone());
            let on = picked.as_ref().is_some_and(|p| p.id == id);
            let design = crate::overlays::design(&o.name, cx).unwrap_or_else(|| Slide::text(1, ""));
            let picture = self.overlay_picture(&design, CARD, cx);
            grid = grid.child(
                card(format!("overlay-{id}"), &o.name, on)
                    .when(o.hidden, |d| d.text_color(theme::mist()))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                        this.ui.picked_id = Some(id);
                        if e.click_count() >= 2 {
                            this.edit_overlay(&name, cx);
                        }
                        cx.notify();
                    }))
                    .child(picture),
            );
        }
        let effects = self.settings.read(cx).get().visual_effects;
        let effects = Start::effects().filter(|_| effects);
        let starts = Start::ALL
            .into_iter()
            .chain(effects)
            .map(|start| {
                choice(start.name(), move |this: &mut Self, _, cx| {
                    let name = match start {
                        Start::Empty => t("New overlay"),
                        _ => start.name(),
                    };
                    this.new_overlay(name, start.slide(), cx)
                })
            })
            .collect();
        let new = self.menu_button("overlay-new", t("New overlay"), 164.0, true, starts, cx);
        div()
            .size_full()
            .flex()
            .child(
                div()
                    .id("overlays")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_5()
                    .scrolls("overlays")
                    .child(self.looks_head(
                        t("Designs that lie over the slides or a stage screen, and stay while the \
                         slides change: a logo, a speaker\u{2019}s name, a clock, the credits of \
                         the music that plays. Show them from Present, or with an action."),
                        new,
                        cx,
                    ))
                    .child(grid),
            )
            .children(picked.map(|o| self.overlay_side(o, cx)))
    }

    fn overlay_side(&self, o: OverlaySetting, cx: &mut Context<Self>) -> Stateful<Div> {
        let (kind, id) = (OverlayKind::Design, o.id);
        let design = crate::overlays::design(&o.name, cx);
        let (edit, copy, name) = (o.name.clone(), design.clone(), o.name.clone());
        let copied = tf("{} copy", &[&o.name]);
        side("overlay-side", 330.0)
            .child(crate::ui::big_name().child(self.field(
                Field::OverlayName(id),
                &o.name,
                t("Name"),
                cx,
            )))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        push_button("overlay-edit", Some("pencil"), t("Edit"), true).on_click(
                            cx.listener(move |this, _, _, cx| this.edit_overlay(&edit, cx)),
                        ),
                    )
                    .child(
                        push_button("overlay-copy", Some("copy"), t("Make a copy"), false)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(slide) = copy.clone() {
                                    this.new_overlay(&copied, slide, cx);
                                }
                            })),
                    )
                    .child(self.delete_button(
                        "overlay-delete",
                        t("Delete it"),
                        cx,
                        move |this, cx| {
                            messages::hide(&this.live, kind, id, cx);
                            let _ = crate::overlays::remove(&name, cx);
                            this.settings.update(cx, |s, cx| {
                                s.update(|s| s.overlays.retain(|o| o.id != id), cx)
                            });
                            this.ui.picked_id = None;
                            cx.notify();
                        },
                    )),
            )
            .child(match design {
                Some(slide) => self.overlay_picture(&slide, 290.0, cx),
                None => detail(t("Its design is missing from the library folder.")),
            })
            .child(labeled(
                t("In Present"),
                div()
                    .flex()
                    .gap_1()
                    .child(self.show_button(kind, id, cx))
                    .child(self.listed(kind, id, o.hidden, cx)),
            ))
            .child(labeled(
                t("Where"),
                self.place_choice(kind, id, &o.place, 170.0, cx),
            ))
            .child(labeled(
                t("Goes away after"),
                self.stays(kind, id, o.hide_after, cx),
            ))
    }
}
