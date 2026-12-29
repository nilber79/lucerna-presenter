//! The run of show as a list of rows: songs, presentations, videos,
//! playlists and actions under their headings. Present and Prepare show the
//! same list; rows drag to a new place in both.

use crate::language::{t, tf};
use gpui::{Context, Div, ElementId, FontWeight, Render, Stateful, Window, div, prelude::*, px};
use lucerna_core::{Command, Cursor, Item, ItemKind, MediaRef, Reach, Song, SongPart};
use lucerna_storage::settings::Right;

use crate::{
    icons::icon,
    library_screen::Section,
    media_library::MediaDrag,
    operator::{OperatorWindow, Screen},
    present::tooltip_view,
    scrollbar::Scrolls,
    theme,
    ui::{
        Field, Popover, context_line, context_row, detail, float, heading, icon_button, menu_row,
        search_box, tab, tab_row,
    },
};

/// What the list under the run of show's + has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum AddKind {
    #[default]
    Library,
    /// The videos and pictures in the folders of Library, Media.
    Media,
    Actions,
    Playlists,
}

/// One thing in that list.
enum AddChoice {
    /// A song or presentation of the library.
    Entry(std::path::PathBuf),
    /// A video or picture, where it is.
    Media(std::path::PathBuf),
    /// An action or a playlist, with its name.
    Row(String, ItemKind),
}

/// A row being dragged to a new place.
#[derive(Debug, Clone, Copy)]
pub struct RowDrag {
    from: usize,
}

/// A library presentation being dragged into the run of show.
#[derive(Debug, Clone)]
pub struct LibraryDrag {
    pub path: std::path::PathBuf,
}

/// A slide template being dragged onto a slide.
#[derive(Debug, Clone)]
pub struct TemplateDrag(pub String);

/// What follows the pointer while something is dragged.
pub(crate) struct Ghost(pub String);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(theme::preview_blue())
            .text_color(theme::midnight_navy())
            .font_family(theme::FONT)
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.0.clone())
    }
}

/// The icon for a row.
pub(crate) fn row_icon(item: &Item) -> &'static str {
    match item.kind_name() {
        "Song" => "music",
        "Video" => item.slides[0]
            .background
            .as_ref()
            .map_or("video", |b| crate::background_bar::file_icon(&b.path)),
        "Action" => "zap",
        "Playlist" => "list-video",
        "Heading" => "heading",
        _ => "file-text",
    }
}

impl OperatorWindow {
    /// What a row says under its name.
    fn row_detail(&self, item: &Item, cx: &Context<Self>) -> String {
        let reach = match item.reach {
            Reach::Run => "",
            Reach::RunOn => t(", goes on"),
            Reach::Skip => t(", by hand"),
        };
        match item.kind {
            ItemKind::Header => String::new(),
            ItemKind::Action(id) => {
                let sequences = self.sequences.read(cx);
                match sequences.list().iter().find(|s| s.id == id) {
                    None => t("This action isn\u{2019}t on this computer").into(),
                    Some(s) => match sequences.run_of(id) {
                        Some(_) => t("Action, running").into(),
                        None if s.steps.len() == 1 => tf("Action, 1 step{reach}", &[&reach]),
                        None => tf("Action, {} steps{reach}", &[&s.steps.len(), &reach]),
                    },
                }
            }
            ItemKind::Playlist(_) => tf("Playlist{reach}", &[&reach]),
            ItemKind::Slides if item.is_video() => item.slides[0]
                .background
                .as_ref()
                .map_or(t("Video"), |b| crate::media_library::kind(b.path.as_ref()))
                .into(),
            ItemKind::Slides if item.slides.len() == 1 => t("1 slide").into(),
            ItemKind::Slides => tf("{} slides", &[&item.slides.len()]),
        }
    }

    /// The list. In Prepare rows can also be removed and headings renamed.
    pub(crate) fn run_list(&self, preparing: bool, cx: &mut Context<Self>) -> Div {
        let presentation = self.document.read(cx).presentation().clone();
        let live_item = self.live.read(cx).snapshot().shown_cursor().map(|c| c.item);
        let in_sight = self.slide_in_sight(cx);
        let at_row = self.sequences.read(cx).at_row(cx);
        let mut list = div().flex().flex_col().gap(px(2.0)).px_2();
        for (index, item) in presentation.items.iter().enumerate() {
            list = list.child({
                let live = live_item == Some(index);
                let here = live || at_row == Some(index);
                self.run_row(index, item, (here, live && in_sight), preparing, cx)
            });
        }
        if presentation.items.is_empty() {
            list = list.child(
                detail(t("Empty. Use + to add songs and more."))
                    .px_2()
                    .py_2(),
            );
        }
        // Dropping below the last row puts it at the end.
        let end = presentation.items.len();
        list.child(
            div()
                .id("rows-end")
                .h(px(40.0))
                .rounded_md()
                .drag_over::<RowDrag>(|s, _, _, _| s.bg(theme::line()))
                .drag_over::<LibraryDrag>(|s, _, _, _| s.bg(theme::line()))
                .on_drop(cx.listener(move |this, drag: &RowDrag, _, cx| {
                    this.move_row(drag.from, end.saturating_sub(1), cx)
                }))
                .on_drop(cx.listener(move |this, drag: &LibraryDrag, _, cx| {
                    this.add_library_row(&drag.path, end.checked_sub(1), cx)
                }))
                .drag_over::<MediaDrag>(|s, _, _, _| s.bg(theme::line()))
                .on_drop(cx.listener(move |this, drag: &MediaDrag, _, cx| {
                    this.add_media_row(&drag.path, end.checked_sub(1), cx)
                })),
        )
    }

    /// Whether the slide that is live is in front of anyone: not cleared, and
    /// with an output on.
    pub(crate) fn slide_in_sight(&self, cx: &gpui::App) -> bool {
        self.live.read(cx).snapshot().shows_slide()
            && self
                .outputs
                .read(cx)
                .list()
                .iter()
                .any(|o| o.status != crate::outputs::Status::Off)
    }

    /// Takes a row out of the run of show. One whose slide nobody sees gives
    /// up being live first.
    pub(crate) fn remove_row(&mut self, index: usize, cx: &mut Context<Self>) {
        let snapshot = self.live.read(cx).snapshot();
        let live_here = snapshot.cursor.is_some_and(|c| c.item == index);
        if live_here && (snapshot.aside.is_some() || !self.slide_in_sight(cx)) {
            self.live
                .update(cx, |live, cx| live.apply(Command::LeavePlace, cx));
        }
        self.design = None;
        self.document.update(cx, |d, cx| d.remove_item(index, cx));
        cx.notify();
    }

    fn move_row(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        self.document.update(cx, |d, cx| d.move_item(from, to, cx));
        self.selected_item = to;
        self.design = None;
        cx.notify();
    }

    /// Adds a library presentation after row `after`.
    pub(crate) fn add_library_row(
        &mut self,
        path: &std::path::Path,
        after: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        if let Some(at) = self
            .document
            .update(cx, |d, cx| d.add_from_library(after, path, cx))
        {
            self.selected_item = at;
            self.design = None;
        }
        cx.notify();
    }

    fn run_row(
        &self,
        index: usize,
        item: &Item,
        (is_live, in_sight): (bool, bool),
        preparing: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = index == self.selected_item && !(preparing && self.benching);
        let header = item.kind == ItemKind::Header;
        let ghost = item.name.clone();
        let group = format!("row-{index}");
        let grip =
            div()
                .flex_none()
                .cursor_grab()
                .child(icon("grip-vertical", 14.0, theme::slate()));
        let row = div()
            .id(ElementId::Name(format!("order-{index}").into()))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.row_menu(index, e.position, cx)
                }),
            )
            .group(group.clone())
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .rounded_md()
            .border_1()
            .border_color(gpui::transparent_black())
            .on_drag(RowDrag { from: index }, move |_, _, _, cx| {
                let label = ghost.clone();
                cx.new(|_| Ghost(label))
            })
            .drag_over::<RowDrag>(|s, _, _, _| s.border_color(theme::preview_blue()))
            .drag_over::<LibraryDrag>(|s, _, _, _| s.border_color(theme::preview_blue()))
            .on_drop(
                cx.listener(move |this, drag: &RowDrag, _, cx| this.move_row(drag.from, index, cx)),
            )
            .on_drop(cx.listener(move |this, drag: &LibraryDrag, _, cx| {
                this.add_library_row(&drag.path, Some(index), cx)
            }))
            .drag_over::<MediaDrag>(|s, _, _, _| s.border_color(theme::preview_blue()))
            .on_drop(cx.listener(move |this, drag: &MediaDrag, _, cx| {
                this.add_media_row(&drag.path, Some(index), cx)
            }));
        let remove = preparing.then(|| {
            div()
                .invisible()
                .group_hover(group.clone(), |s| s.visible())
                .child(
                    icon_button(
                        format!("row-remove-{index}"),
                        "x",
                        if in_sight {
                            t("This is on the screens. Clear the slide before removing it.")
                        } else {
                            t("Remove from the run of show")
                        },
                        false,
                        !in_sight,
                    )
                    .size(px(26.0))
                    .when(!in_sight, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.remove_row(index, cx);
                        }))
                    }),
                )
        });
        if header {
            return row
                .pt_3()
                .pb_1()
                .child(
                    div()
                        .invisible()
                        .group_hover(group, |s| s.visible())
                        .child(grip),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::mist())
                        .child(self.field(Field::RowName(index), &item.name, t("Heading"), cx)),
                )
                .children(remove);
        }
        let run = match item.kind {
            ItemKind::Action(_) | ItemKind::Playlist(_) => Some(
                icon_button(format!("row-run-{index}"), "play", t("Run"), false, true)
                    .size(px(28.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.selected_item = index;
                        this.run_row_now(index, cx);
                    })),
            ),
            _ => None,
        };
        row.py(px(6.0))
            .cursor_pointer()
            .when(is_live, |d| d.border_color(theme::warm_gold()))
            .when(selected, |d| d.bg(theme::selected()))
            .when(!selected, |d| d.hover(|s| s.bg(theme::raised())))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.leave_bench(cx);
                this.selected_item = index;
                this.design = None;
                this.live.update(cx, |live, cx| {
                    if !live.snapshot().is_live() {
                        live.cue(Cursor::new(index, 0), cx);
                    }
                });
                cx.notify();
            }))
            .child(grip)
            .child(icon(
                row_icon(item),
                18.0,
                if is_live {
                    theme::warm_gold()
                } else {
                    theme::mist()
                },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        self.name_in_list(&Field::RowName(index), &item.name)
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(detail(self.row_detail(item, cx)).truncate()),
            )
            .children(run)
            .children(remove)
    }

    /// The right-click menu of a row.
    fn row_menu(&mut self, index: usize, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let document = self.document.read(cx);
        let count = document.presentation().items.len();
        let kept = document.in_library(index);
        let Some(item) = document.presentation().items.get(index).cloned() else {
            return;
        };
        let title = item.name.clone();
        let rename = item.name.clone();
        let mut rows = Vec::new();
        match item.kind {
            ItemKind::Slides => {
                rows.push(context_row(
                    "play",
                    t("Show the first slide"),
                    move |this, _, cx| {
                        this.selected_item = index;
                        this.live
                            .update(cx, |live, cx| live.show(Cursor::new(index, 0), cx))
                    },
                ));
                rows.push(context_row(
                    "pencil",
                    t("Edit in Prepare"),
                    move |this, _, cx| {
                        this.leave_bench(cx);
                        this.selected_item = index;
                        this.design = None;
                        this.screen = Screen::Prepare;
                    },
                ));
            }
            ItemKind::Action(_) | ItemKind::Playlist(_) => {
                let run = match item.kind {
                    ItemKind::Action(_) => t("Run it"),
                    _ => t("Play it"),
                };
                rows.push(context_row("play", run, move |this, _, cx| {
                    this.selected_item = index;
                    this.run_row_now(index, cx)
                }));
                rows.push(context_row("pencil", t("Edit"), move |this, _, cx| {
                    let (section, id) = match item.kind {
                        ItemKind::Action(id) => (Section::Actions, id),
                        ItemKind::Playlist(id) => (Section::Playlists, id),
                        _ => return,
                    };
                    this.go_to(section, cx);
                    this.ui.picked_id = Some(id);
                }));
                rows.push(context_line());
                for (reach, label) in [
                    (Reach::Run, t("Next runs it, then waits")),
                    (Reach::RunOn, t("Next runs it and goes on")),
                    (Reach::Skip, t("Next passes it, run by hand")),
                ] {
                    let on = item.reach == reach;
                    rows.push(context_row(
                        if on { "check" } else { "circle" },
                        label,
                        move |this, _, cx| {
                            this.document
                                .update(cx, |d, cx| d.set_reach(index, reach, cx))
                        },
                    ));
                }
                rows.push(context_line());
            }
            ItemKind::Header => {}
        }
        // The first entry shows or plays it; the others change something.
        if !self.may(Right::Slides, cx) {
            rows.truncate(1);
            if !rows.is_empty() {
                self.open_context(at, title, rows, cx);
            }
            return;
        }
        // An action's and a playlist's name are their own.
        if matches!(item.kind, ItemKind::Slides | ItemKind::Header) {
            rows.push(context_row(
                "text-cursor-input",
                if kept {
                    t("Rename, in the library too")
                } else {
                    t("Rename")
                },
                move |this, window, cx| this.edit_field(Field::RowName(index), &rename, window, cx),
            ));
        }
        if item.kind == ItemKind::Slides {
            let item = item.clone();
            rows.push(context_row(
                "download",
                t("Save as PDF"),
                move |this, _, cx| this.print_item(&item, cx),
            ));
        }
        rows.push(context_row("copy", t("Duplicate"), move |this, _, cx| {
            let copy = this
                .document
                .read(cx)
                .presentation()
                .items
                .get(index)
                .cloned();
            if let Some(copy) = copy {
                this.document
                    .update(cx, |d, cx| d.add_item(Some(index), copy, cx));
            }
        }));
        if item.kind == ItemKind::Slides && !kept {
            rows.push(context_row(
                "save",
                t("Keep in the library"),
                move |this, _, cx| {
                    this.document
                        .update(cx, |d, cx| d.save_to_library(index, cx))
                },
            ));
        }
        rows.push(context_line());
        if index > 0 {
            rows.push(context_row("arrow-up", t("Move up"), move |this, _, cx| {
                this.move_row(index, index - 1, cx)
            }));
        }
        if index + 1 < count {
            rows.push(context_row(
                "arrow-down",
                t("Move down"),
                move |this, _, cx| this.move_row(index, index + 1, cx),
            ));
        }
        rows.push(context_line());
        rows.push(context_row("trash-2", t("Remove"), move |this, _, cx| {
            this.remove_row(index, cx)
        }));
        self.open_context(at, title, rows, cx);
    }

    /// Runs an action row or plays a playlist row.
    pub(crate) fn run_row_now(&mut self, index: usize, cx: &mut Context<Self>) {
        let kind = self
            .document
            .read(cx)
            .presentation()
            .items
            .get(index)
            .map(|i| i.kind);
        if let Some(ItemKind::Action(id)) = kind {
            self.sequences.update(cx, |s, cx| s.run(id, cx));
        }
        if let Some(ItemKind::Playlist(id)) = kind {
            self.play_playlist(id, cx);
        }
        cx.notify();
    }

    /// The heading of the list with its + button.
    pub(crate) fn run_list_title(&self, cx: &mut Context<Self>) -> Div {
        div()
            .px_4()
            .flex()
            .items_center()
            .justify_between()
            .child(heading(t("Run of show")).flex_1())
            .children(self.may(Right::Slides, cx).then(|| {
                icon_button(
                    "add-row",
                    "plus",
                    t("Add to the run of show, below the selected row"),
                    self.ui.popover == Some(Popover::AddRow),
                    true,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_popover(Popover::AddRow, cx);
                    this.document.update(cx, |d, cx| d.reload_library(cx));
                    this.show_search.update(cx, |e, cx| e.set_text("", cx));
                    let handle = gpui::Focusable::focus_handle(this.show_search.read(cx), cx);
                    window.focus(&handle, cx);
                }))
            }))
    }

    /// Adds `item` below the selected row and selects it.
    pub(crate) fn add_row(&mut self, item: Item, cx: &mut Context<Self>) -> usize {
        let after = self.after_selected(cx);
        let at = self
            .document
            .update(cx, |d, cx| d.add_item(after, item, cx));
        self.ui.popover = None;
        self.design = None;
        self.selected_item = at;
        cx.notify();
        at
    }

    /// Adds a video or picture as a row below `after`.
    pub(crate) fn add_media_row(
        &mut self,
        path: &std::path::Path,
        after: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let name = crate::background_bar::media_name(&path.to_string_lossy());
        let said = if can_be_a_row(path) {
            let item = video_item(path);
            self.document
                .update(cx, |d, cx| d.add_item(after, item, cx));
            tf("Added \u{201c}{name}\u{201d} to the run of show.", &[&name])
        } else {
            t("A sound can\u{2019}t be a row of its own. Drop it on a slide, or make a playlist.")
                .to_string()
        };
        self.document.update(cx, |d, cx| d.tell(said, cx));
        cx.notify();
    }

    pub(crate) fn after_selected(&self, cx: &Context<Self>) -> Option<usize> {
        (!self.document.read(cx).presentation().items.is_empty()).then_some(self.selected_item)
    }

    /// Adds a new song or presentation, puts it in the library, and opens
    /// it in Prepare.
    pub(crate) fn add_new(&mut self, song: bool, cx: &mut Context<Self>) {
        let after = self.after_selected(cx);
        let at = self.document.update(cx, |d, cx| {
            if song {
                let song = Song::new(vec![SongPart::new(t("Verse 1"), "")]);
                d.add_song(after, t("New song").into(), song, cx)
            } else {
                d.add_slides(after, cx)
            }
        });
        if let Some(at) = at {
            self.selected_item = at;
            self.document.update(cx, |d, cx| d.save_to_library(at, cx));
        }
        self.design = None;
        self.ui.popover = None;
        self.screen = Screen::Prepare;
        cx.notify();
    }

    /// Asks for a video and adds it as a row of its own.
    fn add_video_row(&mut self, cx: &mut Context<Self>) {
        self.ui.popover = None;
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("Add videos").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let _ = this.update(cx, |this, cx| {
                    for path in paths {
                        let item = video_item(&path);
                        this.add_row(item, cx);
                    }
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// What the list under the run of show's + has for what is typed: a
    /// picture, a name, and what it adds.
    fn add_choices(&self, cx: &Context<Self>) -> Vec<(&'static str, String, AddChoice)> {
        let query = self.show_search.read(cx).text().to_string();
        let words = query.trim().to_lowercase();
        let named = |name: &str| name.to_lowercase().contains(&words);
        match self.ui.add_kind {
            AddKind::Library => {
                let document = self.document.read(cx);
                let found = document.library().iter().filter(|e| e.matches(&query));
                found
                    .take(200)
                    .map(|e| {
                        let picture = if e.kind == "Song" {
                            "music"
                        } else {
                            "file-text"
                        };
                        (picture, e.name.clone(), AddChoice::Entry(e.path.clone()))
                    })
                    .collect()
            }
            AddKind::Media => {
                let files = self.ui.search_media.iter();
                files
                    .filter(|p| can_be_a_row(p) && self.media_fits(p, &words, cx))
                    .take(200)
                    .map(|p| (p, crate::background_bar::media_name(&p.to_string_lossy())))
                    .map(|(p, name)| {
                        (
                            crate::background_bar::file_icon(&p.to_string_lossy()),
                            name,
                            AddChoice::Media(p.clone()),
                        )
                    })
                    .collect()
            }
            AddKind::Actions => {
                let list = self.sequences.read(cx).list();
                list.iter()
                    .filter(|s| named(&s.name))
                    .map(|s| ("zap", s.name.clone(), ItemKind::Action(s.id)))
                    .map(|(p, name, kind)| (p, name.clone(), AddChoice::Row(name, kind)))
                    .collect()
            }
            AddKind::Playlists => {
                let list = &self.settings.read(cx).get().playlists;
                list.iter()
                    .filter(|p| named(&p.name))
                    .map(|p| ("list-video", p.name.clone(), ItemKind::Playlist(p.id)))
                    .map(|(p, name, kind)| (p, name.clone(), AddChoice::Row(name, kind)))
                    .collect()
            }
        }
    }

    fn add_choice(&mut self, choice: &AddChoice, cx: &mut Context<Self>) {
        match choice {
            AddChoice::Entry(path) => {
                let after = self.after_selected(cx);
                self.ui.popover = None;
                self.add_library_row(path, after, cx);
            }
            AddChoice::Media(path) => {
                self.add_row(video_item(path), cx);
            }
            AddChoice::Row(name, kind) => {
                self.add_row(Item::row(0, name.clone(), *kind), cx);
            }
        }
    }

    /// Adds the first thing in that list, on Enter.
    pub(crate) fn add_first_choice(&mut self, cx: &mut Context<Self>) {
        if let Some((_, _, choice)) = self.add_choices(cx).into_iter().next() {
            self.add_choice(&choice, cx);
        }
    }

    /// What can be added: library presentations, then new things.
    pub(crate) fn add_row_menu(&self, cx: &mut Context<Self>) -> Div {
        let query = self.show_search.read(cx).text().to_string();
        let mut found = div()
            .id("add-found")
            .flex()
            .flex_col()
            .max_h(px(260.0))
            .scrolls_over("add-found");
        let kind = self.ui.add_kind;
        let choices = self.add_choices(cx);
        let any = !choices.is_empty();
        for (n, (picture, name, choice)) in choices.into_iter().enumerate() {
            found = found.child(
                menu_row(format!("add-found-{n}"), picture, name)
                    .on_click(cx.listener(move |this, _, _, cx| this.add_choice(&choice, cx))),
            );
        }
        if !any {
            found = found.child(
                detail(match kind {
                    _ if !query.trim().is_empty() => t("Nothing matches."),
                    AddKind::Library => t("The library is empty."),
                    AddKind::Media => {
                        t("No videos or pictures yet. Add a folder in Library, Media.")
                    }
                    AddKind::Actions => t("No actions yet. Make them in Setup, Actions."),
                    AddKind::Playlists => t("No playlists yet. Make them in Library, Playlists."),
                })
                .px_3()
                .py_2(),
            );
        }
        let mut tabs = tab_row();
        for (which, picture, name) in [
            (AddKind::Library, "folder-open", t("Library")),
            (AddKind::Media, "video", t("Media")),
            (AddKind::Actions, "zap", t("Actions")),
            (AddKind::Playlists, "list-video", t("Playlists")),
        ] {
            tabs = tabs.child(
                tab(
                    format!("add-tab-{name}"),
                    Some(picture),
                    name,
                    kind == which,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ui.add_kind = which;
                    cx.notify();
                })),
            );
        }
        let left = match self.screen {
            Screen::Present => self.dock_width(crate::docks::Dock::PresentLeft, cx),
            _ => self.dock_width(crate::docks::Dock::PrepareLeft, cx),
        };
        float()
            .top(px(96.0))
            .left(px((left - 60.0).max(20.0)))
            .w(px(400.0))
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .child(tabs)
            .child(div().p_1().child(search_box(&self.show_search)))
            .child(found)
            .child(div().h(px(1.0)).my_1().bg(theme::line_strong()))
            .child(heading(t("Or make something new")).px_3().py_1())
            .child(
                menu_row("add-new-song", "music", t("New song"))
                    .on_click(cx.listener(|this, _, _, cx| this.add_new(true, cx))),
            )
            .child(
                menu_row("add-find-song", "globe", t("Find a song online\u{2026}")).on_click(
                    cx.listener(|this, _, window, cx| this.open_find_song(true, window, cx)),
                ),
            )
            .child(
                menu_row("add-new-slides", "file-text", t("New presentation"))
                    .on_click(cx.listener(|this, _, _, cx| this.add_new(false, cx))),
            )
            .child(
                menu_row("add-video", "video", t("Video from another folder\u{2026}"))
                    .on_click(cx.listener(|this, _, _, cx| this.add_video_row(cx))),
            )
            .child(
                menu_row(
                    "add-pictures",
                    "image",
                    t("Slides from a folder of pictures\u{2026}"),
                )
                .tooltip(|_, cx| {
                    tooltip_view(
                        t(
                            "Makes a slide of each picture (SLIDE1.png, SLIDE2.png\u{2026}). When \
                             a picture file changes, its slide shows the new picture.",
                        )
                        .into(),
                        cx,
                    )
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ui.popover = None;
                    this.add_picture_folder(cx);
                })),
            )
            .child(
                menu_row("add-heading", "heading", t("Heading")).on_click(cx.listener(
                    |this, _, window, cx| {
                        let at = this.add_row(Item::row(0, t("Heading"), ItemKind::Header), cx);
                        this.edit_field(Field::RowName(at), t("Heading"), window, cx);
                    },
                )),
            )
    }
}

/// Whether a file can be a row of its own: videos and pictures can.
pub(crate) fn can_be_a_row(path: &std::path::Path) -> bool {
    !crate::music::is_audio(&path.to_string_lossy())
}

/// A row that is one video, played once, or one picture. The file stays
/// where it is.
pub(crate) fn video_item(path: &std::path::Path) -> Item {
    let address = path.to_string_lossy();
    let name = if crate::web_pages::is_web(&address) {
        crate::web_pages::name(&address)
    } else {
        path.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| t("Video").into())
    };
    let mut slide = lucerna_core::Slide::text(1, "");
    slide.elements.clear();
    slide.background = Some(MediaRef {
        looping: false,
        ..MediaRef::looping(path.to_string_lossy())
    });
    Item::new(0, name, vec![slide])
}
