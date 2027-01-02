//! The Prepare screen: the run of show, the library or the media files on
//! the left, and what is being edited on the right, as slides in the
//! designer or as words.

use crate::language::{t, tf};
use gpui::{Context, Div, ElementId, FontWeight, Stateful, Window, div, prelude::*, px, size};
use lucerna_core::{Credits, Cursor, Item, ItemKind, Song};

use crate::{
    design_pages::{for_messages, template_key},
    docks::Dock,
    document::Bench,
    operator::OperatorWindow,
    present::tooltip_view,
    run_list::{Ghost, LibraryDrag, TemplateDrag},
    scrollbar::Scrolls,
    slide,
    text_edit::EditorEvent,
    theme,
    ui::{
        Field, choice, context_line, context_row, detail, heading, icon_button, pill, push_button,
        search_box, tab, tab_row,
    },
};

/// What Prepare's left side shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum LeftTab {
    #[default]
    RunOfShow,
    Library,
    Media,
    Templates,
}

/// The words of an item as the words editor shows them.
fn editor_text(item: &Item, chords: bool) -> String {
    match &item.song {
        Some(song) if chords => song.to_chart(),
        Some(song) => song.to_text(),
        None => item.slides_text(),
    }
}

impl OperatorWindow {
    /// Keeps the designer and the words and notes boxes on the item being
    /// edited. The boxes are refilled from the item while the operator
    /// isn't typing in them.
    pub(crate) fn sync_editors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.work_item();
        let presentation = self.work().read(cx).presentation().clone();
        let Some(item) = presentation.items.get(index) else {
            self.editing_item = None;
            self.design = None;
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
        }
        self.read_fonts(cx);
        let count = item.slides.len();
        let at = self.design.as_ref().map(|d| d.cursor);
        if count == 0 {
            self.design = None;
        } else if at.is_none_or(|c| c.item != index || c.slide >= count) {
            let slide = at
                .filter(|c| c.item == index)
                .map_or(0, |c| c.slide.min(count - 1));
            self.open_design(Cursor::new(index, slide), cx);
        }
        let words = editor_text(item, self.typing_chords(cx));
        let pending = self.words_pending;
        let chords = item.song.is_some() && self.typing_chords(cx);
        self.words_editor.update(cx, |e, cx| {
            // A chord inside a word would make it look wrong.
            e.mark_spelling(!chords);
            if switched || (!e.is_focused(window) && !pending) {
                e.set_text(&words, cx);
            }
        });
        if let Some(cursor) = self.design.as_ref().map(|d| d.cursor) {
            let now = Some((cursor, item.id));
            if self.notes_of != now {
                self.notes_of = now;
            } else if self.notes_editor.read(cx).is_focused(window) {
                return;
            }
            let notes = item.slides[cursor.slide].stage_notes.clone();
            self.notes_editor.update(cx, |e, cx| e.set_text(&notes, cx));
        }
    }

    /// Where the item the boxes hold is now, if it still exists.
    fn editing_index(&self, cx: &Context<Self>) -> Option<usize> {
        let id = self.editing_item?;
        self.work()
            .read(cx)
            .presentation()
            .items
            .iter()
            .position(|item| item.id == id)
    }

    /// Saves item `index` back to the library, if it came from there.
    pub(crate) fn save_library_copy(&mut self, index: usize, cx: &mut Context<Self>) {
        // The bench saves by itself.
        if !self.benching && self.document.read(cx).in_library(index) {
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
                if live_item == Some(index) && !self.benching {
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
            EditorEvent::Entered
            | EditorEvent::Up
            | EditorEvent::Down
            | EditorEvent::Tab(_)
            | EditorEvent::Back
            | EditorEvent::Forward
            | EditorEvent::Misspelled => {}
        }
        cx.notify();
    }

    /// Puts whatever is still being typed where it belongs.
    pub(crate) fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.field_event(EditorEvent::Done, cx);
        self.commit_typing(cx);
        self.commit_notes(cx);
        if self.words_pending {
            self.apply_words(cx);
        }
        if let Some(index) = self.editing_index(cx) {
            self.save_library_copy(index, cx);
        }
    }

    /// Sends the words box to the item.
    fn apply_words(&mut self, cx: &mut Context<Self>) {
        self.words_pending = false;
        let Some(index) = self.editing_index(cx) else {
            return;
        };
        let text = self.words_editor.read(cx).text().to_string();
        let chords = self.typing_chords(cx);
        self.work().clone().update(cx, |d, cx| {
            if d.presentation().items[index].song.is_some() && chords {
                d.song_set_chart(index, &text, cx);
            } else if d.presentation().items[index].song.is_some() {
                d.song_set_text(index, &text, cx);
            } else {
                d.item_set_text(index, &text, cx);
            }
        });
    }

    pub(crate) fn prepare(&self, cx: &mut Context<Self>) -> Div {
        let row = div().flex_1().min_h_0().flex();
        if self.designing_one(cx) {
            return row.child(self.editor(cx));
        }
        // Folded away it leaves the room to the slide. With nothing open
        // there is only the list to choose from.
        let nothing = self
            .work()
            .read(cx)
            .presentation()
            .items
            .get(self.work_item())
            .is_none();
        if self.settings.read(cx).get().prepare_left_hidden && !nothing {
            return row.child(self.editor(cx));
        }
        row.child(self.prepare_left(cx))
            .child(self.dock_edge(Dock::PrepareLeft, cx))
            .child(self.editor(cx))
    }

    // The left side.

    fn prepare_left(&self, cx: &mut Context<Self>) -> Div {
        let mut tabs = tab_row().mx_3();
        for (id, label, value) in [
            ("tab-order", t("Run of show"), LeftTab::RunOfShow),
            ("tab-library", t("Library"), LeftTab::Library),
            ("tab-media", t("Media"), LeftTab::Media),
            ("tab-templates", t("Templates"), LeftTab::Templates),
        ] {
            tabs = tabs.child(
                tab(id, None, label, self.left_tab == value)
                    .flex_auto()
                    .px_1()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.left_tab = value;
                        this.show_search.update(cx, |e, cx| e.set_text("", cx));
                        this.library_tag = None;
                        if value == LeftTab::Library {
                            this.document.update(cx, |d, cx| d.reload_library(cx));
                        }
                        cx.notify();
                    })),
            );
        }
        let tabs = tabs
            .rounded_md()
            .drag_over::<LibraryDrag>(|s, _, _, _| s.bg(theme::selected()))
            .on_drop(cx.listener(|this, drag: &LibraryDrag, _, cx| {
                let after = this.after_selected(cx);
                this.add_library_row(&drag.path, after, cx);
            }));
        let body = match self.left_tab {
            LeftTab::RunOfShow => {
                let list = div()
                    .id("prepare-rows")
                    .flex_1()
                    .min_h_0()
                    .scrolls("prepare-rows");
                if self.document.read(cx).is_closed() {
                    list.child(
                        div()
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(detail(t("No run of show is open.")))
                            .child(
                                push_button("prepare-open", None, t("Open or make one"), false)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_switcher(window, cx)
                                    })),
                            ),
                    )
                } else {
                    list.child(self.run_list(true, cx))
                }
            }
            LeftTab::Library => self.library_dock(false, cx),
            LeftTab::Templates => self.library_dock(true, cx),
            LeftTab::Media => self.media_picker(
                t("Drag a video, picture or sound onto a slide, or into the layers."),
                cx,
            ),
        };
        div()
            .w(px(self.dock_width(Dock::PrepareLeft, cx)))
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .py_3()
            .bg(theme::deep_navy())
            .border_r_1()
            .border_color(theme::line())
            .child(tabs)
            .children(
                (self.left_tab == LeftTab::RunOfShow && !self.document.read(cx).is_closed())
                    .then(|| self.run_list_title(cx)),
            )
            .child(body)
    }

    /// The library beside the run of show: click to edit, drag to add. With
    /// `templates`, the slide templates instead, to click or drag.
    fn library_dock(&self, templates: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let query = self.show_search.read(cx).text().to_string();
        let kind = self.library_kind;
        let tag = self.library_tag.clone();
        let document = self.document.read(cx);
        let entries: Vec<_> = document
            .library()
            .iter()
            .filter(|e| kind.is_none_or(|k| e.kind == k))
            .filter(|e| tag.as_ref().is_none_or(|t| e.tags.contains(t)))
            .filter(|e| e.matches(&query))
            .cloned()
            .collect();
        let tags: Vec<String> = if templates {
            let mut tags: Vec<String> = document
                .templates()
                .iter()
                .filter(|t| !for_messages(t))
                .flat_map(|t| self.design_tags(&template_key(&t.name), cx))
                .collect();
            tags.sort_by_key(|t| (t.to_lowercase(), t.clone()));
            tags.dedup_by_key(|t| t.to_lowercase());
            tags
        } else {
            document.all_tags().into_iter().map(|(t, _)| t).collect()
        };
        let open = self
            .benching
            .then(|| self.bench.read(cx).presentation().items.first())
            .flatten()
            .and_then(|i| i.library_id.clone());
        let kinds = [
            (t("Everything"), None),
            (t("Songs"), Some(t("Song"))),
            (t("Presentations"), Some(t("Presentation"))),
        ];
        let shown = kinds
            .iter()
            .find(|(_, k)| *k == kind)
            .map_or(t("Everything"), |(n, _)| *n);
        let kinds = kinds
            .into_iter()
            .map(|(name, kind)| {
                choice(name, move |this: &mut Self, _, _| {
                    this.library_kind = kind;
                })
            })
            .collect();
        let mut tag_choices = vec![choice(t("Any tag"), |this: &mut Self, _, _| {
            this.library_tag = None
        })];
        tag_choices.extend(tags.into_iter().map(|name| {
            choice(name.clone(), move |this: &mut Self, _, _| {
                this.library_tag = Some(name.clone())
            })
        }));
        let whole = self.dock_width(Dock::PrepareLeft, cx) - 24.0;
        let half = ((self.dock_width(Dock::PrepareLeft, cx) - 32.0) / 2.0).max(80.0);
        let mut list = div()
            .id("library-dock-list")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .px_2()
            .scrolls("library-dock-list");
        if templates {
            list = list.child(self.template_cards(&query, tag.as_deref(), cx));
        } else if entries.is_empty() {
            list = list.child(
                detail(if query.trim().is_empty() {
                    t("Nothing here yet. New songs and presentations are kept in the library.")
                } else {
                    t("Nothing matches.")
                })
                .w_full()
                .p_2(),
            );
        }
        for entry in entries.into_iter().filter(|_| !templates) {
            let on = open.as_ref() == Some(&entry.library_id);
            let group = format!("dock-group-{}", entry.path.display());
            let add = entry.path.clone();
            let (path, drag) = (
                entry.path.clone(),
                LibraryDrag {
                    path: entry.path.clone(),
                },
            );
            let ghost = entry.name.clone();
            let under = if entry.tags.is_empty() {
                entry.first_line.clone()
            } else {
                entry.tags.join(", ")
            };
            list = list.child(
                div()
                    .id(ElementId::Name(
                        format!("dock-{}", entry.path.display()).into(),
                    ))
                    .group(group.clone())
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(px(6.0))
                    .rounded_md()
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::raised())))
                    .on_click(cx.listener(move |this, _, _, cx| this.edit_library(&path, cx)))
                    .on_drag(drag, move |_, _, _, cx| {
                        let ghost = ghost.clone();
                        cx.new(|_| Ghost(ghost))
                    })
                    .child(crate::icons::icon("grip-vertical", 14.0, theme::slate()))
                    .child(crate::icons::icon(
                        if entry.kind == "Song" {
                            "music"
                        } else {
                            "file-text"
                        },
                        18.0,
                        theme::mist(),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(entry.name.clone()),
                            )
                            .child(detail(under).truncate()),
                    )
                    .children((!self.document.read(cx).is_closed()).then(|| {
                        div().invisible().group_hover(group, |s| s.visible()).child(
                            icon_button(
                                format!("dock-add-{}", add.display()),
                                "plus",
                                t("Add it to the run of show, below the selected row"),
                                false,
                                true,
                            )
                            .size(px(28.0))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let after = this.after_selected(cx);
                                    this.add_library_row(&add, after, cx);
                                },
                            )),
                        )
                    })),
            );
        }
        div()
            .id("library-dock")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(search_box(&self.show_search).flex_1())
                    .child(crate::present::info(
                        "library-dock-info",
                        if templates {
                            t("A template is how the words of a slide look: font, color, place and \
                             background. Click one to use it on the slide you are designing (a \
                             song takes it whole), or drag it onto a slide. Right-click for more.")
                        } else {
                            t("Click one to open and edit it. To add one to the run of show, use \
                             its + or drag it onto the tabs above.")
                        },
                    )),
            )
            .child(
                div()
                    .px_3()
                    .flex()
                    .gap_2()
                    .when(!templates, |d| {
                        d.child(self.dropdown("dock-kind", shown, half, kinds, cx))
                    })
                    .child(self.dropdown(
                        "dock-tag",
                        tag.unwrap_or_else(|| t("Any tag").into()),
                        if templates { whole } else { half },
                        tag_choices,
                        cx,
                    )),
            )
            .child(list)
    }

    /// The slide templates as pictures, to click or drag onto a slide.
    fn template_cards(&self, query: &str, tag: Option<&str>, cx: &mut Context<Self>) -> Div {
        let query = query.trim().to_lowercase();
        let templates: Vec<_> = self
            .document
            .read(cx)
            .templates()
            .iter()
            .filter(|t| !for_messages(t))
            .filter(|t| t.name.to_lowercase().contains(&query))
            .filter(|t| {
                let tags = self.design_tags(&template_key(&t.name), cx);
                tag.is_none_or(|tag| crate::library_screen::has_tag(&tags, tag))
            })
            .cloned()
            .collect();
        let now = self
            .design_item(cx)
            .and_then(|item| self.template_of(&item));
        let room = self.dock_width(Dock::PrepareLeft, cx) - 28.0;
        let columns = (room / 140.0).floor().max(1.0);
        let width = (room - 8.0 * (columns - 1.0)) / columns - 10.0;
        let mut grid = div().flex().flex_wrap().gap_2().px_1();
        if templates.is_empty() {
            grid = grid.child(
                detail(if query.is_empty() && tag.is_none() {
                    t(
                        "No templates yet. Design a slide, then choose \u{201c}Save this look as a \
                     new template\u{201d} in the template list at the top right.",
                    )
                } else {
                    t("Nothing matches.")
                })
                .w_full()
                .p_2(),
            );
        }
        for template in templates {
            let name = template.name.clone();
            let on = now.as_ref() == Some(&name);
            let backdrop = self.slide_backdrop(&template.slide, cx);
            let (used, menu, ghost) = (name.clone(), name.clone(), name.clone());
            grid = grid.child(
                div()
                    .id(ElementId::Name(format!("dock-template-{name}").into()))
                    .p_1()
                    .rounded_md()
                    .border_1()
                    .border_color(if on {
                        theme::preview_blue()
                    } else {
                        theme::line()
                    })
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme::mist()))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.use_template(&used, false, cx)),
                    )
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                            this.dock_template_menu(&menu, e.position, cx)
                        }),
                    )
                    .on_drag(TemplateDrag(name.clone()), move |_, _, _, cx| {
                        let ghost = ghost.clone();
                        cx.new(|_| Ghost(ghost))
                    })
                    .child(slide::canvas_with_video(
                        &template.slide.elements,
                        template.slide.fill,
                        backdrop,
                        size(px(width), px(width / slide::ASPECT)),
                    ))
                    .child(
                        div()
                            .w(px(width))
                            .pt_1()
                            .truncate()
                            .text_size(px(12.0))
                            .child(name),
                    ),
            );
        }
        grid
    }

    fn dock_template_menu(
        &mut self,
        name: &str,
        at: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        let song = self.design_item(cx).is_some_and(|i| i.song.is_some());
        let (one, all, edit) = (name.to_string(), name.to_string(), name.to_string());
        let mut rows = vec![context_row(
            "check",
            if song {
                t("Use on this song")
            } else {
                t("Use on this slide")
            },
            move |this, _, cx| this.use_template(&one, song, cx),
        )];
        let credits = self
            .design_item(cx)
            .and_then(|i| i.song)
            .is_some_and(|s| s.credits_slide().is_some());
        if credits {
            let name = name.to_string();
            rows.push(context_row(
                "type",
                t("Use on the slide with the credits"),
                move |this, _, cx| this.set_credits_template(Some(&name), cx),
            ));
        }
        if !song {
            rows.push(context_row(
                "copy",
                t("Use on every slide"),
                move |this, _, cx| this.use_template(&all, true, cx),
            ));
        }
        rows.push(context_line());
        rows.push(context_row(
            "pencil",
            t("Edit the template"),
            move |this, _, cx| this.edit_template(&edit, cx),
        ));
        self.open_context(at, name.to_string(), rows, cx);
    }

    /// Puts the slide being designed (or all of them, or the whole song) in
    /// a template. The slide with a song's credits can have its own.
    pub(crate) fn use_template(&mut self, name: &str, all: bool, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let Some(cursor) = self.design.as_ref().map(|d| d.cursor) else {
            return;
        };
        let song = self.design_item(cx).and_then(|i| i.song);
        if !all
            && let Some(song) = &song
            && song.credits_slide() == Some(cursor.slide)
        {
            self.set_credits_template(Some(name), cx);
            return;
        }
        let song = song.is_some();
        self.undoable(cx, |d, cx| {
            if song {
                d.set_song_template(cursor.item, Some(name), cx)
            } else {
                d.use_template(cursor, name, all, cx)
            }
        });
        cx.notify();
    }

    fn set_credits_template(&mut self, name: Option<&str>, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let item = self.work_item();
        self.undoable(cx, |d, cx| d.set_credits_template(item, name, cx));
        cx.notify();
    }

    /// Whether the slide being designed is the one with the song's credits.
    fn on_credits(&self, song: &Song) -> bool {
        let slide = self.design.as_ref().map(|d| d.cursor.slide);
        slide.is_some() && song.credits_slide() == slide
    }

    /// Whether the slide being designed shows a song's credits in a design
    /// of their own.
    pub(crate) fn on_credits_design(&self, cx: &gpui::App) -> bool {
        self.design_item(cx)
            .and_then(|i| i.song)
            .is_some_and(|s| s.credits_template.is_some() && self.on_credits(&s))
    }

    /// The template of the song, or of the slide being designed.
    fn template_of(&self, item: &Item) -> Option<String> {
        match &item.song {
            Some(song) if self.on_credits(song) && song.credits_template.is_some() => {
                song.credits_template.as_ref().map(|t| t.name.clone())
            }
            Some(song) => song.template.as_ref().map(|t| t.name.clone()),
            None => {
                let slide = self.design.as_ref().map_or(0, |d| d.cursor.slide);
                item.slides.get(slide).and_then(|s| s.template.clone())
            }
        }
    }

    // What is being edited.

    fn editor(&self, cx: &mut Context<Self>) -> Div {
        let col = div().flex_1().min_w_0().flex().flex_col();
        let presentation = self.work().read(cx).presentation();
        let Some(item) = presentation.items.get(self.work_item()).cloned() else {
            return col.p_6().gap_3().child(detail(t(
                "Choose something on the left to edit it, or use + to add a song or presentation.",
            )));
        };
        let col = col.child(self.editor_header(&item, cx));
        match item.kind {
            ItemKind::Slides if self.words_mode && !self.designing_one(cx) => {
                col.child(self.words_view(&item, cx))
            }
            ItemKind::Slides => col.child(self.designer(cx)),
            ItemKind::Header => col.child(div().p_6().child(detail(t(
                "A heading over the rows below it, such as Worship.",
            )))),
            ItemKind::Action(id) => col.child(div().p_6().flex().child(
                push_button("edit-action", Some("zap"), t("Edit this action"), false).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.ui.picked_id = Some(id);
                        this.go_to(crate::library_screen::Section::Actions, cx);
                        this.ui.picked_id = Some(id);
                    }),
                ),
            )),
            ItemKind::Playlist(id) => col.child(
                div().p_6().flex().child(
                    push_button(
                        "edit-list",
                        Some("list-video"),
                        t("Edit this playlist"),
                        false,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.go_to(crate::library_screen::Section::Playlists, cx);
                        this.ui.picked_id = Some(id);
                    })),
                ),
            ),
        }
    }

    /// The name and tags, Design or Words, and the template. The same for
    /// everything that is edited here.
    fn editor_header(&self, item: &Item, cx: &mut Context<Self>) -> Div {
        let bench = self.work().read(cx).bench().cloned();
        let header = div()
            .min_h(px(52.0))
            .py_1()
            .flex_none()
            .flex()
            // What has no room goes on a line of its own.
            .flex_wrap()
            .items_center()
            .gap_3()
            .px_4()
            .bg(theme::deep_navy())
            .border_b_1()
            .border_color(theme::line());
        let title = |d: Div| d.text_size(px(18.0)).font_weight(FontWeight::SEMIBOLD);
        let one = match &bench {
            Some(Bench::Template(name)) => Some((
                name,
                if self.template_page(name, cx) == crate::library_screen::Section::MessageLooks {
                    t("Template. Every message that uses it changes with it.")
                } else {
                    t("Template. Every slide made from it changes with it.")
                },
                self.template_page(name, cx),
            )),
            Some(Bench::Layout(name)) => Some((
                name,
                t("Layout. Every output that uses it changes with it."),
                crate::library_screen::Section::Layouts,
            )),
            Some(Bench::Overlay(name)) => Some((
                name,
                t("Overlay. A box can show your words, the clock, a timer and more."),
                crate::library_screen::Section::Overlays,
            )),
            _ => None,
        };
        if let Some((name, about, section)) = one {
            return header
                .child(
                    title(
                        div()
                            .min_w_0()
                            .max_w(px(320.0))
                            .flex()
                            .when(self.ui.field == Some(Field::DesignName), |d| d.w(px(320.0))),
                    )
                    .child(self.field(Field::DesignName, name, t("Name"), cx)),
                )
                .child(
                    div()
                        .id("design-about")
                        .flex_none()
                        .tooltip(move |_, cx| crate::present::tooltip_view(about.into(), cx))
                        .child(crate::icons::icon("info", 16.0, theme::mist())),
                )
                .child(self.ribbon_tabs(cx))
                .child(div().flex_1())
                .child(
                    push_button("design-done", Some("check"), t("Done"), true).on_click(
                        cx.listener(move |this, _, _, cx| {
                            let picked = this.ui.picked_id;
                            this.leave_bench(cx);
                            this.go_to(section, cx);
                            this.ui.picked_id = picked;
                        }),
                    ),
                );
        }
        let index = self.work_item();
        let kept = bench.is_some() || self.work().read(cx).in_library(index);
        let slides = item.kind == ItemKind::Slides;
        let folded = self.settings.read(cx).get().prepare_left_hidden;
        let header = header
            .px_3()
            .gap_1()
            .child(
                icon_button(
                    "fold-left",
                    if folded {
                        "panel-left-open"
                    } else {
                        "panel-left-close"
                    },
                    if folded {
                        t("Show the left bar")
                    } else {
                        t("Hide the left bar, for a larger slide")
                    },
                    false,
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| this.fold_prepare_left(cx))),
            )
            .child(
                title(
                    div()
                        .min_w(px(56.0))
                        .max_w(px(320.0))
                        .flex()
                        // Room to type in, whatever the name is now.
                        .when(self.ui.field == Some(Field::ItemName), |d| d.w(px(320.0))),
                )
                .child(self.field(Field::ItemName, &item.name, t("Name"), cx)),
            )
            .children(slides.then(|| {
                let tags = item.tags.join(", ");
                if self.ui.field == Some(Field::ItemTags) {
                    return div()
                        .w(px(180.0))
                        .flex_none()
                        .text_size(px(13.0))
                        .child(self.field(Field::ItemTags, &tags, t("Add tags"), cx));
                }
                let tip = if tags.is_empty() {
                    t("Add tags").to_string()
                } else {
                    tf("Tags: {tags}", &[&tags])
                };
                div()
                    .flex_none()
                    .child(
                        icon_button("item-tags", "tag", tip, false, true).on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.edit_field(Field::ItemTags, &tags, window, cx)
                            },
                        )),
                    )
            }))
            .children((slides && !kept).then(|| {
                icon_button(
                    "keep-in-library",
                    "save",
                    t("Only in this run of show. Click to keep it in the library too."),
                    false,
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.document
                        .update(cx, |d, cx| d.save_to_library(index, cx))
                }))
            }));
        if !slides {
            return header;
        }
        let words = self.words_mode;
        header
            .children((!words).then(|| self.ribbon_tabs(cx)))
            .child(div().flex_1())
            .child(
                tab_row()
                    .w(px(140.0))
                    .child(
                        tab("mode-design", None, t("Design"), !words).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.finish_typing(cx);
                                this.words_mode = false;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        tab("mode-words", None, t("Words"), words).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.finish_typing(cx);
                                this.words_mode = true;
                                cx.notify();
                            },
                        )),
                    ),
            )
            // Its room goes to the tags while they are typed.
            .children(
                (self.ui.field != Some(Field::ItemTags)).then(|| self.template_picker(item, cx)),
            )
    }

    /// The design the song or slide is made in, and what can be done with
    /// it.
    fn template_picker(&self, item: &Item, cx: &mut Context<Self>) -> Div {
        let index = self.work_item();
        let cursor = self
            .design
            .as_ref()
            .map_or(Cursor::new(index, 0), |d| d.cursor);
        let song = item.song.is_some();
        let current = self.template_of(item);
        let shown = match current.as_deref() {
            None => t("No template").to_string(),
            Some("") => t("Its own design").to_string(),
            Some(name) => name.to_string(),
        };
        let names: Vec<String> = self
            .document
            .read(cx)
            .templates()
            .iter()
            .filter(|t| !for_messages(t))
            .map(|t| t.name.clone())
            .collect();
        let mut choices = Vec::new();
        let on_credits = item.song.as_ref().is_some_and(|s| self.on_credits(s));
        if on_credits {
            choices.push(choice(
                t("The same as the song"),
                |this: &mut Self, _, cx| this.set_credits_template(None, cx),
            ));
        } else if song {
            choices.push(choice(t("No template"), move |this: &mut Self, _, cx| {
                this.undoable(cx, |d, cx| d.set_song_template(index, None, cx))
            }));
        }
        for name in names {
            choices.push(choice(name.clone(), move |this: &mut Self, _, cx| {
                this.use_template(&name, false, cx)
            }));
        }
        let named = current.filter(|n| !n.is_empty());
        if let Some(name) = named {
            if !song && item.slides.len() > 1 {
                let all = name.clone();
                choices.push(choice(
                    tf("Use \u{201c}{name}\u{201d} on every slide", &[&name]),
                    move |this: &mut Self, _, cx| {
                        let name = all.clone();
                        this.undoable(cx, |d, cx| d.use_template(cursor, &name, true, cx))
                    },
                ));
            }
            choices.push(choice(
                tf("Save this look to \u{201c}{name}\u{201d}", &[&name]),
                move |this: &mut Self, _, cx| {
                    if let Some(slide) = this.design_slide(cx) {
                        let template = lucerna_core::Template::from_slide(name.clone(), &slide);
                        this.document
                            .update(cx, |d, cx| d.save_template(template, cx));
                    }
                },
            ));
        }
        choices.push(choice(
            t("Save this look as a new template"),
            |this: &mut Self, _, cx| this.save_as_template(cx),
        ));
        choices.push(choice(
            t("Choose from pictures"),
            |this: &mut Self, _, cx| {
                this.left_tab = LeftTab::Templates;
                this.library_tag = None;
                if this.settings.read(cx).get().prepare_left_hidden {
                    this.fold_prepare_left(cx);
                }
            },
        ));
        choices.push(choice(t("See all templates"), |this: &mut Self, _, cx| {
            this.go_to(crate::library_screen::Section::Templates, cx)
        }));
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(self.dropdown("template", shown, 140.0, choices, cx))
            .child(crate::present::info(
                "template-info",
                t(
                    "A template is how the words of a slide look. What you design here is what the \
                 audience gets: an output whose layout (Outputs, Layouts) is Slides shows it just \
                 like this. Only a layout made for words, such as the ones for a stage, draws the \
                 words its own way.",
                ),
            ))
    }

    /// Saves the slide's look as a template named after the item, and makes
    /// the slide follow it.
    fn save_as_template(&mut self, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let (Some(slide), Some(item)) = (self.design_slide(cx), self.design_item(cx)) else {
            return;
        };
        let mut slide = slide;
        // Its main words are what other slides fill in.
        if let Some(main) = lucerna_core::main_text(&slide)
            && slide.elements[main].slot.is_none()
        {
            slide.elements[main].slot =
                Some(lucerna_core::Slot::Placeholder(lucerna_core::WORDS.into()));
        }
        let name = {
            let taken = self.document.read(cx).templates();
            crate::design_pages::free(&item.name, |n| taken.iter().any(|t| t.name == n))
        };
        let template = lucerna_core::Template::from_slide(name.clone(), &slide);
        let cursor = self.design.as_ref().map(|d| d.cursor);
        self.document.update(cx, |d, cx| {
            d.save_template(template, cx);
            d.tell(
                tf("Saved as the template \u{201c}{name}\u{201d}. Rename it in Library, Templates.", &[&name]),
                cx,
            );
        });
        let templates = self.document.read(cx).templates().to_vec();
        self.bench.update(cx, |b, _| b.set_templates(templates));
        if let Some(cursor) = cursor {
            self.undoable(cx, |d, cx| {
                if item.song.is_some() {
                    d.set_song_template(cursor.item, Some(&name), cx)
                } else {
                    d.use_template(cursor, &name, false, cx)
                }
            });
        }
    }

    // Words.

    fn words_view(&self, item: &Item, cx: &mut Context<Self>) -> Div {
        let index = self.work_item();
        let live = self.live.read(cx).snapshot().shown_cursor().map(|c| c.item) == Some(index)
            && !self.benching;
        let song = item.song.is_some();
        let hint = if song && self.typing_chords(cx) {
            t(
                "Put a chord in square brackets before the letter it is played on, such as \
                 [G]Morning. You can also paste a chart that has the chords above the words. Each \
                 part\u{2019}s name is in square brackets too, and a blank line starts a new slide.",
            )
        } else if song {
            t(
                "Put each part\u{2019}s name in square brackets, such as [Chorus]. A blank line starts a \
             new slide.",
            )
        } else {
            t("A blank line starts the next slide.")
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap_5()
            .p_4()
            .child(
                div()
                    .id("words-side")
                    .flex_1()
                    .min_w(px(260.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .scrolls("words-side")
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(heading(t("Words")))
                            .child(crate::present::info("words-info", hint))
                            .children(if song { self.chords_button(cx) } else { None })
                            .child(div().flex_1())
                            .children(live.then(|| {
                                detail(t(
                                    "Live now: the screens change when you click Update screens",
                                ))
                            })),
                    )
                    .child(self.words_editor.clone()),
            )
            .child(
                div()
                    .id("words-slides")
                    .flex_1()
                    .min_w(px(300.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .pr_3()
                    .scrolls("words-slides")
                    .children(item.song.as_ref().map(|s| self.song_settings(item, s, cx)))
                    .child(div().flex().child(heading(t("Slides"))))
                    .child(self.slide_grid(item, cx)),
            )
    }

    /// The item's slides, to click and design.
    fn slide_grid(&self, item: &Item, cx: &mut Context<Self>) -> Div {
        let index = self.work_item();
        let room =
            (f32::from(self.viewport.width) - self.dock_width(Dock::PrepareLeft, cx) - 60.0) / 2.0;
        let columns = (room / 200.0).floor().max(1.0);
        let width = (room - 12.0 * columns) / columns;
        let thumb = size(px(width), px(width / slide::ASPECT));
        let mut grid = div().flex().flex_wrap().gap_2();
        for (n, s) in item.slides.iter().enumerate() {
            let backdrop = self.slide_backdrop(s, cx);
            let label = if item.song.is_some() {
                item.slide_label(n)
            } else {
                String::new()
            };
            grid = grid.child(
                div()
                    .id(ElementId::Name(format!("words-slide-{n}").into()))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .cursor_pointer()
                    .tooltip(|_, cx| tooltip_view(t("Click to design it").into(), cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.finish_typing(cx);
                        this.words_mode = false;
                        this.open_design(Cursor::new(index, n), cx);
                    }))
                    .child(
                        slide::canvas_with_video(&s.elements, s.fill, backdrop, thumb).rounded_sm(),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .text_size(px(12.0))
                            .child(format!("{}", n + 1))
                            .child(div().text_color(theme::part_color(&label)).child(label)),
                    ),
            );
        }
        grid
    }

    /// The song's order, lines on a slide, and who wrote it.
    fn song_settings(&self, item: &Item, song: &Song, cx: &mut Context<Self>) -> Div {
        let index = self.work_item();
        let mut kept = div().flex().flex_wrap().items_center().gap_2();
        for (n, arrangement) in song.arrangements.iter().enumerate() {
            let on = arrangement.order == song.arrangement;
            let order = arrangement
                .order
                .iter()
                .filter_map(|&p| Some(song.parts.get(p)?.name.as_str()))
                .collect::<Vec<_>>()
                .join(", ");
            let (name, gone) = (arrangement.name.clone(), arrangement.name.clone());
            kept = kept.child(
                pill(format!("arrangement-{n}"), arrangement.name.clone(), on)
                    .flex()
                    .items_center()
                    .gap_1()
                    .tooltip(move |_, cx| tooltip_view(order.clone(), cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let name = name.clone();
                        this.undoable(cx, |d, cx| {
                            d.change_song(index, cx, |s| {
                                s.use_arrangement(&name);
                            })
                        })
                    }))
                    .child(
                        div()
                            .id(ElementId::Name(format!("arrangement-forget-{n}").into()))
                            .text_color(theme::mist())
                            .hover(|s| s.text_color(theme::soft_white()))
                            .tooltip(|_, cx| tooltip_view(t("Forget this arrangement").into(), cx))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                let name = gone.clone();
                                this.undoable(cx, |d, cx| {
                                    d.change_song(index, cx, |s| {
                                        s.arrangements.retain(|a| a.name != name)
                                    })
                                })
                            }))
                            .child("\u{00d7}"),
                    ),
            );
        }
        kept = kept
            .child(
                div()
                    .flex()
                    .when(self.ui.field == Some(Field::ArrangementName), |d| {
                        d.w(px(200.0))
                    })
                    .items_center()
                    .text_size(px(12.0))
                    .text_color(theme::mist())
                    .child(self.field(
                        Field::ArrangementName,
                        "",
                        t("+ Save this order under a name\u{2026}"),
                        cx,
                    )),
            )
            .child(crate::present::info(
                "kept-orders",
                t(
                    "Sing the song in a different order on some days? Put the parts in that order, \
                 save it under a name such as \u{201c}Short\u{201d}, and click the name to use it \
                 again. The words are shared.",
                ),
            ));
        let details = &song.details;
        let mut boxes = div().flex().flex_wrap().gap_3();
        for (n, (label, value)) in [
            (t("Author"), &details.author),
            (t("Copyright"), &details.copyright),
            (t("CCLI number"), &details.ccli),
            (t("Key"), &details.key),
            (t("Tempo (beats a minute)"), &details.tempo),
        ]
        .into_iter()
        .enumerate()
        {
            boxes = boxes.child(
                div()
                    .w(px(190.0))
                    .flex()
                    .flex_col()
                    .child(detail(label))
                    .child(div().flex().text_size(px(13.0)).child(self.field(
                        Field::SongDetail(n as u8),
                        value,
                        t("Add"),
                        cx,
                    ))),
            );
        }
        let credits = |c: Credits| match c {
            Credits::Hidden => t("Don\u{2019}t show credits"),
            Credits::First => t("Credits on the first slide"),
            Credits::Last => t("Credits on the last slide"),
            Credits::Own => t("Credits on their own slide"),
        };
        let credit_choices = [Credits::Hidden, Credits::First, Credits::Last, Credits::Own]
            .into_iter()
            .map(|c| {
                choice(credits(c), move |this: &mut Self, _, cx| {
                    this.undoable(cx, |d, cx| {
                        d.change_song(index, cx, |s| s.details.credits = c)
                    })
                })
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(heading(t("Arrangement")))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(detail(t("Lines on a slide")))
                                    .child(self.stepper(
                                        "lines-per-slide",
                                        (f32::from(song.lines_per_slide), 1.0),
                                        format!("{}", song.lines_per_slide),
                                        cx,
                                        move |this, to, cx| {
                                            this.undoable(cx, |d, cx| {
                                                let lines = to.round().clamp(
                                                    f32::from(Song::MIN_LINES),
                                                    f32::from(Song::MAX_LINES),
                                                );
                                                d.song_set_lines(index, lines as u8, cx)
                                            });
                                            this.save_library_copy(index, cx);
                                        },
                                    )),
                            ),
                    )
                    .child(self.arrangement_strip(item, index, false, cx))
                    .child(kept.text_size(px(12.0))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(heading(t("Song details")))
                            .child(self.dropdown(
                                "credits",
                                credits(details.credits),
                                216.0,
                                credit_choices,
                                cx,
                            )),
                    )
                    .child(boxes)
                    .children(self.song_key(song, cx)),
            )
    }

    /// Takes a value typed about the song.
    pub(crate) fn song_field_typed(&mut self, field: Field, text: &str, cx: &mut Context<Self>) {
        let index = self.work_item();
        let text = text.to_string();
        self.undoable(cx, |d, cx| {
            d.change_song(index, cx, |s| match field {
                Field::ArrangementName => s.keep_arrangement(&text),
                Field::SongDetail(0) => s.details.author = text,
                Field::SongDetail(1) => s.details.copyright = text,
                Field::SongDetail(2) => s.details.ccli = text,
                Field::SongDetail(3) => s.details.key = text,
                Field::SongDetail(_) => s.details.tempo = text,
                _ => {}
            })
        });
        self.save_library_copy(index, cx);
    }

    /// Asks for a folder and adds a presentation of its pictures.
    pub(crate) fn add_picture_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t("Make slides from the pictures in").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(folder) = paths.into_iter().next()
            {
                let pictures = crate::picture_watch::pictures_in(&folder);
                let name = folder
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| t("Pictures").into());
                let _ = this.update(cx, |this, cx| {
                    let after = this.after_selected(cx);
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
}
