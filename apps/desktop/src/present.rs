//! The Present screen: the service order, the selected item's slides with
//! its arrangement, Preview and Live, and the controls to run the show.

use gpui::{
    Context, Div, ElementId, FontWeight, Hsla, Render, Stateful, Window, div, prelude::*, px, size,
};
use lucerna_core::{Cursor, Item};
use lucerna_media::{Meter, SourceKind};

use crate::{
    docks::Dock,
    operator::{OperatorWindow, Screen, meter, short, video_tag},
    slide, theme,
};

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
    /// A still of the slide's background, once the media library has made
    /// it, so the operator sees what the slide will show.
    pub(crate) fn slide_backdrop(
        &self,
        slide: &lucerna_core::Slide,
        cx: &mut Context<Self>,
    ) -> Option<slide::Backdrop> {
        let path = std::path::PathBuf::from(&slide.background.as_ref()?.path);
        if path.to_string_lossy().contains("://") || path.to_string_lossy().starts_with("data:") {
            return None;
        }
        self.media_library
            .update(cx, |l, cx| l.still_image(&path, cx))
            .map(slide::Backdrop::Frame)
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
                    .child(self.slide_area(cx))
                    .child(self.dock_edge(Dock::PresentRight, cx))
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
            .w(px(self.dock_width(Dock::PresentLeft, cx)))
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
        area = area.child(header);

        let thumb = size(px(THUMB_WIDTH), px(THUMB_WIDTH / slide::ASPECT));
        let mut grid = div().flex().flex_wrap().gap_4();
        for (slide_index, s) in item.slides.iter().enumerate() {
            let cursor = Cursor::new(index, slide_index);
            let is_live = snapshot.cursor == Some(cursor);
            let is_preview = preview == Some(cursor) && !is_live;
            let backdrop = self.slide_backdrop(s, cx);
            let (ring, tag, tag_color): (Hsla, &str, Hsla) = if is_live {
                (theme::warm_gold(), "LIVE", theme::warm_gold())
            } else if is_preview {
                (theme::preview_blue(), "NEXT", theme::preview_blue())
            } else {
                (theme::line(), "", theme::mist())
            };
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
                        this.live.update(cx, |live, cx| live.show(cursor, cx));
                    }))
                    .on_drop(cx.listener(
                        move |this, drag: &crate::media_library::MediaDrag, _, cx| {
                            let media =
                                lucerna_core::MediaRef::looping(drag.path.to_string_lossy());
                            this.document
                                .update(cx, |d, cx| d.set_background(cursor, media, cx));
                            cx.notify();
                        },
                    ))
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
                                slide::canvas_with_video(&s.elements, s.fill, backdrop, thumb)
                                    .rounded_sm()
                                    .children(s.background.as_ref().map(|b| video_tag(&b.path))),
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
                .items_center()
                .gap_2()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .child("Keys")
                .child(info(
                    "present-keys",
                    "Space or \u{2192}: next slide\n\u{2190}: previous slide\nEnter: show the next slide\nC: clear the text\nB: black screen",
                )),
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
                d.child(caption_info(
                    "Arrangement",
                    "present-arrangement-info",
                    "Changes stay in this run of show. Drag a part to move it, \u{00d7} removes it, and + adds a part after the live one.",
                ))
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

    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let media = self.media.read(cx);
        let playing = self
            .live
            .read(cx)
            .snapshot()
            .background
            .as_ref()
            .map(|p| short(&file_name(&p.path)));
        let looping = media.loop_status().is_some();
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
                    .items_center()
                    .child(div().text_color(theme::mist()).child("Background"))
                    .when(!looping, |d| {
                        d.child(
                            div()
                                .truncate()
                                .child(playing.unwrap_or_else(|| "none".into())),
                        )
                    })
                    .child(self.loop_controls(None, cx))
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
pub(crate) fn describe_slide(presentation: &lucerna_core::Presentation, c: Cursor) -> String {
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
            s.border_color(theme::gold_light())
                .text_color(theme::soft_white())
        })
        .tooltip(move |_, cx| tooltip_view(text.into(), cx))
        .child("i")
}

/// A caption with an "i" that explains it.
pub(crate) fn caption_info(text: &'static str, id: &'static str, tip: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(caption(text))
        .child(info(id, tip))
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

/// The last part of a path or address, for the operator to read.
fn file_name(path: &str) -> String {
    if path.starts_with("data:") || path.contains("://") {
        return path.to_string();
    }
    std::path::Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}
