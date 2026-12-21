//! The Prepare screen: build the run of show and edit each presentation:
//! its name and words, and for songs the arrangement and lines per slide.

use gpui::{
    Context, Div, ElementId, FontWeight, Render, Stateful, Window, div, prelude::*, px, size,
};
use lucerna_core::{Item, Song, SongPart};

use crate::{
    operator::OperatorWindow,
    present::{caption, item_kind, live_badge},
    slide,
    text_edit::EditorEvent,
    theme,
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

/// The words of an item as the words editor shows them.
fn editor_text(item: &Item) -> String {
    match &item.song {
        Some(song) => song.to_text(),
        None => item.slides_text(),
    }
}

impl OperatorWindow {
    /// Puts the selected item into the name and words boxes when the
    /// selection changes, and refreshes them from the item when the
    /// operator isn't typing in them.
    pub(crate) fn sync_editors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let presentation = self.document.read(cx).presentation().clone();
        let Some(item) = presentation.items.get(self.selected_item) else {
            self.editing_item = None;
            return;
        };
        let switched = self.editing_item != Some(item.id);
        if switched {
            if self.words_pending {
                self.apply_words(cx);
            }
            self.editing_item = Some(item.id);
            self.lines_menu_open = false;
        }
        let name = item.name.clone();
        let words = editor_text(item);
        self.name_editor.update(cx, |e, cx| {
            if switched || !e.is_focused(window) {
                e.set_text(&name, cx);
            }
        });
        let pending = self.words_pending;
        self.words_editor.update(cx, |e, cx| {
            if switched || (!e.is_focused(window) && !pending) {
                e.set_text(&words, cx);
            }
        });
    }

    /// Where the item the boxes hold is now, if it still exists.
    fn editing_index(&self, cx: &Context<Self>) -> Option<usize> {
        let id = self.editing_item?;
        self.document
            .read(cx)
            .presentation()
            .items
            .iter()
            .position(|item| item.id == id)
    }

    pub(crate) fn name_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        let Some(index) = self.editing_index(cx) else {
            return;
        };
        if event == EditorEvent::Changed {
            let name = self.name_editor.read(cx).text().to_string();
            self.document
                .update(cx, |d, cx| d.rename_item(index, &name, cx));
        }
        cx.notify();
    }

    pub(crate) fn words_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        let Some(index) = self.editing_index(cx) else {
            return;
        };
        match event {
            EditorEvent::Changed => {
                let live_item = self.live.read(cx).snapshot().cursor.map(|c| c.item);
                if live_item == Some(index) {
                    self.words_pending = true;
                } else {
                    self.apply_words(cx);
                }
            }
            EditorEvent::Done | EditorEvent::Left => {
                if self.words_pending {
                    self.apply_words(cx);
                }
            }
        }
        cx.notify();
    }

    /// Sends the words box to the item.
    fn apply_words(&mut self, cx: &mut Context<Self>) {
        self.words_pending = false;
        let Some(index) = self.editing_index(cx) else {
            return;
        };
        let text = self.words_editor.read(cx).text().to_string();
        let is_song = self.document.read(cx).presentation().items[index]
            .song
            .is_some();
        self.document.update(cx, |d, cx| {
            if is_song {
                d.song_set_text(index, &text, cx);
            } else {
                d.item_set_text(index, &text, cx);
            }
        });
    }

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
                    .child(caption("Run of show"))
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
                    .child(text_button("add-song", "+ Song", cx, |this, cx| {
                        let after = (!this.document.read(cx).presentation().items.is_empty())
                            .then_some(this.selected_item);
                        let song = Song::new(vec![SongPart::new("Verse 1", "")]);
                        if let Some(at) = this
                            .document
                            .update(cx, |d, cx| d.add_song(after, "New song".into(), song, cx))
                        {
                            this.selected_item = at;
                        }
                    }))
                    .child(text_button(
                        "add-slides",
                        "+ Presentation",
                        cx,
                        |this, cx| {
                            let after = Some(this.selected_item);
                            if let Some(at) =
                                this.document.update(cx, |d, cx| d.add_slides(after, cx))
                            {
                                this.selected_item = at;
                            }
                        },
                    )),
            )
            .child(
                div().text_size(px(12.0)).text_color(theme::mist()).child(
                    "Add a song or a presentation, then type or paste its words on the right.",
                ),
            )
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
        let col = div()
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
                    .child("Add a song or a presentation to start the run of show."),
            );
        };
        let is_live = self.live.read(cx).snapshot().cursor.map(|c| c.item) == Some(index);
        let help = if item.song.is_some() {
            "Put each part\u{2019}s name in square brackets on its own line, such as \
             [Chorus]. Each line here is a line on the slide. A blank line inside a part \
             starts a new slide there."
        } else {
            "Each line here is a line on the slide. A blank line starts the next slide."
        };
        let words = div()
            .flex_1()
            .min_w(px(320.0))
            .flex()
            .flex_col()
            .gap_2()
            .child(caption("Words"))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::mist())
                    .child(help),
            )
            .children(is_live.then(|| {
                div()
                    .text_size(px(12.0))
                    .text_color(theme::gold_light())
                    .child(if self.words_pending {
                        "Live: your changes go to the screens when you leave the box (Esc)."
                    } else {
                        "Live: changes go to the screens when you leave the box (Esc)."
                    })
            }))
            .child(self.words_editor.clone());
        let side = match &item.song {
            Some(song) => self.song_settings(item, song, index, cx),
            None => div()
                .w(px(420.0))
                .flex()
                .flex_col()
                .gap_2()
                .child(caption("Slides this makes"))
                .child(slide_strip(item)),
        };
        col.child(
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
                .child(div().max_w(px(520.0)).child(self.name_editor.clone())),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_start()
                .gap_8()
                .child(words)
                .child(side),
        )
    }

    fn song_settings(&self, item: &Item, song: &Song, index: usize, cx: &mut Context<Self>) -> Div {
        let background = song
            .background
            .as_ref()
            .map(|b| crate::operator::short(&b.path))
            .unwrap_or_else(|| {
                "None. Open a video in Media, then \u{201c}Keep on this slide\u{201d} while \
                 the song is live."
                    .into()
            });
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
            .child(self.lines_dropdown(song, index, cx))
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
            )
    }

    /// "Lines per slide" with a list of 1 to 4.
    fn lines_dropdown(&self, song: &Song, index: usize, cx: &mut Context<Self>) -> Div {
        let current = song.lines_per_slide;
        let label = |n: u8| {
            if n == 1 {
                "1 line".to_string()
            } else {
                format!("{n} lines")
            }
        };
        let button = div()
            .id("lines-button")
            .w(px(130.0))
            .px_3()
            .py(px(7.0))
            .flex()
            .justify_between()
            .rounded_md()
            .bg(theme::raised())
            .border_1()
            .border_color(if self.lines_menu_open {
                theme::preview_blue()
            } else {
                theme::line_strong()
            })
            .cursor_pointer()
            .hover(|s| s.border_color(theme::mist()))
            .on_click(cx.listener(|this, _, _, cx| {
                this.lines_menu_open = !this.lines_menu_open;
                cx.notify();
            }))
            .child(label(current))
            .child(div().text_color(theme::mist()).child("\u{25be}"));
        let mut holder = div().relative().child(button);
        if self.lines_menu_open {
            let mut menu = div()
                .id("lines-menu")
                .absolute()
                .top(px(38.0))
                .left_0()
                .w(px(130.0))
                .py_1()
                .rounded_md()
                .bg(theme::raised())
                .border_1()
                .border_color(theme::line_strong())
                .shadow_lg()
                .occlude();
            for n in Song::MIN_LINES..=Song::MAX_LINES {
                let on = n == current;
                menu = menu.child(
                    div()
                        .id(ElementId::Name(format!("lines-{n}").into()))
                        .px_3()
                        .py_1()
                        .cursor_pointer()
                        .when(on, |d| d.text_color(theme::preview_blue()))
                        .hover(|s| s.bg(theme::line()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.lines_menu_open = false;
                            this.document
                                .update(cx, |d, cx| d.song_set_lines(index, n, cx));
                            cx.notify();
                        }))
                        .child(label(n)),
                );
            }
            holder = holder.child(gpui::deferred(menu).with_priority(1));
        }
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(div().w(px(120.0)).child("Lines per slide"))
            .child(holder)
    }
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
