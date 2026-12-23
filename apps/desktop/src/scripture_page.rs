//! Finding a Bible passage from Present, and the Library's page of
//! translations.

use gpui::{
    AnyElement, AppContext as _, Context, Div, ElementId, Focusable, FontWeight, Stateful, Window,
    div, prelude::*, px,
};
use lucerna_storage::settings::ScriptureSetting;

use crate::{
    icons::icon,
    library_lists::{name_cell, row},
    library_screen::{Section, labeled, page, side},
    operator::{OperatorWindow, Screen},
    scripture::{self, Looked},
    text_edit::EditorEvent,
    theme,
    ui::{Popover, choice, detail, float, heading, pill, push_button, search_box, switch},
};

/// The most verses a search for words lists.
const MOST_HITS: usize = 60;

/// What the box finds for what is typed.
enum Results {
    /// Nothing typed that could be found yet.
    Hint,
    /// Books a name could become, and verses with these words.
    Lists(Vec<String>, Vec<lucerna_bible::Hit>),
    Passage(Looked),
    Nothing(String),
}

impl OperatorWindow {
    /// Opens the box for a passage, with the keyboard in it.
    pub(crate) fn open_scripture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if scripture::list(cx).is_empty() {
            self.go_to(Section::Bibles, cx);
            return;
        }
        self.finish_typing(cx);
        self.toggle_popover(Popover::Scripture, cx);
        if self.ui.popover != Some(Popover::Scripture) {
            return;
        }
        self.ui.search_at = 0;
        self.show_search.update(cx, |e, cx| e.set_text("", cx));
        let handle = self.show_search.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn scripture_results(&self, cx: &Context<Self>) -> Results {
        let typed = self.show_search.read(cx).text().trim().to_string();
        let Some(bible) = scripture::bible(cx) else {
            return Results::Nothing("Reading the Bible\u{2026}".into());
        };
        if typed.is_empty() {
            return Results::Hint;
        }
        if let Some(looked) = scripture::look(&typed, cx) {
            return Results::Passage(looked);
        }
        if let Some(reference) = bible.reference(&typed) {
            let book = &bible.books[reference.book];
            return Results::Nothing(format!(
                "{} has {} chapters, and nothing at \u{201c}{typed}\u{201d}.",
                book.name,
                book.chapters.len()
            ));
        }
        let books: Vec<String> = bible
            .books_like(&typed)
            .into_iter()
            .take(8)
            .map(|b| bible.books[b].name.clone())
            .collect();
        let hits = if books.is_empty() || typed.contains(' ') {
            bible.find(&typed, MOST_HITS)
        } else {
            Vec::new()
        };
        if books.is_empty() && hits.is_empty() {
            Results::Nothing("Nothing matches.".into())
        } else {
            Results::Lists(books, hits)
        }
    }

    /// A key in the passage box.
    pub(crate) fn scripture_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        match event {
            EditorEvent::Changed => self.ui.search_at = 0,
            EditorEvent::Up => self.ui.search_at = self.ui.search_at.saturating_sub(1),
            EditorEvent::Down => {
                let count = match self.scripture_results(cx) {
                    Results::Passage(looked) => looked.slides.len(),
                    Results::Lists(books, hits) => books.len() + hits.len(),
                    _ => 0,
                };
                self.ui.search_at = (self.ui.search_at + 1).min(count.saturating_sub(1));
            }
            EditorEvent::Entered => {
                let at = self.ui.search_at;
                match self.scripture_results(cx) {
                    Results::Passage(_) => self.show_passage(at, cx),
                    Results::Lists(books, hits) => {
                        let reference = match books.get(at) {
                            Some(book) => Some(format!("{book} ")),
                            None => hits.get(at - books.len()).map(|h| h.reference.clone()),
                        };
                        if let Some(reference) = reference {
                            self.type_reference(reference, cx);
                        }
                    }
                    _ => {}
                }
            }
            EditorEvent::Done => self.ui.popover = None,
            _ => {}
        }
        cx.notify();
    }

    /// Puts a book or a found verse in the box.
    fn type_reference(&mut self, reference: String, cx: &mut Context<Self>) {
        self.ui.search_at = 0;
        self.show_search
            .update(cx, |e, cx| e.set_text(&reference, cx));
        cx.notify();
    }

    /// Shows the typed passage, from slide `slide`.
    fn show_passage(&mut self, slide: usize, cx: &mut Context<Self>) {
        let typed = self.show_search.read(cx).text().to_string();
        let picked = self.after_selected(cx);
        self.leave_bench(cx);
        match scripture::show(&self.document, &self.live, &typed, slide, picked, cx) {
            Ok(at) => {
                self.selected_item = at;
                self.design = None;
                self.screen = Screen::Present;
                self.ui.popover = None;
            }
            Err(why) => self.document.update(cx, |d, cx| d.tell(why, cx)),
        }
        cx.notify();
    }

    fn add_passage(&mut self, cx: &mut Context<Self>) {
        let typed = self.show_search.read(cx).text().to_string();
        let after = self.after_selected(cx);
        self.leave_bench(cx);
        match scripture::add(&self.document, &typed, after, cx) {
            Ok(at) => {
                self.selected_item = at;
                self.design = None;
                self.ui.popover = None;
            }
            Err(why) => self.document.update(cx, |d, cx| d.tell(why, cx)),
        }
        cx.notify();
    }

    /// The box for a passage, with what it found.
    pub(crate) fn scripture_popover(&self, cx: &mut Context<Self>) -> Div {
        let at = self.ui.search_at;
        let mut list = div()
            .id("passage-found")
            .flex()
            .flex_col()
            .max_h(px((f32::from(self.viewport.height) - 270.0).max(200.0)))
            .overflow_y_scroll();
        let line = |id: String, on: bool, name: String, about: Option<String>| {
            div()
                .id(ElementId::Name(id.into()))
                .flex()
                .flex_none()
                .gap_3()
                .px_2()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .when(on, |d| d.bg(theme::selected()))
                .when(!on, |d| d.hover(|s| s.bg(theme::line())))
                .child(
                    div()
                        .w(px(150.0))
                        .flex_none()
                        .font_weight(FontWeight::MEDIUM)
                        .child(name),
                )
                .children(
                    about.map(|text| div().flex_1().min_w_0().text_size(px(13.0)).child(text)),
                )
        };
        let mut foot = div().flex().items_center().gap_2();
        match self.scripture_results(cx) {
            Results::Hint => {
                list = list.child(
                    detail(
                        "Type a reference, such as john 3 16, ps 23 or 1 cor 13 4-7. Or type \
                         words from a verse.",
                    )
                    .p_3(),
                );
            }
            Results::Nothing(why) => list = list.child(detail(why).p_3()),
            Results::Lists(books, hits) => {
                let count = books.len();
                for (n, book) in books.into_iter().enumerate() {
                    let typed = format!("{book} ");
                    list = list.child(line(format!("book-{n}"), n == at, book, None).on_click(
                        cx.listener(move |this, _, _, cx| this.type_reference(typed.clone(), cx)),
                    ));
                }
                for (n, hit) in hits.into_iter().enumerate() {
                    let typed = hit.reference.clone();
                    list =
                        list.child(
                            line(
                                format!("verse-{n}"),
                                count + n == at,
                                hit.reference,
                                Some(hit.text),
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| this.type_reference(typed.clone(), cx),
                            )),
                        );
                }
            }
            Results::Passage(looked) => {
                let at = at.min(looked.slides.len() - 1);
                for (n, verses) in looked.slides.iter().enumerate() {
                    list = list.child(
                        line(
                            format!("passage-{n}"),
                            n == at,
                            looked.slide_label(n),
                            Some(scripture::words(verses)),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.show_passage(n, cx))),
                    );
                }
                let count = looked.slides.len();
                foot = foot
                    .child(div().flex_1().child(detail(if count == 1 {
                        "1 slide".to_string()
                    } else {
                        format!("{count} slides")
                    })))
                    .child(
                        push_button("passage-add", Some("plus"), "Add to run of show", false)
                            .on_click(cx.listener(|this, _, _, cx| this.add_passage(cx))),
                    )
                    .child(
                        push_button("passage-show", Some("play"), "Show", true)
                            .on_click(cx.listener(move |this, _, _, cx| this.show_passage(at, cx))),
                    );
            }
        }
        let used = scripture::in_use(cx).map(|k| k.id.clone());
        let kept = scripture::list(cx).to_vec();
        let several = kept.len() > 1;
        let mut versions = div().flex().flex_wrap().gap_2();
        for one in kept.into_iter().filter(|_| several) {
            let id = one.id.clone();
            versions = versions.child(
                pill(
                    format!("version-{}", one.id),
                    one.short,
                    used.as_ref() == Some(&one.id),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let id = id.clone();
                    this.set_scripture(cx, |s| s.bible = id);
                })),
            );
        }
        float()
            .top(px(60.0))
            .left(px((f32::from(self.viewport.width) - 680.0).max(0.0) / 2.0))
            .w(px(680.0))
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(search_box(&self.show_search))
            .when(several, |d| d.child(versions))
            .child(list)
            .child(foot)
    }

    fn set_scripture(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut ScriptureSetting)) {
        self.settings
            .update(cx, |s, cx| s.update(|s| change(&mut s.scripture), cx));
        cx.notify();
    }

    /// Gets or reads a translation without holding up the show.
    fn take_bible(
        &mut self,
        what: String,
        work: impl FnOnce() -> Result<(), String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.ui.bible_work = Some(Ok(what));
        cx.spawn(async move |this, cx| {
            let done = cx.background_spawn(async move { work() }).await;
            this.update(cx, |this, cx| {
                this.ui.bible_work = done.err().map(Err);
                // A new one doesn't take the place of the one in use.
                if let Some(used) = scripture::in_use(cx).map(|k| k.id.clone()) {
                    this.set_scripture(cx, |s| s.bible = used);
                }
                let settings = this.settings.clone();
                scripture::reload(&settings, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn choose_bible_file(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Add".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    this.take_bible(
                        format!("Reading {name}\u{2026}"),
                        move || scripture::add_file(&path),
                        cx,
                    )
                });
            }
        })
        .detach();
    }

    /// The Library's translations, and how passages are shown.
    pub(crate) fn bibles_section(&self, cx: &mut Context<Self>) -> Div {
        let busy = matches!(self.ui.bible_work, Some(Ok(_)));
        let kept = scripture::list(cx).to_vec();
        let used = scripture::in_use(cx).map(|k| k.id.clone());
        let mut list = div().flex().flex_col();
        for one in &kept {
            let on = used.as_ref() == Some(&one.id);
            let (id, gone) = (one.id.clone(), one.id.clone());
            list = list.child(
                row()
                    .child(name_cell(260.0).child(one.name.clone()))
                    .child(name_cell(90.0).child(one.short.clone()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(detail(one.rights.clone()).truncate()),
                    )
                    .child(
                        pill(
                            format!("bible-use-{}", one.id),
                            if on { "In use" } else { "Use" },
                            on,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let id = id.clone();
                            this.set_scripture(cx, |s| s.bible = id);
                        })),
                    )
                    .child(self.delete_button(
                        format!("bible-delete-{}", one.id),
                        "Delete this Bible from this computer",
                        cx,
                        move |this, cx| {
                            let settings = this.settings.clone();
                            scripture::remove(&settings, &gone, cx)
                        },
                    )),
            );
        }
        if kept.is_empty() {
            list = list.child(detail("No Bible yet. Get one below, or add a file.").py_3());
        }
        let mut offers = div().flex().flex_col();
        for offer in scripture::OFFERS
            .iter()
            .filter(|o| !kept.iter().any(|k| k.id == o.short))
        {
            offers = offers.child(
                row()
                    .child(name_cell(260.0).child(offer.name))
                    .child(name_cell(90.0).child(offer.short))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(detail(offer.about).truncate()),
                    )
                    .child(
                        push_button(
                            format!("bible-get-{}", offer.short),
                            Some("download"),
                            "Get",
                            false,
                        )
                        .when(busy, |d| d.opacity(0.4))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !matches!(this.ui.bible_work, Some(Ok(_))) {
                                this.take_bible(
                                    format!("Getting the {}\u{2026}", offer.name),
                                    move || scripture::fetch(offer),
                                    cx,
                                );
                            }
                        })),
                    ),
            );
        }
        let work: Option<AnyElement> = self.ui.bible_work.as_ref().map(|work| match work {
            Ok(what) => detail(what.clone()).into_any_element(),
            Err(why) => div()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(13.0))
                .child(icon("triangle-alert", 16.0, theme::alert()))
                .child(why.clone())
                .into_any_element(),
        });
        let head = page(
            "Bibles",
            "With a Bible here, Present has a book button (or press S) to show a passage. \
             The translations offered are free to use. For others, such as the NIV or ESV, \
             you need a file and permission from their owner. Lucerna reads USFX, OSIS, \
             Zefania, OpenSong and FreeShow files.",
        )
        .child(div().flex_1())
        .child(
            push_button(
                "bible-file",
                Some("folder-open"),
                "Add a file\u{2026}",
                true,
            )
            .on_click(cx.listener(|this, _, _, cx| this.choose_bible_file(cx))),
        );
        div()
            .size_full()
            .flex()
            .child(
                div()
                    .id("bibles")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_5()
                    .overflow_y_scroll()
                    .child(head)
                    .children(work)
                    .child(list)
                    .child(heading("Free to get").pt_4())
                    .child(offers),
            )
            .child(self.scripture_looks(cx))
    }

    /// How passages are shown.
    fn scripture_looks(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let setting = self.settings.read(cx).get().scripture.clone();
        let each = |n: u8| match n {
            0 => "As many as fit".to_string(),
            1 => "1 verse".to_string(),
            n => format!("{n} verses"),
        };
        let counts = (0..=4)
            .map(|n| {
                choice(each(n), move |this: &mut Self, _, cx| {
                    this.set_scripture(cx, |s| s.each = n)
                })
            })
            .collect();
        let templates = std::iter::once(String::new())
            .chain(
                self.document
                    .read(cx)
                    .templates()
                    .iter()
                    .map(|t| t.name.clone()),
            )
            .map(|name| {
                let label = if name.is_empty() {
                    "None".into()
                } else {
                    name.clone()
                };
                choice(label, move |this: &mut Self, _, cx| {
                    let name = name.clone();
                    this.set_scripture(cx, |s| s.template = name)
                })
            })
            .collect();
        side("bible-looks", 330.0)
            .child(heading("How passages look"))
            .child(labeled(
                "On a slide",
                self.dropdown("bible-each", each(setting.each), 170.0, counts, cx),
            ))
            .child(labeled(
                "Template",
                self.dropdown(
                    "bible-template",
                    if setting.template.is_empty() {
                        "None".to_string()
                    } else {
                        setting.template.clone()
                    },
                    170.0,
                    templates,
                    cx,
                ),
            ))
            .child(
                switch("bible-numbers", "Verse numbers", setting.numbers).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.set_scripture(cx, |s| s.numbers = !s.numbers)
                    }),
                ),
            )
            .child(detail(
                "In a template, the box named Words gets the verses and the box named \
                 Reference gets where they are from.",
            ))
    }
}
