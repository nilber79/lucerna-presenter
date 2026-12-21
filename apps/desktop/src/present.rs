//! The Present screen: the service order, the selected item's slides with
//! its arrangement, Preview and Live, and the controls to run the show.

use gpui::{
    Context, Div, ElementId, FontWeight, Hsla, Render, Stateful, Window, div, prelude::*, px, size,
};
use lucerna_core::{AudienceView, Command, Cursor, Element, Item};
use lucerna_media::{Meter, SourceKind};

use crate::{
    operator::{OperatorWindow, Screen, meter, short, video_tag},
    slide, theme,
};

const ORDER_WIDTH: f32 = 260.0;
const SIDE_WIDTH: f32 = 400.0;
const THUMB_WIDTH: f32 = 170.0;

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
                    .child(self.slide_area(cx))
                    .child(self.live_side(cx)),
            )
            .child(self.footer(cx))
    }

    fn service_order(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let presentation = self.document.read(cx).presentation().clone();
        let snapshot = self.live.read(cx).snapshot();
        let live_item = snapshot.cursor.map(|c| c.item);
        let mut list = div().flex().flex_col().gap(px(2.0)).px_2();
        for (index, item) in presentation.items.iter().enumerate() {
            let selected = index == self.selected_item;
            let is_live = live_item == Some(index);
            list = list.child(
                div()
                    .id(ElementId::Name(format!("order-{index}").into()))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(selected, |d| d.bg(theme::line()))
                    .when(!selected, |d| d.hover(|s| s.bg(theme::raised())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_item = index;
                        this.add_part_open = false;
                        this.live.update(cx, |live, cx| {
                            if !live.snapshot().is_live() {
                                live.cue(Cursor::new(index, 0), cx);
                            }
                        });
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(20.0))
                            .text_size(px(12.0))
                            .text_color(theme::mist())
                            .child(format!("{}", index + 1)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(item.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(theme::mist())
                                    .child(item_kind(item)),
                            ),
                    )
                    .children(is_live.then(live_badge)),
            );
        }
        div()
            .id("service-order")
            .w(px(ORDER_WIDTH))
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .py_3()
            .bg(theme::deep_navy())
            .border_r_1()
            .border_color(theme::line())
            .overflow_y_scroll()
            .child(
                div()
                    .px_4()
                    .flex()
                    .justify_between()
                    .child(caption("Run of show"))
                    .child(div().text_size(px(12.0)).text_color(theme::mist()).child(
                        match presentation.items.len() {
                            1 => "1 item".to_string(),
                            n => format!("{n} items"),
                        },
                    )),
            )
            .child(list)
    }

    fn slide_area(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let presentation = self.document.read(cx).presentation().clone();
        let live = self.live.read(cx);
        let snapshot = live.snapshot();
        let preview = live.preview();
        let index = self.selected_item;
        let mut area = div()
            .id("slide-area")
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_4()
            .px_5()
            .py_4()
            .overflow_y_scroll();
        let Some(item) = presentation.items.get(index) else {
            return area.child(
                div()
                    .text_color(theme::mist())
                    .child("This run of show is empty. Add songs or presentations in Prepare."),
            );
        };

        let mut header = div().flex().flex_wrap().items_end().gap_4().child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme::mist())
                        .child(format!(
                            "Item {} of {} \u{00b7} {}",
                            index + 1,
                            presentation.items.len(),
                            item_kind(item)
                        )),
                )
                .child(
                    div()
                        .text_size(px(22.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(item.name.clone()),
                ),
        );
        if item.song.is_some() {
            header = header.child(self.arrangement_strip(item, index, true, cx));
        }
        header = header.child(div().flex_1()).child(self.click_toggle(cx));
        area = area.child(header);

        let thumb = size(px(THUMB_WIDTH), px(THUMB_WIDTH / slide::ASPECT));
        let mut grid = div().flex().flex_wrap().gap_4();
        for (slide_index, s) in item.slides.iter().enumerate() {
            let cursor = Cursor::new(index, slide_index);
            let is_live = snapshot.cursor == Some(cursor);
            let is_preview = preview == Some(cursor) && !is_live;
            let (ring, tag, tag_color): (Hsla, &str, Hsla) = if is_live {
                (theme::warm_gold(), "LIVE", theme::warm_gold())
            } else if is_preview {
                (theme::preview_blue(), "PREVIEW", theme::preview_blue())
            } else {
                (theme::line(), "", theme::mist())
            };
            let click_cues = self.click_cues;
            grid = grid.child(
                div()
                    .id(ElementId::Name(
                        format!("slide-{index}-{slide_index}").into(),
                    ))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.live.update(cx, |live, cx| {
                            if click_cues {
                                live.cue(cursor, cx);
                            } else {
                                live.show(cursor, cx);
                            }
                        });
                    }))
                    .child(
                        div()
                            .w(px(THUMB_WIDTH + 6.0))
                            .flex()
                            .justify_between()
                            .text_size(px(12.0))
                            .child(div().text_color(theme::mist()).truncate().child(format!(
                                "{} \u{00b7} {}",
                                slide_index + 1,
                                item.slide_label(slide_index)
                            )))
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(tag_color)
                                    .child(tag),
                            ),
                    )
                    .child(
                        div()
                            .p(px(3.0))
                            .rounded_md()
                            .bg(ring)
                            .hover(|s| {
                                s.bg(if is_live || is_preview {
                                    ring
                                } else {
                                    theme::slate()
                                })
                            })
                            .child(
                                slide::canvas(&s.elements, thumb)
                                    .rounded_sm()
                                    .children(s.background.as_ref().map(|_| video_tag())),
                            ),
                    ),
            );
        }
        if item.slides.is_empty() {
            grid = grid.child(
                div()
                    .text_color(theme::mist())
                    .child("No slides in this item."),
            );
        }
        area.child(grid).child(
            div()
                .mt_auto()
                .pt_3()
                .border_t_1()
                .border_color(theme::line())
                .flex()
                .flex_wrap()
                .gap_4()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .child("Space or \u{2192} next slide")
                .child("\u{2190} previous")
                .child("Enter shows Preview")
                .child("C clears the text")
                .child("B black screen")
                .when(item.song.is_some(), |d| {
                    d.child("Drag a part to rearrange it")
                }),
        )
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
        let live_entry = snapshot
            .cursor
            .filter(|c| c.item == index)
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
            let click_cues = self.click_cues;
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
                        this.live.update(cx, |live, cx| {
                            if click_cues {
                                live.cue(cursor, cx);
                            } else {
                                live.show(cursor, cx);
                            }
                        });
                    }))
                    .on_drag(drag, move |_, _, _, cx| {
                        let label = ghost_label.clone();
                        cx.new(|_| EntryGhost(label))
                    })
                    .drag_over::<EntryDrag>(|style, _, _, _| {
                        style.border_color(theme::preview_blue())
                    })
                    .on_drop(cx.listener(move |this, drag: &EntryDrag, _, cx| {
                        if drag.item == index {
                            this.document
                                .update(cx, |d, cx| d.song_move(index, drag.from, entry, cx));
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
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.document
                                    .update(cx, |d, cx| d.song_remove(index, entry, cx));
                            }))
                            .child("\u{00d7}")
                    })),
            );
        }
        let insert_at = live_entry.map_or(song.arrangement.len(), |e| e + 1);
        chips = chips.child(
            div()
                .id("add-part")
                .h(px(30.0))
                .px_3()
                .flex()
                .items_center()
                .rounded_md()
                .border_1()
                .border_dashed()
                .border_color(theme::slate())
                .text_size(px(12.0))
                .text_color(theme::mist())
                .cursor_pointer()
                .hover(|s| s.text_color(theme::soft_white()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.add_part_open = !this.add_part_open;
                    cx.notify();
                }))
                .child("+ Part"),
        );
        let mut strip = div()
            .relative()
            .flex()
            .flex_col()
            .gap_1()
            .when(shows, |d| {
                d.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme::mist())
                        .child("Arrangement \u{00b7} changes stay in this run of show"),
                )
            })
            .child(chips);
        if self.add_part_open {
            let mut menu = div()
                .absolute()
                .top(px(56.0))
                .left_0()
                .w(px(220.0))
                .p_1()
                .flex()
                .flex_col()
                .rounded_lg()
                .bg(theme::raised())
                .border_1()
                .border_color(theme::line_strong())
                .shadow_lg()
                .occlude()
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .text_size(px(11.0))
                        .text_color(theme::mist())
                        .child(if live_entry.is_some() {
                            "Add after the live part"
                        } else {
                            "Add at the end"
                        }),
                );
            for (part, p) in song.parts.iter().enumerate() {
                menu = menu.child(
                    div()
                        .id(ElementId::Name(format!("add-part-{part}").into()))
                        .px_2()
                        .py(px(6.0))
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::line()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.add_part_open = false;
                            this.document
                                .update(cx, |d, cx| d.song_insert(index, insert_at, part, cx));
                        }))
                        .child(p.name.clone()),
                );
            }
            strip = strip.child(gpui::deferred(menu).with_priority(1));
        }
        strip
    }

    fn click_toggle(&self, cx: &mut Context<Self>) -> Div {
        let option = |id: &'static str, label: &'static str, on: bool, cues: bool| {
            div()
                .id(id)
                .px_3()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(theme::line_strong())
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .when(on, |d| {
                    d.bg(theme::soft_white()).text_color(theme::midnight_navy())
                })
                .when(!on, |d| d.bg(theme::raised()).text_color(theme::mist()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.click_cues = cues;
                    cx.notify();
                }))
                .child(label)
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(12.0))
            .text_color(theme::mist())
            .child("A click sends a slide to")
            .child(option("click-live", "Live", !self.click_cues, false))
            .child(option("click-preview", "Preview", self.click_cues, true))
    }

    fn live_side(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let presentation = self.document.read(cx).presentation().clone();
        let live = self.live.read(cx);
        let snapshot = live.snapshot();
        let preview = live.preview();
        let cued = live.is_cued();
        let error = live.last_error().map(str::to_string);
        let width = SIDE_WIDTH - 36.0;
        let canvas = size(px(width), px(width / slide::ASPECT));

        let preview_slide = preview.and_then(|c| presentation.slide(c.item, c.slide));
        let preview_label = match preview {
            Some(c) => format!(
                "{} \u{00b7} {}",
                if cued { "Cued" } else { "Next" },
                describe_slide(&presentation, c)
            ),
            None => "Nothing after this slide".into(),
        };
        let preview_canvas = match preview_slide {
            Some(s) => slide::canvas(&s.elements, canvas)
                .children(s.background.as_ref().map(|_| video_tag())),
            None => slide::canvas(&[], canvas),
        };

        let view = AudienceView::from_snapshot(&snapshot);
        let elements: &[Element] = if view.blanked { &[] } else { &view.elements };
        let frame = if view.blanked {
            None
        } else {
            self.media.update(cx, |media, cx| media.frame(cx))
        };
        let live_label = match snapshot.cursor {
            Some(c) => describe_slide(&presentation, c),
            None => "Not live".into(),
        };
        let go_label = if snapshot.is_live() {
            "Show Preview \u{00b7} Enter"
        } else {
            "Go live \u{00b7} Enter"
        };

        let is_live = snapshot.is_live();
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
            .child(monitor_title(
                "Preview",
                theme::preview_blue(),
                preview_label,
            ))
            .child(
                div()
                    .flex_none()
                    .p(px(2.0))
                    .rounded_md()
                    .bg(theme::preview_blue())
                    .child(preview_canvas),
            )
            .child(
                div()
                    .id("take")
                    .flex_none()
                    .h(px(44.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .bg(theme::warm_gold())
                    .text_color(theme::midnight_navy())
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::gold_light()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.live.update(cx, |live, cx| live.take(cx));
                    }))
                    .child(go_label),
            )
            .child(monitor_title(
                "Live on audience",
                theme::warm_gold(),
                live_label,
            ))
            .child(
                div()
                    .flex_none()
                    .p(px(3.0))
                    .rounded_md()
                    .bg(if is_live {
                        theme::warm_gold()
                    } else {
                        theme::line()
                    })
                    .child(slide::canvas_with_video(elements, frame, canvas)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap_2()
                    .child(control(
                        "prev",
                        "\u{25c0} Previous",
                        "\u{2190}",
                        false,
                        cx,
                        |this, cx| this.live.update(cx, |l, cx| l.apply(Command::Previous, cx)),
                    ))
                    .child(control(
                        "next",
                        "Next \u{25b6}",
                        "\u{2192}",
                        false,
                        cx,
                        |this, cx| this.live.update(cx, |l, cx| l.apply(Command::Next, cx)),
                    ))
                    .children(is_live.then(|| {
                        control("end-show", "End show", "", false, cx, |this, cx| {
                            this.live.update(cx, |l, cx| l.apply(Command::End, cx))
                        })
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap_2()
                    .child(control(
                        "clear-text",
                        "Clear text",
                        "C",
                        snapshot.slide_cleared,
                        cx,
                        |this, cx| {
                            this.live
                                .update(cx, |l, cx| l.apply(Command::ClearSlide, cx))
                        },
                    ))
                    .child(control(
                        "black",
                        "Black screen",
                        "B",
                        snapshot.blanked,
                        cx,
                        |this, cx| this.live.update(cx, |l, cx| l.toggle_blank(cx)),
                    )),
            );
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

    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let media = self.media.read(cx);
        let playing = media.playing().map(|p| short(&p.path));
        let mixer = media.mixer().cloned();
        let peak = |m: Meter| mixer.as_ref().and_then(|x| x.peak(m));
        let meters = [
            ("Video", peak(Meter::Strip(SourceKind::Video))),
            ("Web", peak(Meter::Strip(SourceKind::Web))),
            ("Main", peak(Meter::Mix(0))),
        ];
        let message = self.document.read(cx).message().map(str::to_string);
        div()
            .h(px(52.0))
            .flex_none()
            .flex()
            .items_center()
            .gap_6()
            .px_4()
            .bg(theme::deep_navy())
            .border_t_1()
            .border_color(theme::line())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap_2()
                    .text_size(px(12.0))
                    .child(div().text_color(theme::mist()).child("Background"))
                    .child(
                        div()
                            .truncate()
                            .child(playing.unwrap_or_else(|| "none".into())),
                    )
                    .children(
                        message.map(|m| div().ml_4().truncate().text_color(theme::mist()).child(m)),
                    ),
            )
            .children(meters.into_iter().map(|(name, value)| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.0))
                    .child(div().text_color(theme::mist()).child(name))
                    .child(meter(value))
            }))
            .child(
                div()
                    .id("open-sound")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(theme::line_strong())
                    .text_size(px(12.0))
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme::mist()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.screen = Screen::Sound;
                        cx.notify();
                    }))
                    .child("Sound\u{2026}"),
            )
    }
}

/// "Song · 8 slides", "Slides · 3".
pub(crate) fn item_kind(item: &Item) -> String {
    let count = item.slides.len();
    let slides = if count == 1 { "slide" } else { "slides" };
    if item.song.is_some() {
        format!("Song \u{00b7} {count} {slides}")
    } else {
        format!("Presentation \u{00b7} {count} {slides}")
    }
}

/// "Blessed Assurance · Chorus · 3/12", or "Welcome · 2/2" for slides.
fn describe_slide(presentation: &lucerna_core::Presentation, c: Cursor) -> String {
    let Some(item) = presentation.items.get(c.item) else {
        return String::new();
    };
    let count = format!("{}/{}", c.slide + 1, item.slides.len());
    if item.song.is_some() {
        format!(
            "{} \u{00b7} {} \u{00b7} {count}",
            item.name,
            item.slide_label(c.slide)
        )
    } else {
        format!("{} \u{00b7} {count}", item.name)
    }
}

pub(crate) fn caption(text: &'static str) -> Div {
    div()
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::mist())
        .child(text.to_uppercase())
}

pub(crate) fn live_badge() -> Div {
    div()
        .px(px(6.0))
        .py(px(1.0))
        .rounded_sm()
        .bg(theme::warm_gold())
        .text_color(theme::midnight_navy())
        .text_size(px(11.0))
        .font_weight(FontWeight::BOLD)
        .child("LIVE")
}

fn monitor_title(title: &'static str, color: Hsla, detail: String) -> Div {
    div()
        .flex_none()
        .flex()
        .justify_between()
        .items_center()
        .gap_2()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(title),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .truncate()
                .child(detail),
        )
}

fn control(
    id: &'static str,
    label: &'static str,
    key: &'static str,
    on: bool,
    cx: &mut Context<OperatorWindow>,
    run: fn(&mut OperatorWindow, &mut Context<OperatorWindow>),
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(38.0))
        .px_3()
        .flex()
        .items_center()
        .gap_2()
        .rounded_md()
        .border_1()
        .cursor_pointer()
        .when(on, |d| {
            d.bg(theme::warm_gold())
                .border_color(theme::warm_gold())
                .text_color(theme::midnight_navy())
        })
        .when(!on, |d| {
            d.bg(theme::raised())
                .border_color(theme::line_strong())
                .hover(|s| s.border_color(theme::mist()))
        })
        .on_click(cx.listener(move |this, _, _, cx| run(this, cx)))
        .child(label)
        .when(!key.is_empty(), |d| {
            d.child(
                div()
                    .px(px(5.0))
                    .rounded_sm()
                    .border_1()
                    .border_color(if on {
                        theme::midnight_navy()
                    } else {
                        theme::line_strong()
                    })
                    .text_size(px(11.0))
                    .child(key),
            )
        })
}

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
            .text_size(px(12.0))
            .font_family(theme::FONT)
            .text_color(theme::soft_white())
            .child(self.0.clone())
    }
}

pub(crate) fn tooltip_view(text: String, cx: &mut gpui::App) -> gpui::AnyView {
    cx.new(|_| Tooltip(text)).into()
}
