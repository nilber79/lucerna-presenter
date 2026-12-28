//! Finding a song's words: hymns that come with Lucerna while typing, and
//! songs on the internet when asked for. What is picked goes into the
//! library.

use crate::language::{t, tf};
use std::{sync::Arc, time::Duration};

use gpui::{Context, Div, ElementId, Focusable, FontWeight, Task, Window, div, prelude::*, px};
use lucerna_import::words::{self, Found, Source};
use lucerna_storage::library;

use crate::{
    folders,
    operator::OperatorWindow,
    scrollbar::Scrolls,
    text_edit::EditorEvent,
    theme,
    ui::{Popover, detail, float, heading, push_button, search_box},
};

/// How many hymns the list shows at most.
const HYMNS: usize = 60;

/// What the box shows.
#[derive(Default)]
pub(crate) struct FindSong {
    /// The row that is picked.
    pub(crate) picked: usize,
    online: Online,
}

/// What came from the internet.
#[derive(Default)]
enum Online {
    /// Nothing was asked for.
    #[default]
    Quiet,
    /// Waiting for the answer to these words.
    Asking(#[allow(dead_code, reason = "dropping it ends the wait")] Task<()>),
    /// What was asked, and the songs, or why there are none.
    Answer(String, Result<Vec<Arc<Found>>, &'static str>),
}

/// Asks LRCLIB. It gets the words that were typed and nothing else.
fn look(typed: &str) -> Result<Vec<Arc<Found>>, &'static str> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    let answer = agent
        .get(words::LRCLIB)
        .query("q", typed)
        .header("User-Agent", "Lucerna-Presenter")
        .call();
    let mut answer = answer.map_err(|error| {
        eprintln!("Could not look for songs: {error}");
        match error {
            ureq::Error::StatusCode(_) => t("The song search is busy. Try again in a minute."),
            _ => t("No answer. Check the internet connection."),
        }
    })?;
    let text = answer
        .body_mut()
        .read_to_string()
        .map_err(|_| t("The answer broke off. Try again."))?;
    let found = words::from_lrclib(&text).ok_or(t(
        "The song search gave an answer Lucerna can\u{2019}t read.",
    ))?;
    Ok(found.into_iter().map(Arc::new).collect())
}

impl OperatorWindow {
    pub(crate) fn open_find_song(
        &mut self,
        also_add: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ui.find_song = FindSong::default();
        self.ui.popover = Some(Popover::FindSong(also_add));
        self.song_search.update(cx, |e, cx| e.set_text("", cx));
        let handle = self.song_search.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn find_song_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        match event {
            EditorEvent::Changed => self.ui.find_song.picked = 0,
            EditorEvent::Entered => self.ask_for_songs(cx),
            EditorEvent::Up => self.pick_found_song(false, cx),
            EditorEvent::Down => self.pick_found_song(true, cx),
            _ => {}
        }
        cx.notify();
    }

    /// Asks for what was typed on the internet.
    pub(crate) fn ask_for_songs(&mut self, cx: &mut Context<Self>) {
        let typed = self.song_search.read(cx).text().trim().to_string();
        if typed.is_empty() {
            return;
        }
        let asked = typed.clone();
        let work = cx.background_spawn(async move { look(&asked) });
        self.ui.find_song.online = Online::Asking(cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                this.ui.find_song.online = Online::Answer(typed, answer);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The rows of the list: hymns, then songs from the internet.
    fn found_songs(&self, cx: &gpui::App) -> (Vec<&Found>, usize) {
        let typed = self.song_search.read(cx).text().to_string();
        let mut rows = words::hymns(&typed);
        rows.truncate(HYMNS);
        let hymns = rows.len();
        if let Online::Answer(_, Ok(found)) = &self.ui.find_song.online {
            rows.extend(found.iter().map(|f| &**f));
        }
        (rows, hymns)
    }

    pub(crate) fn pick_found_song(&mut self, down: bool, cx: &mut Context<Self>) {
        let last = self.found_songs(cx).0.len().saturating_sub(1);
        let at = self.ui.find_song.picked;
        self.ui.find_song.picked = if down {
            (at + 1).min(last)
        } else {
            at.saturating_sub(1)
        };
        cx.notify();
    }

    /// Puts the picked song in the library.
    fn keep_found_song(&mut self, cx: &mut Context<Self>) {
        let (rows, _) = self.found_songs(cx);
        let Some(found) = rows.get(self.ui.find_song.picked) else {
            return;
        };
        let mut item = found.item();
        let font = crate::new_font::chosen(&self.settings, cx);
        crate::new_font::on_item(&mut item, font.as_deref());
        item.library_id = Some(format!("{:016x}", crate::document::new_id()));
        let also_add = self.ui.popover == Some(Popover::FindSong(true));
        let name = item.name.clone();
        let (path, told) = match library::add_new(&folders::library(), &[item]) {
            Ok((added, _)) => match added.into_iter().next() {
                Some(path) => (
                    Some(path),
                    tf("\u{201c}{name}\u{201d} is in your library", &[&name]),
                ),
                None => (
                    None,
                    tf(
                        "\u{201c}{name}\u{201d} was in your library already",
                        &[&name],
                    ),
                ),
            },
            Err(why) => (None, tf("Could not write to the library: {why}", &[&why])),
        };
        self.ui.popover = None;
        self.document.update(cx, |d, cx| {
            d.reload_library(cx);
            d.tell(told, cx);
        });
        if let Some(path) = path {
            if also_add {
                let after = self.after_selected(cx);
                self.add_library_row(&path, after, cx);
            } else {
                self.ui.picked_show = Some(path);
            }
        }
        cx.notify();
    }

    pub(crate) fn find_song_popover(&self, cx: &mut Context<Self>) -> Div {
        let height = (f32::from(self.viewport.height) - 260.0).clamp(240.0, 560.0);
        let (rows, hymns) = self.found_songs(cx);
        let at = self.ui.find_song.picked.min(rows.len().saturating_sub(1));
        let mut list = div()
            .id("song-found")
            .w(px(330.0))
            .flex_none()
            .flex()
            .flex_col()
            .h(px(height))
            .scrolls_over("song-found");
        if hymns > 0 {
            list = list.child(
                heading(t("Hymns in the public domain"))
                    .px_2()
                    .pt_1()
                    .pb_1(),
            );
        }
        for (n, found) in rows.iter().enumerate() {
            if n == hymns {
                list = list.child(heading(t("From LRCLIB")).px_2().pt_3().pb_1());
            }
            list = list.child(
                div()
                    .id(ElementId::Name(format!("song-found-{n}").into()))
                    .px_2()
                    .py(px(5.0))
                    .rounded_md()
                    .cursor_pointer()
                    .when(n == at, |d| d.bg(theme::selected()))
                    .when(n != at, |d| d.hover(|s| s.bg(theme::line())))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                        this.ui.find_song.picked = n;
                        if e.click_count() == 2 {
                            this.keep_found_song(cx);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(found.title.clone()),
                    )
                    .child(detail(found.by.clone()).truncate()),
            );
        }
        let typed = self.song_search.read(cx).text().trim().to_string();
        let more = match &self.ui.find_song.online {
            _ if typed.is_empty() => None,
            Online::Quiet => Some(t("Press Enter to look on the internet too.")),
            Online::Asking(_) => Some(t("Looking on the internet\u{2026}")),
            Online::Answer(_, Err(why)) => Some(*why),
            Online::Answer(asked, Ok(_)) if *asked != typed => {
                Some(t("Press Enter to look for this on the internet."))
            }
            Online::Answer(_, Ok(found)) if found.is_empty() => Some(t("Nothing on the internet.")),
            Online::Answer(..) => None,
        };
        list = list.children(more.map(|more| detail(more).px_2().py_3()));

        let mut words = div()
            .id("song-words")
            .flex_1()
            .min_w_0()
            .h(px(height))
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .border_l_1()
            .border_color(theme::line_strong())
            .scrolls_over("song-words");
        if let Some(found) = rows.get(at) {
            words = words.child(
                div()
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(found.title.clone()),
                    )
                    .child(detail(found.by.clone())),
            );
            if found.source == Source::Lrclib {
                words = words.child(detail(t(
                    "Typed in by listeners, so read it through. Showing it in public needs a \
                     license, such as your church\u{2019}s CCLI license.",
                )));
                if found.guessed {
                    words = words.child(detail(t(
                        "Verses and choruses weren\u{2019}t marked in these words. Lucerna \
                         assigned them automatically, so check the parts and their order too.",
                    )));
                }
            }
            for part in &found.song.parts {
                words = words.child(
                    div()
                        .child(heading(part.name.clone()))
                        .children(part.text.lines().map(|l| div().child(l.to_string()))),
                );
            }
        }
        let keep = if self.ui.popover == Some(Popover::FindSong(true)) {
            t("Add it")
        } else {
            t("Add to library")
        };
        float()
            .top(px(70.0))
            .left(px(
                ((f32::from(self.viewport.width) - 860.0) / 2.0).max(12.0)
            ))
            .w(px(860.0))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(search_box(&self.song_search))
                    .child(
                        push_button("song-ask", Some("globe"), t("Search the web"), false)
                            .on_click(cx.listener(|this, _, _, cx| this.ask_for_songs(cx))),
                    ),
            )
            .child(div().flex().gap_2().child(list).child(words))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .child(
                        push_button("song-cancel", None, t("Cancel"), false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.ui.popover = None;
                                cx.notify();
                            },
                        )),
                    )
                    .when(!rows.is_empty(), |d| {
                        d.child(
                            push_button("song-keep", Some("plus"), keep, true)
                                .on_click(cx.listener(|this, _, _, cx| this.keep_found_song(cx))),
                        )
                    }),
            )
    }
}
