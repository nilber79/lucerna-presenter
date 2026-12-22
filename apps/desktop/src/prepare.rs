//! The Prepare screen: build the run of show and edit each presentation:
//! its name and words, and for songs the arrangement and lines per slide.

use gpui::{
    Context, Div, ElementId, Focusable, FontWeight, Render, Stateful, Window, div, prelude::*, px,
    size,
};
use lucerna_core::{Cursor, Item, MediaRef, Song, SongPart};

use crate::{
    docks::Dock,
    media_library::MediaDrag,
    operator::{OperatorWindow, video_tag},
    present::{caption, caption_info, info, item_kind, live_badge},
    slide,
    text_edit::EditorEvent,
    theme,
};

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
            // The boxes may not have reported leaving yet: keep what was
            // typed for the item they held.
            if let Some(index) = self.editing_index(cx) {
                self.save_library_copy(index, cx);
            }
            self.editing_item = Some(item.id);
            self.lines_menu_open = false;
        }
        let name = item.name.clone();
        let words = editor_text(item);
        let tags = item.tags.join(", ");
        self.tags_editor.update(cx, |e, cx| {
            if switched || !e.is_focused(window) {
                e.set_text(&tags, cx);
            }
        });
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
        match event {
            EditorEvent::Changed => {
                let name = self.name_editor.read(cx).text().to_string();
                self.document
                    .update(cx, |d, cx| d.rename_item(index, &name, cx));
            }
            EditorEvent::Done | EditorEvent::Left => self.save_library_copy(index, cx),
        }
        cx.notify();
    }

    pub(crate) fn tags_event(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.editing_index(cx) else {
            return;
        };
        // Tags reach the run of show as they are typed, like the name: the
        // box is refilled from the item once it loses the keyboard, which
        // can happen before it reports leaving.
        let tags = self.tags_editor.read(cx).text().to_string();
        self.document
            .update(cx, |d, cx| d.set_tags(index, &tags, cx));
        self.save_library_copy(index, cx);
        cx.notify();
    }

    /// Saves item `index` back to the library, if it came from there.
    pub(crate) fn save_library_copy(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.document.read(cx).in_library(index) {
            self.document
                .update(cx, |d, cx| d.save_to_library(index, cx));
        }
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
                self.save_library_copy(index, cx);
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
            .child(if self.show_library {
                self.library_panel(cx)
            } else if self.show_media {
                self.media_panel(cx)
            } else {
                self.order_editor(cx)
            })
            .child(self.dock_edge(Dock::PrepareLeft, cx))
            .child(
                if self
                    .design
                    .as_ref()
                    .is_some_and(|d| d.cursor.item == self.selected_item)
                {
                    self.design_editor(cx)
                } else {
                    self.item_editor(cx)
                },
            )
    }

    fn order_editor(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let presentation = self.document.read(cx).presentation().clone();
        let live_item = self.live.read(cx).snapshot().cursor.map(|c| c.item);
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
            .w(px(self.dock_width(Dock::PrepareLeft, cx)))
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .border_r_1()
            .border_color(theme::line())
            .overflow_y_scroll()
            .child(self.left_tabs(cx))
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
                            this.document.update(cx, |d, cx| d.save_to_library(at, cx));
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
                                this.document.update(cx, |d, cx| d.save_to_library(at, cx));
                            }
                        },
                    ))
                    .child(text_button(
                        "add-pictures",
                        "+ From pictures\u{2026}",
                        cx,
                        |this, cx| this.add_picture_folder(cx),
                    ))
                    .child(div().flex().items_center().child(info(
                        "add-info",
                        "Add a song or a presentation, then type or paste its words on the \
                         right. New ones go into the library too, so you can use them again. \
                         \u{201c}From pictures\u{201d} makes a slide of each picture in a \
                         folder (SLIDE1.png, SLIDE2.png\u{2026}); when a picture file changes, \
                         its slide shows the new picture.",
                    ))),
            )
            .children(message.map(|m| {
                div()
                    .text_size(px(12.0))
                    .text_color(theme::gold_light())
                    .child(m)
            }))
    }

    /// Asks for a folder and adds a presentation of its pictures.
    fn add_picture_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Make slides from the pictures in".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(folder) = paths.into_iter().next()
            {
                let pictures = crate::picture_watch::pictures_in(&folder);
                let name = folder
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Pictures".into());
                let _ = this.update(cx, |this, cx| {
                    let after = (!this.document.read(cx).presentation().items.is_empty())
                        .then_some(this.selected_item);
                    if pictures.is_empty() {
                        return;
                    }
                    if let Some(at) = this
                        .document
                        .update(cx, |d, cx| d.add_picture_slides(after, name, pictures, cx))
                    {
                        this.selected_item = at;
                    }
                    cx.notify();
                });
            }
        })
        .detach();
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
            "Each line here is a line on the slide. A blank line starts the next slide. \
             These are each slide's first text box: click a slide on the right to design \
             it, with more text boxes, pictures, shapes and colors."
        };
        let words = div()
            .flex_1()
            .min_w(px(320.0))
            .flex()
            .flex_col()
            .gap_2()
            .child(caption_info("Words", "words-info", help))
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
                .child(caption("Slides"))
                .child(self.slide_strip(item, index, cx)),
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
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_3()
                        .child(div().w(px(420.0)).child(self.name_editor.clone()))
                        .child(div().w(px(300.0)).child(self.tags_editor.clone())),
                )
                .child(self.library_status(index, cx)),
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

    /// Whether the item is in the library, or a button to put it there.
    fn library_status(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let linked = self.document.read(cx).in_library(index);
        let row = div().flex().items_center().gap_3().text_size(px(12.0));
        if linked {
            row.child(div().text_color(theme::mist()).child("In the library"))
                .child(info(
                    "library-info",
                    "Changes to the name, tags, words and lines per slide are saved to the library too. The arrangement and background stay with this run of show.",
                ))
        } else {
            row.child(
                div()
                    .text_color(theme::mist())
                    .child("Only in this run of show."),
            )
            .child(text_button(
                "save-library",
                "Save to library",
                cx,
                move |this, cx| {
                    this.document
                        .update(cx, |d, cx| d.save_to_library(index, cx));
                },
            ))
        }
    }

    fn song_settings(&self, item: &Item, song: &Song, index: usize, cx: &mut Context<Self>) -> Div {
        let background = song
            .background
            .as_ref()
            .map(|b| crate::operator::short(&b.path))
            .unwrap_or_else(|| "None".into());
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
            .child(self.song_design(song, index, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(caption_info(
                        "Background",
                        "song-background-info",
                        "Pick a video in Media and choose \u{201c}Background for\u{201d} this song.",
                    ))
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
                    .child(caption("Slides"))
                    .child(self.slide_strip(item, index, cx)),
            )
    }

    /// The template the song's slides are made in.
    fn song_design(&self, song: &Song, index: usize, cx: &mut Context<Self>) -> Div {
        let current = song.template.as_ref().map(|t| t.name.clone());
        let names: Vec<String> = self
            .document
            .read(cx)
            .templates()
            .iter()
            .map(|t| t.name.clone())
            .collect();
        let choice = |id: String, label: String, on: bool| {
            div()
                .id(ElementId::Name(id.into()))
                .px(px(8.0))
                .py(px(3.0))
                .rounded_sm()
                .border_1()
                .border_color(if on {
                    theme::warm_gold()
                } else {
                    theme::line_strong()
                })
                .when(on, |d| d.bg(theme::warm_gold()).text_color(theme::ink()))
                .text_size(px(12.0))
                .cursor_pointer()
                .child(label)
        };
        let mut row = div().flex().flex_wrap().gap_1().child(
            choice("song-tpl-none".into(), "Plain".into(), current.is_none()).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.document
                        .update(cx, |d, cx| d.set_song_template(index, None, cx))
                }),
            ),
        );
        for (i, name) in names.into_iter().enumerate() {
            let on = current.as_deref() == Some(name.as_str());
            let pick = name.clone();
            row = row.child(
                choice(format!("song-tpl-{i}"), name, on).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let name = pick.clone();
                        this.document
                            .update(cx, |d, cx| d.set_song_template(index, Some(&name), cx))
                    },
                )),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(caption_info(
                "Design",
                "song-design-info",
                "Make every slide of the song in a template: the words go into its \
                 \u{201c}Words\u{201d} placeholder. Make templates in a presentation's \
                 slide editor.",
            ))
            .child(row)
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
                            this.save_library_copy(index, cx);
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

impl OperatorWindow {
    /// "Run of show" and "Library" tabs at the top of Prepare's left column.
    fn left_tabs(&self, cx: &mut Context<Self>) -> Div {
        let count = self.document.read(cx).presentation().items.len();
        let library = self.document.read(cx).library().len();
        let tab = |id: &'static str, label: String, on: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .flex_1()
                .py_2()
                .flex()
                .justify_center()
                .rounded_md()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .when(on, |d| d.bg(theme::line()).text_color(theme::soft_white()))
                .when(!on, |d| {
                    d.text_color(theme::mist())
                        .hover(|s| s.text_color(theme::soft_white()))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.show_library = id == "tab-library";
                    this.show_media = id == "tab-media";
                    if this.show_library {
                        this.document.update(cx, |d, cx| d.reload_library(cx));
                    }
                    cx.notify();
                }))
                .child(label)
        };
        div()
            .flex()
            .gap_1()
            .p_1()
            .rounded_lg()
            .bg(theme::deep_navy())
            .child(tab(
                "tab-order",
                format!("Run of show \u{00b7} {count}"),
                !self.show_library && !self.show_media,
                cx,
            ))
            .child(tab(
                "tab-library",
                format!("Library \u{00b7} {library}"),
                self.show_library,
                cx,
            ))
            .child(tab("tab-media", "Media".into(), self.show_media, cx))
    }

    /// The media picker, to drag videos and images onto slides.
    fn media_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("prep-media")
            .w(px(self.dock_width(Dock::PrepareLeft, cx)))
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .border_r_1()
            .border_color(theme::line())
            .overflow_y_scroll()
            .child(self.left_tabs(cx))
            .child(self.media_picker(cx))
    }

    /// The item's slides, each showing a still of its background, and each a
    /// place to drop a video or image from the media picker.
    fn slide_strip(&self, item: &Item, index: usize, cx: &mut Context<Self>) -> Div {
        let thumb = size(px(SMALL_THUMB), px(SMALL_THUMB / slide::ASPECT));
        let mut strip = div().flex().flex_wrap().gap_2();
        let designable = item.song.is_none();
        for (slide_index, s) in item.slides.iter().enumerate() {
            let backdrop = self.slide_backdrop(s, cx);
            let cursor = Cursor::new(index, slide_index);
            strip = strip.child(
                div()
                    .id(ElementId::Name(
                        format!("strip-{index}-{slide_index}").into(),
                    ))
                    .when(designable, |d| {
                        d.cursor_pointer()
                            .hover(|d| d.border_color(theme::gold_light()))
                            .tooltip(|_, cx| {
                                crate::present::tooltip_view(
                                    "Click to design this slide".into(),
                                    cx,
                                )
                            })
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.open_design(cursor, cx)),
                            )
                    })
                    .p(px(2.0))
                    .rounded_md()
                    .border_1()
                    .border_color(theme::midnight_navy())
                    .drag_over::<MediaDrag>(|style, _, _, _| {
                        style
                            .border_color(theme::preview_blue())
                            .bg(theme::preview_blue())
                    })
                    .on_drop(cx.listener(move |this, drag: &MediaDrag, _, cx| {
                        let media = MediaRef::looping(drag.path.to_string_lossy());
                        this.document
                            .update(cx, |d, cx| d.set_background(cursor, media, cx));
                        cx.notify();
                    }))
                    .child(
                        slide::canvas_with_video(&s.elements, s.fill, backdrop, thumb)
                            .rounded_sm()
                            .children(s.background.as_ref().map(|b| video_tag(&b.path)))
                            .children(s.background.is_some().then(|| {
                                remove_media(
                                    format!("strip-remove-{index}-{slide_index}"),
                                    item.song.is_some(),
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.document
                                            .update(cx, |d, cx| d.remove_background(cursor, cx));
                                    },
                                ))
                            })),
                    ),
            );
        }
        strip
    }

    /// The library: search, filter by kind, and add to the run of show.
    pub(crate) fn library_tags_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        let Some(path) = self.editing_library_tags.clone() else {
            return;
        };
        let text = self.library_tags_editor.read(cx).text().to_string();
        self.document
            .update(cx, |d, cx| d.set_library_tags(&path, &text, cx));
        if matches!(event, EditorEvent::Done | EditorEvent::Left) {
            self.editing_library_tags = None;
        }
        cx.notify();
    }

    fn library_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let query = self.search_editor.read(cx).text().to_string();
        let kind = self.library_kind;
        let entries: Vec<_> = self
            .document
            .read(cx)
            .library()
            .iter()
            .filter(|e| kind.is_none_or(|k| e.kind == k))
            .filter(|e| e.matches(&query))
            .cloned()
            .collect();
        let mut filters = div().flex().gap_2();
        for (label, value) in [
            ("All", None),
            ("Songs", Some("Song")),
            ("Presentations", Some("Presentation")),
        ] {
            let on = kind == value;
            filters = filters.child(
                div()
                    .id(ElementId::Name(format!("filter-{label}").into()))
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .border_1()
                    .text_size(px(12.0))
                    .cursor_pointer()
                    .when(on, |d| {
                        d.bg(theme::soft_white())
                            .text_color(theme::midnight_navy())
                            .border_color(theme::soft_white())
                    })
                    .when(!on, |d| {
                        d.border_color(theme::line_strong())
                            .text_color(theme::mist())
                            .hover(|s| s.border_color(theme::mist()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.library_kind = value;
                        cx.notify();
                    }))
                    .child(label),
            );
        }
        let mut list = div().flex().flex_col().gap_1();
        if entries.is_empty() {
            list = list.child(
                div()
                    .py_3()
                    .text_size(px(12.0))
                    .text_color(theme::mist())
                    .child(if query.trim().is_empty() && kind.is_none() {
                        "The library is empty. Songs and presentations you add to a run of \
                         show are saved here, so you can use them again."
                    } else {
                        "Nothing matches."
                    }),
            );
        }
        for (n, entry) in entries.into_iter().enumerate() {
            let path = entry.path.clone();
            let tag_path = entry.path.clone();
            let tags_text = entry.tags.join(", ");
            let editing_tags = self.editing_library_tags.as_ref() == Some(&entry.path);
            let mut detail = entry.kind.to_string();
            if entry.tags.is_empty() {
                detail = format!("{detail} \u{00b7} add tags");
            } else {
                detail = format!("{detail} \u{00b7} {}", entry.tags.join(", "));
            }
            list = list.child(
                div()
                    .id(ElementId::Name(format!("lib-{n}").into()))
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(theme::line())
                    .bg(theme::deep_navy())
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
                                    .child(entry.name.clone()),
                            )
                            .child(if editing_tags {
                                div()
                                    .pt_1()
                                    .child(self.library_tags_editor.clone())
                                    .into_any_element()
                            } else {
                                div()
                                    .id(ElementId::Name(format!("lib-tags-{n}").into()))
                                    .text_size(px(12.0))
                                    .text_color(theme::mist())
                                    .truncate()
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(theme::soft_white()))
                                    .tooltip(|_, cx| {
                                        crate::present::tooltip_view(
                                            "Click to change its tags".into(),
                                            cx,
                                        )
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.editing_library_tags = Some(tag_path.clone());
                                        let text = tags_text.clone();
                                        this.library_tags_editor
                                            .update(cx, |e, cx| e.set_text(&text, cx));
                                        let handle =
                                            this.library_tags_editor.read(cx).focus_handle(cx);
                                        window.focus(&handle, cx);
                                        cx.notify();
                                    }))
                                    .child(detail)
                                    .into_any_element()
                            })
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(theme::slate())
                                    .truncate()
                                    .child(entry.first_line.clone()),
                            ),
                    )
                    .child(
                        div()
                            .id(ElementId::Name(format!("lib-add-{n}").into()))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(theme::raised())
                            .border_1()
                            .border_color(theme::line_strong())
                            .text_size(px(12.0))
                            .cursor_pointer()
                            .hover(|s| s.border_color(theme::mist()))
                            .tooltip(|_, cx| {
                                crate::present::tooltip_view(
                                    "Add a copy to the run of show, after the selected item".into(),
                                    cx,
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let after =
                                    (!this.document.read(cx).presentation().items.is_empty())
                                        .then_some(this.selected_item);
                                if let Some(at) = this
                                    .document
                                    .update(cx, |d, cx| d.add_from_library(after, &path, cx))
                                {
                                    this.selected_item = at;
                                }
                                cx.notify();
                            }))
                            .child("Add"),
                    ),
            );
        }
        let message = self.document.read(cx).message().map(str::to_string);
        div()
            .id("prep-library")
            .w(px(self.dock_width(Dock::PrepareLeft, cx)))
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .border_r_1()
            .border_color(theme::line())
            .overflow_y_scroll()
            .child(self.left_tabs(cx))
            .child(self.search_editor.clone())
            .child(filters)
            .child(list)
            .children(message.map(|m| {
                div()
                    .text_size(px(12.0))
                    .text_color(theme::gold_light())
                    .child(m)
            }))
    }
}

/// The × on a thumbnail that takes its video or image off again.
fn remove_media(id: String, song: bool) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .absolute()
        .top(px(4.0))
        .right(px(4.0))
        .size(px(18.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .bg(theme::midnight_navy())
        .text_size(px(12.0))
        .text_color(theme::soft_white())
        .cursor_pointer()
        .hover(|s| s.bg(theme::warm_gold()).text_color(theme::ink()))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .tooltip(move |_, cx| {
            crate::present::tooltip_view(
                if song {
                    "Remove the background from this song"
                } else {
                    "Remove the background from this slide"
                }
                .into(),
                cx,
            )
        })
        .child("\u{00d7}")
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
