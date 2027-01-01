//! One search box for everything: the open run of show, the library, media,
//! playlists, actions, timers and messages.

use crate::language::{t, tf};
use std::path::PathBuf;

use gpui::{Context, Div, ElementId, Focusable, FontWeight, Window, div, prelude::*, px};
use lucerna_core::{Cursor, Step};

use crate::{
    background_bar::media_name,
    icons::icon,
    operator::{OperatorWindow, Screen},
    scrollbar::Scrolls,
    theme,
    ui::{Popover, detail, float, heading, search_box},
};

/// The most results of one kind.
const EACH: usize = 6;

/// What a result does.
#[derive(Debug, Clone)]
pub(crate) enum Act {
    /// Goes to a slide of the open run of show, without showing it.
    Go(Cursor),
    /// Adds a library presentation to the run of show.
    Add(PathBuf),
    /// Opens a run of show.
    Open(PathBuf),
    /// Does something at once.
    Do(Step),
}

/// One thing found.
#[derive(Debug, Clone)]
pub(crate) struct Found {
    group: &'static str,
    icon: &'static str,
    name: String,
    about: String,
    /// What Enter or a click does, in a word or two.
    does: &'static str,
    act: Act,
}

impl OperatorWindow {
    /// Opens the search with the keyboard in it.
    pub(crate) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.toggle_popover(Popover::Search, cx);
        if self.ui.popover != Some(Popover::Search) {
            return;
        }
        self.ui.search_at = 0;
        self.read_media_names(cx);
        self.show_search.update(cx, |e, cx| e.set_text("", cx));
        let handle = self.show_search.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    /// Reads which files are in the folders of Library, Media, and in the
    /// folders inside them.
    pub(crate) fn read_media_names(&mut self, cx: &mut Context<Self>) {
        let folders = self.settings.read(cx).get().media_folders.clone();
        let files = self.media_library.update(cx, |l, cx| {
            l.look(&folders, cx);
            l.all_files(&folders)
        });
        self.ui.search_media = files
            .into_iter()
            .chain(self.web_addresses(cx).into_iter().map(Into::into))
            .collect();
    }

    /// Everything that fits what is typed.
    pub(crate) fn search_results(&self, cx: &Context<Self>) -> Vec<Found> {
        let query = self.show_search.read(cx).text().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        if words.is_empty() {
            return Vec::new();
        }
        let fits = |text: &str| {
            let text = text.to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        let settings = self.settings.read(cx).get();
        let document = self.document.read(cx);
        let mut out: Vec<Found> = Vec::new();

        // The open run of show: rows by name, then slides by their words.
        let mut here = Vec::new();
        if !document.is_closed() {
            let items = &document.presentation().items;
            for (index, item) in items.iter().enumerate() {
                if fits(&item.name) {
                    here.push(Found {
                        group: t("In this run of show"),
                        icon: crate::run_list::row_icon(item),
                        name: item.name.clone(),
                        about: String::new(),
                        does: t("Go to"),
                        act: Act::Go(Cursor::new(index, 0)),
                    });
                }
            }
            for (index, item) in items.iter().enumerate() {
                for (slide, s) in item.slides.iter().enumerate() {
                    let text = lucerna_core::layout::slide_text(s, None).replace('\n', " ");
                    if here.len() < EACH && fits(&text) {
                        here.push(Found {
                            group: t("In this run of show"),
                            icon: crate::run_list::row_icon(item),
                            name: text,
                            about: tf("{}, slide {}", &[&item.name, &(slide + 1)]),
                            does: t("Go to"),
                            act: Act::Go(Cursor::new(index, slide)),
                        });
                    }
                }
            }
        }
        out.extend(here.into_iter().take(EACH));

        let mut library: Vec<_> = document
            .library()
            .iter()
            .filter_map(|e| Some((e.rank(&query)?, e)))
            .collect();
        library.sort_by_key(|(rank, _)| *rank);
        out.extend(library.into_iter().take(EACH).map(|(_, e)| Found {
            group: t("Library"),
            icon: if e.kind == "Song" {
                "music"
            } else {
                "file-text"
            },
            name: e.name.clone(),
            about: e.first_line.clone(),
            does: t("Add to run of show"),
            act: Act::Add(e.path.clone()),
        }));

        if let Some(found) = crate::scripture::look(&query, false, cx) {
            out.push(Found {
                group: t("Scripture"),
                icon: "book-open",
                name: found.label.clone(),
                about: found.text(),
                does: t("Show"),
                act: Act::Do(Step::ShowPassage(query.clone())),
            });
        }

        let step = |group, icon, name: String, does, step| Found {
            group,
            icon,
            name,
            about: String::new(),
            does,
            act: Act::Do(step),
        };
        out.extend(
            self.sequences
                .read(cx)
                .list()
                .iter()
                .filter(|a| fits(&a.name))
                .take(EACH)
                .map(|a| {
                    step(
                        t("Actions"),
                        "zap",
                        a.name.clone(),
                        t("Run"),
                        Step::RunAction(a.id),
                    )
                }),
        );
        out.extend(
            settings
                .playlists
                .iter()
                .filter(|p| fits(&p.name))
                .take(EACH)
                .map(|p| {
                    step(
                        t("Playlists"),
                        "list-video",
                        p.name.clone(),
                        t("Play"),
                        Step::PlayPlaylist(p.id),
                    )
                }),
        );
        out.extend(
            self.ui
                .search_media
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .filter(|p| fits(&media_name(p)))
                .take(EACH)
                .map(|p| {
                    let name = media_name(&p);
                    if crate::music::is_audio(&p) {
                        step(t("Media"), "volume-2", name, t("Play"), Step::PlaySound(p))
                    } else {
                        let kind = crate::background_bar::file_icon(&p);
                        step(
                            t("Media"),
                            kind,
                            name,
                            t("Show as background"),
                            Step::PlayBackground(p),
                        )
                    }
                }),
        );
        out.extend(
            self.timers
                .read(cx)
                .list()
                .into_iter()
                .filter(|timer| fits(&timer.name))
                .take(EACH)
                .map(|timer| {
                    step(
                        t("Timers"),
                        "timer",
                        timer.name,
                        t("Start"),
                        Step::StartTimer(timer.id),
                    )
                }),
        );
        out.extend(
            settings
                .messages
                .iter()
                .filter(|m| fits(&m.name) || fits(&m.text))
                .take(EACH)
                .map(|m| {
                    step(
                        t("Messages"),
                        "message-square",
                        m.name.clone(),
                        t("Show"),
                        Step::ShowMessage(m.id),
                    )
                }),
        );
        out.extend(
            settings
                .overlays
                .iter()
                .filter(|o| fits(&o.name))
                .take(EACH)
                .map(|o| {
                    step(
                        t("Overlays"),
                        "layers",
                        o.name.clone(),
                        t("Show"),
                        Step::OverlayOn(o.id, true),
                    )
                }),
        );
        out.extend(
            settings
                .commands
                .iter()
                .filter(|c| fits(&c.name))
                .take(EACH)
                .map(|c| {
                    step(
                        t("Commands"),
                        "send",
                        c.name.clone(),
                        t("Send"),
                        Step::SendCommand(c.id),
                    )
                }),
        );
        let scenes = settings.lights.on.then_some(&settings.lights.scenes);
        out.extend(
            scenes
                .into_iter()
                .flatten()
                .filter(|s| fits(&s.name))
                .take(EACH)
                .map(|s| {
                    step(
                        t("Lights"),
                        "lightbulb",
                        s.name.clone(),
                        t("Go"),
                        Step::Lights(s.id),
                    )
                }),
        );
        out.extend(
            settings
                .looks
                .iter()
                .filter(|l| fits(&l.name))
                .take(EACH)
                .map(|l| {
                    step(
                        t("Looks"),
                        "layers",
                        l.name.clone(),
                        t("Use"),
                        Step::UseLook(l.id),
                    )
                }),
        );
        out.extend(
            document
                .shows()
                .iter()
                .filter(|s| s.matches(&query))
                .take(EACH)
                .map(|s| Found {
                    group: t("Runs of show"),
                    icon: "calendar",
                    name: s.name.clone(),
                    about: s
                        .date
                        .as_deref()
                        .map(crate::shell::show_date)
                        .unwrap_or_default(),
                    does: t("Open"),
                    act: Act::Open(s.path.clone()),
                }),
        );
        out
    }

    /// Does what a result says.
    pub(crate) fn act_on(&mut self, act: Act, cx: &mut Context<Self>) {
        self.ui.popover = None;
        match act {
            Act::Go(cursor) => {
                self.leave_bench(cx);
                if self.screen != Screen::Prepare {
                    self.screen = Screen::Present;
                }
                self.selected_item = cursor.item;
                self.live.update(cx, |l, cx| l.cue(cursor, cx));
            }
            Act::Add(path) => {
                let after = self.after_selected(cx);
                self.add_library_row(&path, after, cx);
            }
            Act::Open(path) => self.open_show(&path, cx),
            Act::Do(step) => {
                let failed = self.sequences.update(cx, |s, cx| s.carry_out(step, cx));
                if let Some(why) = failed {
                    self.document.update(cx, |d, cx| d.tell(why, cx));
                }
            }
        }
        cx.notify();
    }

    /// Enter in the search box: does what the picked result says.
    pub(crate) fn take_search(&mut self, cx: &mut Context<Self>) {
        if let Some(found) = self.search_results(cx).into_iter().nth(self.ui.search_at) {
            self.act_on(found.act, cx);
        }
    }

    /// The search box with what it found.
    pub(crate) fn search_popover(&self, cx: &mut Context<Self>) -> Div {
        let found = self.search_results(cx);
        let typed = !self.show_search.read(cx).text().trim().is_empty();
        let mut list = div()
            .id("search-found")
            .flex()
            .flex_col()
            .max_h(px((f32::from(self.viewport.height) - 200.0).max(200.0)))
            .scrolls_over("search-found");
        if found.is_empty() {
            list = list.child(
                detail(if typed {
                    t("Nothing matches.")
                } else {
                    t("Type part of a name, or words from a song.")
                })
                .p_3(),
            );
        }
        let at = self.ui.search_at.min(found.len().saturating_sub(1));
        let mut group = "";
        for (index, one) in found.into_iter().enumerate() {
            if one.group != group {
                group = one.group;
                list = list.child(heading(group).px_2().pt_3().pb_1());
            }
            let on = index == at;
            let act = one.act.clone();
            list = list.child(
                div()
                    .id(ElementId::Name(format!("found-{index}").into()))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::line())))
                    .on_click(cx.listener(move |this, _, _, cx| this.act_on(act.clone(), cx)))
                    .child(icon(one.icon, 16.0, theme::mist()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(one.name),
                            )
                            .children(
                                (!one.about.is_empty()).then(|| detail(one.about).truncate()),
                            ),
                    )
                    .child(detail(one.does)),
            );
        }
        float()
            .top(px(60.0))
            .left(px((f32::from(self.viewport.width) - 620.0).max(0.0) / 2.0))
            .w(px(620.0))
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(search_box(&self.show_search))
            .child(list)
    }
}
