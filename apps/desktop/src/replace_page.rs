//! The Library's Find and replace page: a word changed in every song and
//! presentation at once, after a look at each line.

use crate::language::{t, tf};
use std::collections::HashSet;

use gpui::{Context, Div, ElementId, FontWeight, Task, div, prelude::*, px};
use lucerna_core::{Find, FoundLine, Item, ItemKind};
use lucerna_storage::library;

use crate::{
    icons::icon,
    library_screen::page,
    operator::OperatorWindow,
    scrollbar::Scrolls,
    theme,
    ui::{Field, detail, push_button, switch},
};

/// A song or presentation with the words in it.
struct Hit {
    /// As it was found.
    item: Item,
    lines: Vec<FoundLine>,
}

impl Hit {
    /// Names it among all: by its library id, or its row.
    fn key(&self) -> String {
        match &self.item.library_id {
            Some(id) => id.clone(),
            None => format!("row-{}", self.item.id.0),
        }
    }
}

/// What the page has open.
#[derive(Default)]
pub(crate) struct Replace {
    pub(crate) find: Find,
    pub(crate) with: String,
    /// What was found; `None` before anything was looked for.
    hits: Option<Vec<Hit>>,
    /// Those the operator leaves as they are.
    left: HashSet<String>,
    /// What the last replacing changed, as it was before.
    before: Option<Vec<Item>>,
    _looking: Option<Task<()>>,
}

impl OperatorWindow {
    /// Looks for the words in the library and the open run of show.
    pub(crate) fn find_words(&mut self, cx: &mut Context<Self>) {
        let find = self.ui.replace.find.clone();
        let with = self.ui.replace.with.clone();
        self.ui.replace.left.clear();
        if find.words.is_empty() {
            self.ui.replace.hits = None;
            self.ui.replace._looking = None;
            cx.notify();
            return;
        }
        let document = self.document.read(cx);
        let files: Vec<_> = document.library().iter().map(|e| e.path.clone()).collect();
        // Rows from the library change with it.
        let rows: Vec<Item> = document
            .presentation()
            .items
            .iter()
            .filter(|i| i.library_id.is_none() && i.kind == ItemKind::Slides)
            .cloned()
            .collect();
        let found = cx.background_executor().spawn(async move {
            files
                .iter()
                .filter_map(|path| library::open(path).ok())
                .chain(rows)
                .filter_map(|item| {
                    let mut lines = find.lines(&item, &with);
                    // Those that read like that already.
                    lines.retain(|l| l.line != l.after);
                    (!lines.is_empty()).then_some(Hit { item, lines })
                })
                .collect::<Vec<_>>()
        });
        self.ui.replace._looking = Some(cx.spawn(async move |this, cx| {
            let hits = found.await;
            let _ = this.update(cx, |this, cx| {
                this.ui.replace.hits = Some(hits);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn replace_words(&mut self, cx: &mut Context<Self>) {
        let replace = &mut self.ui.replace;
        let Some(hits) = replace.hits.take() else {
            return;
        };
        let before: Vec<Item> = hits
            .into_iter()
            .filter(|h| !replace.left.contains(&h.key()))
            .map(|h| h.item)
            .collect();
        let after: Vec<Item> = before
            .iter()
            .cloned()
            .map(|mut item| {
                replace.find.replace(&mut item, &replace.with);
                item
            })
            .collect();
        let count = after.len();
        if self.put_words(&after, cx) {
            self.ui.replace.before = Some(before);
            let said = match count {
                1 => t("Replaced in 1 song or presentation").to_string(),
                n => tf("Replaced in {n} songs and presentations", &[&n]),
            };
            self.document.update(cx, |d, cx| d.tell(said, cx));
        }
        self.find_words(cx);
    }

    fn undo_replace(&mut self, cx: &mut Context<Self>) {
        if let Some(before) = self.ui.replace.before.take() {
            self.put_words(&before, cx);
            self.document
                .update(cx, |d, cx| d.tell(t("Put the old words back").into(), cx));
        }
        self.find_words(cx);
    }

    fn put_words(&mut self, items: &[Item], cx: &mut Context<Self>) -> bool {
        let (library, rows): (Vec<Item>, Vec<Item>) = items
            .iter()
            .cloned()
            .partition(|item| item.library_id.is_some());
        self.document
            .update(cx, |d, cx| d.put_back(&library, &rows, cx))
    }

    pub(crate) fn replace_section(&self, cx: &mut Context<Self>) -> Div {
        let replace = &self.ui.replace;
        let find = &replace.find;
        let input = |label: &'static str, field: gpui::AnyElement| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(detail(label))
                .child(
                    div()
                        .h(px(38.0))
                        .px_3()
                        .flex()
                        .items_center()
                        .rounded_md()
                        .border_1()
                        .border_color(theme::line_strong())
                        .bg(theme::raised())
                        .child(field),
                )
        };
        let hits = replace.hits.as_deref().unwrap_or_default();
        let picked: Vec<&Hit> = hits
            .iter()
            .filter(|h| !replace.left.contains(&h.key()))
            .collect();
        let times: usize = picked.iter().flat_map(|h| &h.lines).map(|l| l.times).sum();
        let changes = times > 0;
        let verb = if replace.with.is_empty() {
            t("Remove")
        } else {
            t("Replace")
        };
        let button = push_button(
            "replace-now",
            Some("check"),
            match times {
                0 => verb.to_string(),
                1 => tf("{verb} 1", &[&verb]),
                n => tf("{verb} all {n}", &[&verb, &n]),
            },
            changes,
        );
        let button = if changes {
            button.on_click(cx.listener(|this, _, _, cx| this.replace_words(cx)))
        } else {
            button.opacity(0.5)
        };
        let mut list = div()
            .id("replace-list")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .scrolls("replace-list");
        if replace.hits.is_some() && hits.is_empty() {
            list = list.child(detail(tf(
                "No song or presentation has \u{201c}{}\u{201d} to change.",
                &[&find.words],
            )));
        }
        // Each line is a few elements; this many are more than anyone reads.
        for hit in hits.iter().take(200) {
            list = list.child(self.replace_hit(hit, cx));
        }
        if hits.len() > 200 {
            list = list.child(detail(tf("And {} more.", &[&(hits.len() - 200)])));
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
            .child(
                page(
                    t("Find and replace"),
                    t(
                        "Changes a word or a line in every song and presentation of the library, \
                     and in the open run of show. You see every line first, and can leave some \
                     as they are. Titles, templates and Bible translations stay the same.",
                    ),
                )
                .child(div().flex_1())
                .children(replace.before.is_some().then(|| {
                    push_button("replace-undo", Some("undo-2"), t("Undo the last"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.undo_replace(cx)))
                }))
                .child(button),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(input(
                        t("Find"),
                        self.field(
                            Field::FindWords,
                            &find.words,
                            t("Type the words to find"),
                            cx,
                        ),
                    ))
                    .child(input(
                        t("Replace with"),
                        self.field(
                            Field::ReplaceWords,
                            &replace.with,
                            t("Type the new words, or leave it empty to remove them"),
                            cx,
                        ),
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_5()
                    .child(
                        switch("find-case", t("Match capitals"), find.match_case).on_click(
                            cx.listener(|this, _, _, cx| {
                                let find = &mut this.ui.replace.find;
                                find.match_case = !find.match_case;
                                this.find_words(cx);
                            }),
                        ),
                    )
                    .child(
                        switch("find-whole", t("Whole words only"), find.whole_words).on_click(
                            cx.listener(|this, _, _, cx| {
                                let find = &mut this.ui.replace.find;
                                find.whole_words = !find.whole_words;
                                this.find_words(cx);
                            }),
                        ),
                    ),
            )
            .child(list)
    }

    fn replace_hit(&self, hit: &Hit, cx: &mut Context<Self>) -> Div {
        let key = hit.key();
        let on = !self.ui.replace.left.contains(&key);
        let song = hit.item.song.is_some();
        let mut lines = div().flex().flex_col().gap_1().pl(px(34.0));
        for line in &hit.lines {
            lines = lines.child(
                div()
                    .flex()
                    .gap_3()
                    .text_size(px(13.0))
                    .child(
                        detail(line.place.clone())
                            .w(px(80.0))
                            .flex_none()
                            .truncate(),
                    )
                    .child(div().flex_1().min_w_0().child(line.line.clone()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(theme::soft_gold())
                            .child(line.after.clone()),
                    ),
            );
        }
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(theme::line())
            .when(!on, |d| d.opacity(0.5))
            .child(
                div()
                    .id(ElementId::Name(format!("hit-{key}").into()))
                    .flex()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let left = &mut this.ui.replace.left;
                        if !left.remove(&key) {
                            left.insert(key.clone());
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size(px(20.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .border_1()
                            .border_color(theme::line_strong())
                            .when(on, |d| {
                                d.bg(theme::selected()).child(icon(
                                    "check",
                                    14.0,
                                    theme::soft_white(),
                                ))
                            }),
                    )
                    .child(icon(
                        if song { "music" } else { "file-text" },
                        16.0,
                        theme::mist(),
                    ))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(hit.item.name.clone()),
                    )
                    .children(
                        hit.item
                            .library_id
                            .is_none()
                            .then(|| detail(t("only in the open run of show"))),
                    ),
            )
            .child(lines)
    }
}
