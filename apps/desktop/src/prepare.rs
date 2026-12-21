//! The Prepare screen: build the service order and set up each song's
//! words, arrangement and lines per slide.
//!
//! Typing words in Lucerna needs a text editor, which comes in the next
//! step; until then a song's words come from text copied to the clipboard.

use gpui::{
    Context, Div, ElementId, FontWeight, Render, Stateful, Window, div, prelude::*, px, size,
};
use lucerna_core::{Item, Song};

use crate::{
    operator::OperatorWindow,
    present::{caption, item_kind, live_badge},
    slide, theme,
};

const ORDER_WIDTH: f32 = 400.0;
const SMALL_THUMB: f32 = 120.0;

/// A service order item being dragged to a new place.
#[derive(Debug, Clone, Copy)]
pub struct ItemDrag {
    from: usize,
}

struct ItemGhost(String);

impl Render for ItemGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(theme::preview_blue())
            .text_color(theme::midnight_navy())
            .font_family(theme::FONT)
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.0.clone())
    }
}

impl OperatorWindow {
    pub(crate) fn prepare(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(self.order_editor(cx))
            .child(self.item_editor(cx))
    }

    fn order_editor(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let presentation = self.document.read(cx).presentation().clone();
        let live_item = self.live.read(cx).snapshot().cursor.map(|c| c.item);
        let count = presentation.items.len();
        let mut list = div().flex().flex_col().gap_1();
        for (index, item) in presentation.items.iter().enumerate() {
            let selected = index == self.selected_item;
            let is_live = live_item == Some(index);
            let ghost = item.name.clone();
            list = list.child(
                div()
                    .id(ElementId::Name(format!("prep-order-{index}").into()))
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .bg(theme::deep_navy())
                    .border_color(if selected {
                        theme::preview_blue()
                    } else {
                        theme::line()
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_item = index;
                        cx.notify();
                    }))
                    .on_drag(ItemDrag { from: index }, move |_, _, _, cx| {
                        let label = ghost.clone();
                        cx.new(|_| ItemGhost(label))
                    })
                    .drag_over::<ItemDrag>(|style, _, _, _| {
                        style.border_color(theme::preview_blue())
                    })
                    .on_drop(cx.listener(move |this, drag: &ItemDrag, _, cx| {
                        let from = drag.from;
                        this.document
                            .update(cx, |d, cx| d.move_item(from, index, cx));
                        this.selected_item = index;
                    }))
                    .child(
                        div()
                            .text_color(theme::slate())
                            .cursor_grab()
                            .child("\u{2807}"),
                    )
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
                    .children(is_live.then(live_badge))
                    .child(small_button(
                        ElementId::Name(format!("up-{index}").into()),
                        "\u{25b2}",
                        index > 0,
                        cx,
                        move |this, cx| {
                            this.document
                                .update(cx, |d, cx| d.move_item(index, index - 1, cx));
                            this.selected_item = index - 1;
                        },
                    ))
                    .child(small_button(
                        ElementId::Name(format!("down-{index}").into()),
                        "\u{25bc}",
                        index + 1 < count,
                        cx,
                        move |this, cx| {
                            this.document
                                .update(cx, |d, cx| d.move_item(index, index + 1, cx));
                            this.selected_item = index + 1;
                        },
                    ))
                    .child(small_button(
                        ElementId::Name(format!("remove-{index}").into()),
                        "\u{00d7}",
                        !is_live,
                        cx,
                        move |this, cx| {
                            this.document.update(cx, |d, cx| d.remove_item(index, cx));
                        },
                    )),
            );
        }
        let message = self.document.read(cx).message().map(str::to_string);
        div()
            .id("prep-order")
            .w(px(ORDER_WIDTH))
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .border_r_1()
            .border_color(theme::line())
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(caption("Service order"))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme::mist())
                            .child("Drag to reorder"),
                    ),
            )
            .child(list)
            .child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme::line())
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(text_button(
                        "add-song",
                        "+ Song from copied words",
                        cx,
                        |this, cx| this.add_song_from_clipboard(cx),
                    ))
                    .child(text_button("add-slides", "+ Slides", cx, |this, cx| {
                        let after = Some(this.selected_item);
                        if let Some(at) = this.document.update(cx, |d, cx| d.add_slides(after, cx))
                        {
                            this.selected_item = at;
                        }
                    })),
            )
            .child(div().text_size(px(12.0)).text_color(theme::mist()).child(
                "To add a song, copy its words (from a web page, a document or an email) \
                         and press \u{201c}+ Song from copied words\u{201d}. Lines such as \
                         \u{201c}Verse 2\u{201d} or \u{201c}Chorus\u{201d} name the parts; a blank \
                         line starts a new part.",
            ))
            .children(message.map(|m| {
                div()
                    .text_size(px(12.0))
                    .text_color(theme::gold_light())
                    .child(m)
            }))
    }

    fn item_editor(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let presentation = self.document.read(cx).presentation().clone();
        let index = self.selected_item;
        let mut col = div()
            .id("item-editor")
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_5()
            .p_5()
            .overflow_y_scroll();
        let Some(item) = presentation.items.get(index) else {
            return col.child(
                div()
                    .text_color(theme::mist())
                    .child("Add a song or slides to start the service order."),
            );
        };
        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme::mist())
                        .child(item_kind(item)),
                )
                .child(
                    div()
                        .text_size(px(22.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(item.name.clone()),
                ),
        );
        match &item.song {
            Some(song) => col.child(self.song_editor(item, song, index, cx)),
            None => col
                .child(
                    div()
                        .text_color(theme::mist())
                        .child("Editing these slides comes with the slide builder."),
                )
                .child(slide_strip(item)),
        }
    }

    fn song_editor(&self, item: &Item, song: &Song, index: usize, cx: &mut Context<Self>) -> Div {
        let mut words = div().flex().flex_col().gap_3();
        for part in &song.parts {
            words = words.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::mist())
                            .child(part.name.clone()),
                    )
                    .child(
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(theme::deep_navy())
                            .border_1()
                            .border_color(theme::line())
                            .line_height(px(22.0))
                            .children(part.lines().into_iter().map(|l| div().child(l.to_string()))),
                    ),
            );
        }
        let mut lines = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(140.0)).child("Lines per slide"));
        for n in Song::MIN_LINES..=Song::MAX_LINES {
            let on = song.lines_per_slide == n;
            lines = lines.child(
                div()
                    .id(ElementId::Name(format!("lines-{n}").into()))
                    .size(px(34.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .border_1()
                    .border_color(theme::line_strong())
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .when(on, |d| {
                        d.bg(theme::soft_white()).text_color(theme::midnight_navy())
                    })
                    .when(!on, |d| {
                        d.bg(theme::raised())
                            .hover(|s| s.border_color(theme::mist()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.document
                            .update(cx, |d, cx| d.song_set_lines(index, n, cx));
                    }))
                    .child(format!("{n}")),
            );
        }
        let background = song
            .background
            .as_ref()
            .map(|b| crate::operator::short(&b.path))
            .unwrap_or_else(|| "None. Open a video in Media, then \u{201c}Keep on this slide\u{201d} while the song is live.".into());
        div()
            .flex()
            .flex_wrap()
            .gap_8()
            .child(
                div()
                    .flex_1()
                    .min_w(px(320.0))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(caption("Words"))
                            .child(text_button(
                                "replace-words",
                                "Replace with copied words",
                                cx,
                                move |this, cx| this.replace_words_from_clipboard(index, cx),
                            )),
                    )
                    .child(words),
            )
            .child(
                div()
                    .w(px(420.0))
                    .flex()
                    .flex_col()
                    .gap_5()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(caption("Arrangement"))
                            .child(self.arrangement_strip(item, index, false, cx)),
                    )
                    .child(lines)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(caption("Background"))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(theme::mist())
                                    .child(background),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(caption("Slides this makes"))
                            .child(slide_strip(item)),
                    ),
            )
    }

    fn add_song_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let text = clipboard_text(cx);
        let Some(parsed) = Song::from_text(&text) else {
            self.document.update(cx, |d, cx| {
                d.set_message(
                    "Copy a song's words first: the clipboard has no text.".into(),
                    cx,
                )
            });
            return;
        };
        let name = parsed
            .title
            .or_else(|| {
                parsed
                    .song
                    .parts
                    .first()
                    .and_then(|p| p.lines().first().map(|l| l.to_string()))
            })
            .unwrap_or_else(|| "New song".into());
        let after =
            (!self.document.read(cx).presentation().items.is_empty()).then_some(self.selected_item);
        if let Some(at) = self
            .document
            .update(cx, |d, cx| d.add_song(after, name, parsed.song, cx))
        {
            self.selected_item = at;
        }
    }

    fn replace_words_from_clipboard(&mut self, index: usize, cx: &mut Context<Self>) {
        let text = clipboard_text(cx);
        match Song::from_text(&text) {
            Some(parsed) => self
                .document
                .update(cx, |d, cx| d.song_set_words(index, parsed.song.parts, cx)),
            None => self.document.update(cx, |d, cx| {
                d.set_message("The clipboard has no words to use.".into(), cx)
            }),
        }
    }
}

fn clipboard_text(cx: &mut Context<OperatorWindow>) -> String {
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default()
}

/// The item's slides as small thumbnails.
fn slide_strip(item: &Item) -> Div {
    let thumb = size(px(SMALL_THUMB), px(SMALL_THUMB / slide::ASPECT));
    div().flex().flex_wrap().gap_2().children(
        item.slides
            .iter()
            .map(|s| slide::canvas(&s.elements, thumb).rounded_sm()),
    )
}

fn small_button(
    id: ElementId,
    label: &'static str,
    enabled: bool,
    cx: &mut Context<OperatorWindow>,
    run: impl Fn(&mut OperatorWindow, &mut Context<OperatorWindow>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .text_size(px(12.0))
        .when(enabled, |d| {
            d.text_color(theme::mist())
                .cursor_pointer()
                .hover(|s| s.bg(theme::raised()).text_color(theme::soft_white()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    run(this, cx);
                    cx.notify();
                }))
        })
        .when(!enabled, |d| d.text_color(theme::line_strong()))
        .child(label)
}

fn text_button(
    id: &'static str,
    label: &'static str,
    cx: &mut Context<OperatorWindow>,
    run: impl Fn(&mut OperatorWindow, &mut Context<OperatorWindow>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .py(px(7.0))
        .rounded_md()
        .bg(theme::raised())
        .border_1()
        .border_color(theme::line_strong())
        .text_size(px(12.0))
        .cursor_pointer()
        .hover(|s| s.border_color(theme::mist()))
        .on_click(cx.listener(move |this, _, _, cx| {
            run(this, cx);
            cx.notify();
        }))
        .child(label)
}
