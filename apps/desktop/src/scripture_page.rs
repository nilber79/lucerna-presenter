//! Finding a Bible passage from Present, and the Library's page of
//! translations.

use crate::language::{t, tf};
use std::sync::Arc;

use gpui::{
    AnyElement, AppContext as _, Context, Div, Focusable, FontWeight, Stateful, Window, div,
    prelude::*, px,
};
use lucerna_storage::settings::ScriptureSetting;

use crate::{
    icons::icon,
    library_lists::{name_cell, row},
    library_screen::{Section, labeled, page, side},
    operator::OperatorWindow,
    scripture,
    scrollbar::Scrolls,
    text_edit::EditorEvent,
    theme,
    ui::{choice, detail, float, heading, icon_button, pill, push_button, search_box, switch},
};

/// The most verses a search for words lists.
const MOST_HITS: usize = 60;

/// What the box finds for what is typed.
enum Results {
    /// Nothing to list: the books, chapters and verses to pick from.
    Browse,
    /// Verses with these words.
    Hits(Vec<lucerna_bible::Hit>),
    /// A passage: the browser is at it.
    Passage {
        book: usize,
        chapter: usize,
        from: usize,
        to: usize,
    },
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
        self.ui.popover = None;
        cx.notify();
        if self.ui.scripture.take().is_some() {
            window.focus(&self.focus, cx);
            return;
        }
        self.ui.scripture = Some(self.screen);
        self.ui.search_at = 0;
        self.passage_search.update(cx, |e, cx| e.set_text("", cx));
        if self.ui.bible_at.is_none() {
            self.browse_to(0, 1, None);
        }
        let handle = self.passage_search.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    /// The book button's words: what it does, its key, and what is on.
    pub(crate) fn scripture_tip(&self, cx: &Context<Self>) -> String {
        let keys = crate::shortcuts::keys_shown("scripture", self.settings.read(cx).get());
        let does = match &self.live.read(cx).snapshot().aside {
            Some(aside) => tf("{} is on. Find another Bible passage", &[&aside.item.name]),
            None => t("Show a Bible passage").to_string(),
        };
        match keys {
            Some(keys) => tf("{does} ({keys})", &[&does, &keys]),
            None => does,
        }
    }

    fn scripture_results(&self, cx: &Context<Self>) -> Results {
        let typed = self.passage_search.read(cx).text().trim().to_string();
        let Some(bible) = scripture::bible(cx) else {
            return Results::Nothing(t("Reading the Bible\u{2026}").into());
        };
        if typed.is_empty() {
            return Results::Browse;
        }
        if let Some(reference) = bible.reference(&typed) {
            let (book, name) = (reference.book, &bible.books[reference.book].name);
            let Some(passage) = bible.passage(&reference) else {
                return Results::Nothing(tf(
                    "{name} has {} chapters, and nothing at \u{201c}{typed}\u{201d}.",
                    &[&name, &(bible.books[book].chapters.len()), &typed],
                ));
            };
            let chapter = passage.verses[0].chapter;
            let mut here = passage.verses.iter().filter(|v| v.chapter == chapter);
            return Results::Passage {
                book,
                chapter,
                from: passage.verses[0].number,
                to: here.next_back().map_or(1, |v| v.number),
            };
        }
        if !bible.books_like(&typed).is_empty() && !typed.contains(' ') {
            return Results::Browse;
        }
        // Drawn many times a second, so searched only when it changes.
        let mut last = self.ui.bible_hits.borrow_mut();
        let hits = match last.as_ref() {
            Some((words, of, hits)) if *words == typed && Arc::ptr_eq(of, &bible) => hits.clone(),
            _ => {
                let hits = bible.find(&typed, MOST_HITS);
                *last = Some((typed.clone(), bible.clone(), hits.clone()));
                hits
            }
        };
        if hits.is_empty() && bible.books_like(&typed).is_empty() {
            Results::Nothing(t("Nothing matches.").into())
        } else if hits.is_empty() {
            Results::Browse
        } else {
            Results::Hits(hits)
        }
    }

    /// Opens a chapter in the browser, scrolled to `verse`.
    fn browse_to(&mut self, book: usize, chapter: usize, verse: Option<usize>) {
        if self.ui.bible_at.map(|(b, _)| b) != Some(book) {
            self.ui.book_scroll.scroll_to_item(book);
        }
        self.ui.bible_at = Some((book, chapter));
        self.ui.bible_picked = verse.map(|v| (v, v));
        match verse {
            // The verse before stays in sight, and there is room for the next.
            Some(verse) => {
                let above = verse.saturating_sub(2);
                self.ui.bible_scroll.scroll_to_top_of_item(above)
            }
            None => self.ui.bible_scroll.set_offset(gpui::Point::default()),
        }
    }

    /// A key in the passage box.
    pub(crate) fn scripture_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        match event {
            EditorEvent::Changed => {
                self.ui.search_at = 0;
                self.follow_typed(cx);
            }
            EditorEvent::Back | EditorEvent::Forward => {
                if self.live.read(cx).snapshot().aside.is_some() {
                    self.step_passage(event == EditorEvent::Forward, cx);
                }
            }
            EditorEvent::Up | EditorEvent::Down => {
                let down = matches!(event, EditorEvent::Down);
                if let Results::Hits(hits) = self.scripture_results(cx) {
                    self.ui.search_at = if down {
                        (self.ui.search_at + 1).min(hits.len() - 1)
                    } else {
                        self.ui.search_at.saturating_sub(1)
                    };
                } else if self.live.read(cx).snapshot().aside.is_some() {
                    self.step_passage(down, cx);
                }
            }
            EditorEvent::Entered => match self.scripture_results(cx) {
                Results::Hits(hits) => {
                    if let Some(hit) = hits.get(self.ui.search_at) {
                        let reference = hit.reference.clone();
                        self.passage_search
                            .update(cx, |e, cx| e.set_text(&reference, cx));
                        self.follow_typed(cx);
                    }
                }
                Results::Browse | Results::Passage { .. } => self.show_picked(cx),
                Results::Nothing(_) => {}
            },
            // Escape closes what is over the box first.
            EditorEvent::Done if self.ui.popover.take().is_none() => {
                self.ui.scripture = None;
            }
            _ => {}
        }
        cx.notify();
    }

    /// The next verse or the one before, on the screens.
    fn step_passage(&mut self, next: bool, cx: &mut Context<Self>) {
        let command = if next {
            lucerna_core::Command::Next
        } else {
            lucerna_core::Command::Previous
        };
        self.live.update(cx, |l, cx| l.apply(command, cx));
        self.follow_screen(cx);
    }

    /// The browser goes along with what is on the screens.
    fn follow_screen(&mut self, cx: &mut Context<Self>) {
        let at = scripture::on_screen(&self.live, cx).and_then(|(shown, slide)| {
            Some((shown.book, shown.chapter, *shown.slides.get(slide)?))
        });
        if let Some((book, chapter, (from, to))) = at {
            self.browse_to(book, chapter, Some(from));
            self.ui.bible_picked = Some((from, to));
        }
    }

    /// The browser goes to the reference or the book being typed.
    fn follow_typed(&mut self, cx: &mut Context<Self>) {
        match self.scripture_results(cx) {
            Results::Passage {
                book,
                chapter,
                from,
                to,
            } => {
                self.browse_to(book, chapter, Some(from));
                self.ui.bible_picked = Some((from, to));
            }
            Results::Browse => {
                let typed = self.passage_search.read(cx).text().trim().to_string();
                let book = scripture::bible(cx)
                    .filter(|_| !typed.is_empty())
                    .and_then(|b| b.books_like(&typed).first().copied());
                if let Some(book) = book {
                    self.browse_to(book, 1, None);
                }
            }
            _ => {}
        }
    }

    /// The picked verses as a reference; the whole chapter if none are.
    fn picked_reference(&self, cx: &Context<Self>) -> Option<String> {
        match self.scripture_results(cx) {
            // What was typed may be more than one stretch of verses.
            Results::Passage { .. } => {
                return Some(self.passage_search.read(cx).text().to_string());
            }
            Results::Hits(hits) => return Some(hits.get(self.ui.search_at)?.reference.clone()),
            Results::Nothing(_) => return None,
            Results::Browse => {}
        }
        let (book, chapter) = self.ui.bible_at?;
        let bible = scripture::bible(cx)?;
        let name = &bible.books.get(book)?.name;
        Some(match self.ui.bible_picked {
            Some((from, to)) if from != to => tf(
                "{name} {chapter}:{from}-{to}",
                &[&name, &chapter, &from, &to],
            ),
            Some((from, _)) => tf("{name} {chapter}:{from}", &[&name, &chapter, &from]),
            None => tf("{name} {chapter}", &[&name, &chapter]),
        })
    }

    /// How many verses were picked in the list, to go on together.
    fn picked_together(&self, cx: &Context<Self>) -> usize {
        match (self.scripture_results(cx), self.ui.bible_picked) {
            (Results::Browse, Some((from, to))) => to - from + 1,
            _ => 1,
        }
    }

    /// Shows the picked verses. The box empties for the next passage.
    fn show_picked(&mut self, cx: &mut Context<Self>) {
        let Some(reference) = self.picked_reference(cx) else {
            return;
        };
        let together = self.picked_together(cx) > 1;
        let done = scripture::show(&self.document, &self.live, &reference, together, cx);
        self.after_showing(done, cx);
        self.passage_search.update(cx, |e, cx| e.set_text("", cx));
    }

    /// Shows one verse at once.
    fn show_verse(&mut self, book: usize, chapter: usize, verse: usize, cx: &mut Context<Self>) {
        let at = (book, chapter, verse);
        let done = scripture::show_verse(&self.document, &self.live, at, cx);
        self.after_showing(done, cx);
        self.passage_search.update(cx, |e, cx| e.set_text("", cx));
    }

    fn after_showing(&mut self, done: Result<(), String>, cx: &mut Context<Self>) {
        match done {
            Ok(()) => self.follow_screen(cx),
            Err(why) => self.document.update(cx, |d, cx| d.tell(why, cx)),
        }
        cx.notify();
    }

    fn add_passage(&mut self, cx: &mut Context<Self>) {
        let Some(typed) = self.picked_reference(cx) else {
            return;
        };
        let together = self.picked_together(cx) > 1;
        let after = self.after_selected(cx);
        self.leave_bench(cx);
        match scripture::add(&self.document, &typed, together, after, cx) {
            Ok(at) => {
                self.selected_item = at;
                self.design = None;
                self.document
                    .update(cx, |d, cx| d.tell(tf("Added {typed}", &[&typed]), cx));
            }
            Err(why) => self.document.update(cx, |d, cx| d.tell(why, cx)),
        }
        cx.notify();
    }

    /// Shows what is on again in a new look, at the verse it is at.
    fn passage_again(&mut self, cx: &mut Context<Self>) {
        let at = scripture::on_screen(&self.live, cx).and_then(|(shown, slide)| {
            Some((shown.book, shown.chapter, shown.slides.get(slide)?.0))
        });
        if let Some(at) = at {
            let done = scripture::show_verse(&self.document, &self.live, at, cx);
            self.after_showing(done, cx);
        }
    }

    /// The box for a passage: search on top, and under it the books, the
    /// chapters and the verses. It stays open, so the verses can go on as
    /// they are read.
    pub(crate) fn scripture_popover(&self, cx: &mut Context<Self>) -> Div {
        let body = match self.scripture_results(cx) {
            Results::Hits(hits) => self.verse_hits(hits, cx).into_any_element(),
            Results::Nothing(why) => div().flex_1().p_3().child(detail(why)).into_any_element(),
            _ => self.bible_browser(cx).into_any_element(),
        };
        let setting = self.settings.read(cx).get().scripture.clone();
        let versions = scripture::list(cx)
            .iter()
            .map(|k| {
                let id = k.id.clone();
                choice(k.name.clone(), move |this: &mut Self, _, cx| {
                    let id = id.clone();
                    this.set_scripture(cx, |s| s.bible = id);
                })
            })
            .collect();
        let short = scripture::in_use(cx).map_or(String::new(), |k| k.short.clone());
        let on = self.live.read(cx).snapshot().aside.clone();
        let picked = self.picked_reference(cx);
        let mut foot = div().flex().items_center().gap_2().child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .children(picked),
        );
        if on.is_some() {
            foot = foot
                .child(
                    icon_button(
                        "passage-back",
                        "chevron-left",
                        t("The verse before (Left)"),
                        false,
                        true,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.step_passage(false, cx))),
                )
                .child(
                    icon_button(
                        "passage-next",
                        "chevron-right",
                        t("The next verse (Right)"),
                        false,
                        true,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.step_passage(true, cx))),
                )
                .child(
                    push_button("passage-off", Some("x"), t("Take it off"), false).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.live
                                .update(cx, |l, cx| l.apply(lucerna_core::Command::ClearSlide, cx));
                            cx.notify();
                        }),
                    ),
                );
        }
        let show = match self.picked_together(cx) {
            1 => t("Show").to_string(),
            n => tf("Show {n} verses together", &[&n]),
        };
        foot = foot
            .child(
                push_button("passage-add", Some("plus"), t("Add to run of show"), false)
                    .on_click(cx.listener(|this, _, _, cx| this.add_passage(cx))),
            )
            .child(
                push_button("passage-show", Some("play"), show, true)
                    .on_click(cx.listener(|this, _, _, cx| this.show_picked(cx))),
            );
        let width = 860.0_f32.min(f32::from(self.viewport.width) - 24.0);
        let height = 520.0_f32.min(f32::from(self.viewport.height) - 130.0);
        float()
            .bottom(px(58.0))
            // On the left, so what the screens show stays in sight.
            .left(px(12.0))
            .w(px(width))
            .h(px(height))
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .occlude()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .child(search_box(&self.passage_search).flex_1())
                    .child(crate::present::info(
                        "passage-info",
                        t("Type a reference such as john 3 16 and press Enter, type words from a \
                         verse, or pick a book, a chapter and a verse. A click picks a verse; a \
                         double-click or Enter puts it on the screens. While a passage is on, \
                         one click moves to another verse, and Left and Right go back and on. \
                         Shift and a click picks several verses, to show together on one slide \
                         or to add to the run of show. Nothing here is put in the run of show unless you add it."),
                    ))
                    .child(self.dropdown("passage-version", short, 100.0, versions, cx))
                    .child(self.dropdown(
                        "passage-template",
                        if setting.template.is_empty() {
                            t("Plain look").to_string()
                        } else {
                            setting.template.clone()
                        },
                        150.0,
                        self.template_choices(cx),
                        cx,
                    ))
                    .child(
                        icon_button("passage-close", "x", t("Close (Esc)"), false, true).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.ui.scripture = None;
                                window.focus(&this.focus, cx);
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(body)
            .child(foot.flex_none())
    }

    fn verse_hits(&self, hits: Vec<lucerna_bible::Hit>, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut list = div()
            .id("passage-found")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .scrolls_over("passage-found");
        for (n, hit) in hits.into_iter().enumerate() {
            let typed = hit.reference.clone();
            let on = n == self.ui.search_at;
            list = list.child(
                div()
                    .id(n)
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
                            .child(hit.reference),
                    )
                    .child(div().flex_1().min_w_0().text_size(px(13.0)).child(hit.text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.passage_search
                            .update(cx, |e, cx| e.set_text(&typed, cx));
                        this.follow_typed(cx);
                        cx.notify();
                    })),
            );
        }
        list
    }

    /// Books, chapters and verses side by side.
    fn bible_browser(&self, cx: &mut Context<Self>) -> Div {
        let Some(bible) = scripture::bible(cx) else {
            return div().flex_1();
        };
        let (book, chapter) = self.ui.bible_at.unwrap_or((0, 1));
        let live = scripture::on_screen(&self.live, cx)
            .and_then(|(s, n)| Some(((s.book, s.chapter), *s.slides.get(n)?)));
        let mut books = div()
            .id("bible-books")
            .w(px(160.0))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.ui.book_scroll);
        for (n, b) in bible.books.iter().enumerate() {
            let on = n == book;
            books = books.child(
                div()
                    .id(n)
                    .px_2()
                    .py(px(5.0))
                    .rounded_md()
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::line())))
                    .child(b.name.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.passage_search.update(cx, |e, cx| e.set_text("", cx));
                        this.browse_to(n, 1, None);
                        cx.notify();
                    })),
            );
        }
        let count = bible.books.get(book).map_or(0, |b| b.chapters.len());
        let mut numbers = div().flex().flex_wrap().gap_1();
        for n in 1..=count {
            let on = n == chapter;
            numbers = numbers.child(
                div()
                    .id(n)
                    .size(px(34.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| {
                        d.bg(theme::raised()).hover(|s| s.bg(theme::line()))
                    })
                    .child(n.to_string())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.passage_search.update(cx, |e, cx| e.set_text("", cx));
                        this.browse_to(book, n, None);
                        cx.notify();
                    })),
            );
        }
        let chapters = div()
            .id("bible-chapters")
            .w(px(200.0))
            .flex_none()
            .h_full()
            .scrolls_over("bible-chapters")
            .child(numbers);
        let picked = self.ui.bible_picked;
        let mut verses = div()
            .id("bible-verses")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.ui.bible_scroll);
        // One row for every number, so a verse's row is where its number
        // says, also after one this translation leaves out.
        let texts = bible
            .books
            .get(book)
            .and_then(|b| b.chapters.get(chapter.saturating_sub(1)))
            .cloned()
            .unwrap_or_default();
        for (n, text) in texts.into_iter().enumerate() {
            let verse = n + 1;
            if text.is_empty() {
                verses = verses.child(div());
                continue;
            }
            let on = picked.is_some_and(|(from, to)| (from..=to).contains(&verse));
            let is_live = live.is_some_and(|(at, (from, to))| {
                at == (book, chapter) && (from..=to).contains(&verse)
            });
            verses = verses.child(
                div()
                    .id(verse)
                    .flex()
                    .gap_2()
                    .px_2()
                    .py(px(6.0))
                    .rounded_md()
                    .border_1()
                    .border_color(if is_live {
                        theme::warm_gold()
                    } else {
                        gpui::transparent_black()
                    })
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::line())))
                    .child(
                        div()
                            .w(px(24.0))
                            .flex_none()
                            .text_size(px(12.0))
                            .text_color(if is_live {
                                theme::warm_gold()
                            } else {
                                theme::mist()
                            })
                            .child(verse.to_string()),
                    )
                    .child(div().flex_1().min_w_0().text_size(px(13.0)).child(text))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                        if e.modifiers().shift {
                            // From the verse picked before to this one.
                            let start = this.ui.bible_picked.map_or(verse, |(from, _)| from);
                            this.passage_search.update(cx, |e, cx| e.set_text("", cx));
                            this.ui.bible_picked = Some((start.min(verse), start.max(verse)));
                            cx.notify();
                        } else if e.click_count() >= 2
                            || this.live.read(cx).snapshot().aside.is_some()
                        {
                            this.show_verse(book, chapter, verse, cx);
                        } else {
                            // Nothing of the Bible is on yet: one click must
                            // not take over the screens.
                            this.passage_search.update(cx, |e, cx| e.set_text("", cx));
                            this.ui.bible_picked = Some((verse, verse));
                            cx.notify();
                        }
                    })),
            );
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap_3()
            .child(books)
            .child(chapters)
            .child(verses)
    }

    /// The templates passages can be made in, as choices.
    fn template_choices(&self, cx: &mut Context<Self>) -> Vec<crate::ui::Choice> {
        // Those made for verses come first.
        let mut templates = self.document.read(cx).templates().to_vec();
        templates.retain(|t| !crate::design_pages::for_messages(t));
        templates.sort_by_key(|t| !crate::design_pages::for_verses(t));
        let names: Vec<String> = templates.into_iter().map(|t| t.name).collect();
        std::iter::once(String::new())
            .chain(names)
            .map(|name| {
                let label = if name.is_empty() {
                    t("Plain look").into()
                } else {
                    name.clone()
                };
                choice(label, move |this: &mut Self, _, cx| {
                    this.choose_passage_template(name.clone(), cx)
                })
            })
            .collect()
    }

    /// Makes passages in another template, the one on the screens too.
    pub(crate) fn choose_passage_template(&mut self, name: String, cx: &mut Context<Self>) {
        self.set_scripture(cx, |s| s.template = name);
        // Once the setting has reached everyone.
        let window = cx.entity();
        cx.defer(move |cx| window.update(cx, |this, cx| this.passage_again(cx)));
    }

    /// Makes a template for passages, chooses it, and opens it to change.
    pub(crate) fn new_passage_template(&mut self, cx: &mut Context<Self>) {
        let taken: Vec<String> = self
            .document
            .read(cx)
            .templates()
            .iter()
            .map(|t| t.name.to_lowercase())
            .collect();
        let name =
            crate::design_pages::free(t("Bible verses"), |n| taken.contains(&n.to_lowercase()));
        let made = scripture::new_template(&name);
        self.document.update(cx, |d, cx| d.save_template(made, cx));
        let chosen = name.clone();
        self.set_scripture(cx, |s| s.template = chosen);
        self.edit_template(&name, cx);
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
            prompt: Some(t("Add").into()),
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
                        tf("Reading {name}\u{2026}", &[&name]),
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
                            if on { t("In use") } else { t("Use") },
                            on,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let id = id.clone();
                            this.set_scripture(cx, |s| s.bible = id);
                        })),
                    )
                    .child(self.delete_button(
                        format!("bible-delete-{}", one.id),
                        t("Delete this Bible from this computer"),
                        cx,
                        move |this, cx| {
                            let settings = this.settings.clone();
                            scripture::remove(&settings, &gone, cx)
                        },
                    )),
            );
        }
        if kept.is_empty() {
            list = list.child(detail(t("No Bible yet. Get one below, or add a file.")).py_3());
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
                            .child(detail(t(offer.about)).truncate()),
                    )
                    .child(
                        push_button(
                            format!("bible-get-{}", offer.short),
                            Some("download"),
                            t("Get"),
                            false,
                        )
                        .when(busy, |d| d.opacity(0.4))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !matches!(this.ui.bible_work, Some(Ok(_))) {
                                this.take_bible(
                                    tf("Getting the {}\u{2026}", &[&offer.name]),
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
            t("Bibles"),
            t(
                "With a Bible here, Present has a book button at the bottom (or press S) to show \
             a passage. \
             The translations offered are free to use. For others, such as the NIV or ESV, \
             you need a file and permission from their owner. Lucerna reads USFX, OSIS, \
             Zefania, OpenSong and FreeShow files.",
            ),
        )
        .child(div().flex_1())
        .child(
            push_button(
                "bible-file",
                Some("folder-open"),
                t("Add a file\u{2026}"),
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
                    .scrolls("bibles")
                    .child(head)
                    .children(work)
                    .child(list)
                    .child(heading(t("Free to get")).pt_4())
                    .child(offers),
            )
            .child(self.scripture_looks(cx))
    }

    /// How passages are shown.
    fn scripture_looks(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let setting = self.settings.read(cx).get().scripture.clone();
        let each = |n: u8| match n {
            0 => t("As many as fit").to_string(),
            1 => t("1 verse").to_string(),
            n => tf("{n} verses", &[&n]),
        };
        let counts = (0..=4)
            .map(|n| {
                choice(each(n), move |this: &mut Self, _, cx| {
                    this.set_scripture(cx, |s| s.each = n)
                })
            })
            .collect();
        side("bible-looks", 330.0)
            .child(heading(t("How passages look")))
            .child(labeled(
                t("On a slide"),
                self.dropdown("bible-each", each(setting.each), 170.0, counts, cx),
            ))
            .child(labeled(
                t("Template"),
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.dropdown(
                        "bible-template",
                        if setting.template.is_empty() {
                            t("Plain look").to_string()
                        } else {
                            setting.template.clone()
                        },
                        138.0,
                        self.template_choices(cx),
                        cx,
                    ))
                    .child({
                        let name = setting.template.clone();
                        icon_button(
                            "bible-template-edit",
                            "pencil",
                            if name.is_empty() {
                                t("The plain look can't be changed. Choose or make a template.")
                                    .to_string()
                            } else {
                                tf("Edit \u{201c}{name}\u{201d}", &[&name])
                            },
                            false,
                            !name.is_empty(),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !name.is_empty() {
                                this.edit_template(&name, cx)
                            }
                        }))
                    }),
            ))
            .child(
                switch("bible-numbers", t("Verse numbers"), setting.numbers).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.set_scripture(cx, |s| s.numbers = !s.numbers)
                    }),
                ),
            )
            .child(
                push_button(
                    "bible-template-new",
                    Some("plus"),
                    t("Make a verse template"),
                    false,
                )
                .tooltip(|_, cx| {
                    crate::present::tooltip_view(
                        t("Makes a template that is ready to use, with a box for the verses and a \
                         box for the reference, and opens it so you can change how they look.")
                            .into(),
                        cx,
                    )
                })
                .on_click(cx.listener(|this, _, _, cx| this.new_passage_template(cx))),
            )
    }
}
