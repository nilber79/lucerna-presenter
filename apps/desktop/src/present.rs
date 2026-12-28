//! The Present screen: the service order, the selected item's slides with
//! its arrangement, Preview and Live, and the controls to run the show.

use crate::language::{t, tf};
use gpui::{
    Context, Div, ElementId, FontWeight, Hsla, Render, Stateful, Window, div, prelude::*, px,
};
use lucerna_core::{Cursor, Item, ItemKind};
use lucerna_storage::settings::Right;

use crate::{
    docks::Dock,
    icons::icon,
    operator::{OperatorWindow, Screen, meter},
    scrollbar::Scrolls,
    slide,
    sound_screen::Channel,
    theme,
    ui::{Popover, detail, icon_button, push_button},
};

/// How far apart the meters at the bottom sit.
pub(crate) const METER_STEP: f32 = 104.0;

/// An arrangement entry being dragged to a new place.
#[derive(Debug, Clone, Copy)]
pub struct EntryDrag {
    item: usize,
    from: usize,
}

/// What follows the pointer while an entry is dragged.
struct EntryGhost(String);

impl Render for EntryGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        chip_box(&self.0, theme::preview_blue(), theme::midnight_navy()).font_family(theme::FONT)
    }
}

impl OperatorWindow {
    /// A still of the slide's background, once the media library has made
    /// it, so the operator sees what the slide will show.
    pub(crate) fn slide_backdrop(
        &self,
        slide: &lucerna_core::Slide,
        cx: &mut Context<Self>,
    ) -> Option<slide::Backdrop> {
        let media = slide.background.as_ref()?;
        let path = std::path::PathBuf::from(&media.path);
        if path.to_string_lossy().contains("://") || path.to_string_lossy().starts_with("data:") {
            return None;
        }
        self.media_library
            .update(cx, |l, cx| l.still_with(&path, media.filter, cx))
            .map(|image| slide::Backdrop {
                picture: slide::BackdropPicture::Still(image),
                fit: media.fit,
                dim: media.dim,
            })
    }

    pub(crate) fn present(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.service_order(cx))
                    .child(self.dock_edge(Dock::PresentLeft, cx))
                    .map(|d| {
                        if self.ui.drawing.open {
                            d.child(self.draw_page(cx))
                        } else {
                            d.child(self.slide_area(cx))
                        }
                    })
                    .child(self.dock_edge(Dock::PresentRight, cx))
                    .child(self.live_side(cx)),
            )
            .child(self.footer(cx))
    }

    fn service_order(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("service-order")
            .w(px(self.dock_width(Dock::PresentLeft, cx)))
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .py_3()
            .bg(theme::deep_navy())
            .border_r_1()
            .border_color(theme::line())
            .child(self.run_list_title(cx))
            .child(
                div()
                    .id("service-rows")
                    .flex_1()
                    .min_h_0()
                    .scrolls("service-rows")
                    .child(self.run_list(false, cx)),
            )
    }

    fn slide_area(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let warning = self.lyric_warning(cx);
        let presentation = self.document.read(cx).presentation().clone();
        let index = self.selected_item;
        let area = div()
            .id("slide-area")
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_4()
            .px_6()
            .py_4()
            .scrolls("slide-area")
            .children(warning);
        let Some(item) = presentation.items.get(index) else {
            return area.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(detail(t("This run of show is empty.")))
                    .child(
                        push_button("empty-add", Some("plus"), t("Add to it"), true).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.screen = Screen::Prepare;
                                cx.notify();
                            }),
                        ),
                    ),
            );
        };
        let header = div().flex().flex_wrap().items_center().gap_3().child(
            div()
                .flex_1()
                .min_w(px(110.0))
                .truncate()
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(item.name.clone()),
        );
        if let ItemKind::Action(id) = item.kind {
            return area.child(header).child(self.action_card(id, cx));
        }
        if item.kind != ItemKind::Slides {
            return area.child(header);
        }
        let mut area = area.child(
            header
                .children(self.may(Right::Slides, cx).then(|| {
                    icon_button("edit-item", "pencil", t("Edit in Prepare"), false, true).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.leave_bench(cx);
                            this.screen = Screen::Prepare;
                            cx.notify();
                        }),
                    )
                }))
                .child(self.timing_button(item, cx))
                .child(self.view_controls(cx)),
        );
        if self.timing_open(item, cx) {
            area = area.child(self.timing_strip(item, cx));
        }
        if item.song.is_some() {
            area = area.child(self.arrangement_strip(item, index, true, cx));
        }

        area.child(self.slide_view(item, index, cx))
    }

    /// An action row in the middle of Present: its steps and a Run button.
    fn action_card(&self, id: u32, cx: &mut Context<Self>) -> Div {
        let sequences = self.sequences.read(cx);
        let Some(sequence) = sequences.list().iter().find(|s| s.id == id).cloned() else {
            return div().child(detail(t("This action was deleted.")));
        };
        let at = sequences.run_of(id).map(|r| r.next_step());
        let mut steps = div().flex().flex_col().gap_1();
        for (n, step) in sequence.steps.iter().enumerate() {
            let now = at == Some(n);
            steps = steps.child(
                div()
                    .flex()
                    .gap_3()
                    .py_1()
                    .text_color(if now {
                        theme::warm_gold()
                    } else {
                        theme::soft_white()
                    })
                    .child(
                        div()
                            .w(px(20.0))
                            .text_color(theme::mist())
                            .child(format!("{}", n + 1)),
                    )
                    .child(self.step_label(step, cx)),
            );
        }
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap_4()
            .child(
                push_button("run-action", Some("play"), t("Run"), true)
                    .h(px(42.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sequences.update(cx, |s, cx| s.run(id, cx))
                    })),
            )
            .child(steps)
    }

    /// The song's arrangement as chips: the live part in gold, drag to
    /// reorder, \u{00d7} to remove, + to add a part after the live one. With
    /// `shows`, a click on a chip shows (or cues) that part.
    pub(crate) fn arrangement_strip(
        &self,
        item: &Item,
        index: usize,
        shows: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(song) = item.song.as_ref() else {
            return div();
        };
        let snapshot = self.live.read(cx).snapshot();
        let layout = song.layout();
        // In Prepare it may be a library song, which nothing shows live.
        let document = if shows {
            self.document.clone()
        } else {
            self.work().clone()
        };
        let live_entry = snapshot
            .shown_cursor()
            .filter(|c| c.item == index && (shows || !self.benching))
            .and_then(|c| layout.get(c.slide))
            .map(|at| at.entry);
        let mut chips = div().flex().flex_wrap().items_center().gap_1();
        for (entry, &part) in song.arrangement.iter().enumerate() {
            let label = song.parts[part].short_name();
            let full = song.parts[part].name.clone();
            let is_live = live_entry == Some(entry);
            let (bg, fg) = if is_live {
                (theme::warm_gold(), theme::midnight_navy())
            } else {
                (theme::line(), theme::soft_white())
            };
            let start = song.entry_start(entry);
            let drag = EntryDrag {
                item: index,
                from: entry,
            };
            let ghost_label = label.clone();
            let can_remove = song.arrangement.len() > 1 && !is_live;
            chips = chips.child(
                div()
                    .id(ElementId::Name(format!("entry-{index}-{entry}").into()))
                    .flex()
                    .items_center()
                    .h(px(30.0))
                    .pl(px(10.0))
                    .pr(px(if can_remove { 2.0 } else { 10.0 }))
                    .rounded_md()
                    .border_1()
                    .border_color(if is_live { bg } else { theme::line_strong() })
                    .bg(bg)
                    .text_color(fg)
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_grab()
                    .tooltip(move |_, cx| tooltip_view(full.clone(), cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !shows {
                            return;
                        }
                        let cursor = Cursor::new(index, start);
                        this.live.update(cx, |live, cx| live.show(cursor, cx));
                    }))
                    .on_drag(drag, move |_, _, _, cx| {
                        let label = ghost_label.clone();
                        cx.new(|_| EntryGhost(label))
                    })
                    .drag_over::<EntryDrag>(|style, _, _, _| {
                        style.border_color(theme::preview_blue())
                    })
                    .on_drop(cx.listener({
                        let document = document.clone();
                        move |_, drag: &EntryDrag, _, cx| {
                            if drag.item == index {
                                document
                                    .update(cx, |d, cx| d.song_move(index, drag.from, entry, cx));
                            }
                        }
                    }))
                    .child(label)
                    .children(can_remove.then(|| {
                        div()
                            .id(ElementId::Name(
                                format!("entry-remove-{index}-{entry}").into(),
                            ))
                            .ml_1()
                            .size(px(22.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .text_color(theme::mist())
                            .hover(|s| s.text_color(theme::soft_white()).bg(theme::raised()))
                            .on_click(cx.listener({
                                let document = document.clone();
                                move |_, _, _, cx| {
                                    cx.stop_propagation();
                                    document.update(cx, |d, cx| d.song_remove(index, entry, cx));
                                }
                            }))
                            .child("\u{00d7}")
                    })),
            );
        }
        let insert_at = live_entry.map_or(song.arrangement.len(), |e| e + 1);
        let choices = song
            .parts
            .iter()
            .enumerate()
            .map(|(part, p)| {
                let document = document.clone();
                crate::ui::choice(p.name.clone(), move |_: &mut Self, _, cx| {
                    document.update(cx, |d, cx| d.song_insert(index, insert_at, part, cx));
                })
            })
            .collect();
        let label = if live_entry.is_some() {
            t("Add after live")
        } else {
            t("Add a part")
        };
        chips.child(self.dropdown("add-part", label, 140.0, choices, cx))
    }

    /// What plays in the background, and a meter per kind of sound.
    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get().clone();
        let message = self.document.read(cx).message().map(str::to_string);
        let mut meters = div().flex().flex_none().items_center();
        let open = self.ui.popover == Some(Popover::Mixer);
        for channel in crate::metronome::sources(&settings)
            .map(Channel::Source)
            .chain([Channel::Mix(0)])
        {
            let muted = channel.level(&settings).1;
            meters = meters.child(
                div()
                    .id(ElementId::Name(
                        format!("meter-{}", channel.number()).into(),
                    ))
                    .w(px(METER_STEP - 6.0))
                    .mr(px(6.0))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .when(open, |d| d.bg(theme::selected()))
                    .hover(|s| s.bg(theme::line()))
                    .tooltip(|_, cx| tooltip_view(t("Mixer").into(), cx))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.toggle_popover(Popover::Mixer, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_size(px(12.0))
                            .text_color(theme::mist())
                            .child(div().min_w_0().truncate().child(channel.name(&settings)))
                            .children(muted.then(|| icon("volume-x", 13.0, theme::alert()))),
                    )
                    .child(
                        div()
                            .pt_1()
                            .child(meter(&self.media, channel.meter(), 56.0, 8.0)),
                    ),
            );
        }
        div()
            .h(px(58.0))
            .flex_none()
            .flex()
            .items_center()
            .gap_4()
            .px_4()
            .bg(theme::deep_navy())
            .border_t_1()
            .border_color(theme::line())
            // Only with a Bible: not every show has scripture.
            .children((!crate::scripture::list(cx).is_empty()).then(|| {
                let on = self.live.read(cx).snapshot().aside.is_some();
                let tip = self.scripture_tip(cx);
                icon_button(
                    "show-passage",
                    "book-open",
                    tip,
                    on || self.ui.scripture.is_some(),
                    true,
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_scripture(window, cx)))
            }))
            .child(self.background_bar(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .children(message.map(|message| {
                        let whole = message.clone();
                        detail(message)
                            .id("told")
                            .truncate()
                            .cursor_pointer()
                            .tooltip(move |_, cx| tooltip_view(whole.clone(), cx))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.document.update(cx, |d, cx| d.hush(cx))
                            }))
                    })),
            )
            .child(meters)
            .child(
                icon_button(
                    "open-mixer",
                    "volume-2",
                    t("Mixer"),
                    self.ui.popover == Some(Popover::Mixer),
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| this.toggle_popover(Popover::Mixer, cx))),
            )
    }
}

/// "0.01 s", "7 s" or "1:30".
pub(crate) fn seconds_text(ms: u32) -> String {
    let rest = f64::from(ms % 60_000) / 1000.0;
    if ms < 60_000 {
        tf("{rest} s", &[&rest])
    } else if ms.is_multiple_of(1000) {
        format!("{}:{:02}", ms / 60_000, rest)
    } else {
        format!("{}:{rest:05.2}", ms / 60_000)
    }
}

/// "Blessed Assurance · Chorus · 3/12", or "Welcome · 2/2" for slides.
pub(crate) fn describe_slide(presentation: &lucerna_core::Presentation, c: Cursor) -> String {
    let Some(item) = presentation.items.get(c.item) else {
        return String::new();
    };
    let count = format!("{}/{}", c.slide + 1, item.slides.len());
    if item.song.is_some() {
        tf(
            "{} \u{00b7} {} \u{00b7} {count}",
            &[&item.name, &item.slide_label(c.slide), &count],
        )
    } else {
        tf("{} \u{00b7} {count}", &[&item.name, &count])
    }
}

/// A small "i" that explains the thing beside it when the pointer rests on
/// it, so instructions stay out of the way.
pub(crate) fn info(id: &'static str, text: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(15.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(theme::slate())
        .text_size(px(10.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::mist())
        .cursor_pointer()
        .hover(|s| {
            s.border_color(theme::soft_gold())
                .text_color(theme::soft_white())
        })
        .tooltip(move |_, cx| tooltip_view(text.into(), cx))
        .child("i")
}

/// A caption with an "i" that explains it.
fn chip_box(label: &str, bg: Hsla, fg: Hsla) -> Div {
    div()
        .h(px(30.0))
        .px(px(10.0))
        .flex()
        .items_center()
        .rounded_md()
        .bg(bg)
        .text_color(fg)
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label.to_string())
}

/// A small label shown on hover.
struct Tooltip(String);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(theme::raised())
            .border_1()
            .border_color(theme::line_strong())
            .max_w(px(340.0))
            .text_size(px(12.0))
            .font_family(theme::FONT)
            .text_color(theme::soft_white())
            .child(self.0.clone())
    }
}

pub(crate) fn tooltip_view(text: String, cx: &mut gpui::App) -> gpui::AnyView {
    cx.new(|_| Tooltip(text)).into()
}
