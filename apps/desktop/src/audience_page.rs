//! Where the operator works with questions and polls from the people in the
//! room: under the messages in Present, and on a page of their own in Setup.

use gpui::{ClipboardItem, Context, Div, ElementId, Stateful, div, prelude::*, px};
use lucerna_core::{
    Color, OverlayKind,
    audience::{AudienceLook, MOST_OPTIONS, Poll},
};
use lucerna_storage::settings::AudienceSetting;

use crate::{
    arrange::{Arranged, hidden_note, listed_button},
    audience::{ON_SCREEN, Showing},
    commands_page::told,
    icons::icon,
    language::{t, tf},
    library_screen::{Section, labeled, page, pick_side},
    lights::{alert, editor, head},
    metronome::add_on,
    monitors::side_row,
    operator::OperatorWindow,
    scrollbar::Scrolls,
    slide_editor::HexTarget,
    theme,
    ui::{Field, choice, detail, heading, icon_button, push_button, switch},
};

/// How many questions Present lists; the rest is in Setup.
const LISTED: usize = 30;

/// "3 votes so far", or nothing before the first.
fn votes(voters: usize, open: bool) -> String {
    match (voters, open) {
        (0, true) => t("Voting is open").into(),
        (0, false) => String::new(),
        (n, true) => tf("Voting is open, votes: {n}", &[&n]),
        (n, false) => tf("Votes: {n}", &[&n]),
    }
}

fn name_of(poll: &Poll) -> String {
    if poll.question.trim().is_empty() {
        t("New poll").into()
    } else {
        poll.question.clone()
    }
}

/// When a question came in, as the rest of Lucerna writes dates.
fn asked_at(saved: &str) -> String {
    jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M", saved).map_or_else(
        |_| saved.to_string(),
        |at| crate::language::date(at, crate::language::tr!("%b %-d, %-I:%M %p")),
    )
}

impl OperatorWindow {
    fn change_audience(
        &mut self,
        change: impl FnOnce(&mut AudienceSetting),
        cx: &mut Context<Self>,
    ) {
        self.settings
            .update(cx, |s, cx| s.update(|s| change(&mut s.audience), cx));
        cx.notify();
    }

    fn change_poll(&mut self, id: u32, change: impl FnOnce(&mut Poll), cx: &mut Context<Self>) {
        self.change_audience(
            |s| {
                if let Some(poll) = s.polls.iter_mut().find(|p| p.id == id) {
                    change(poll);
                }
            },
            cx,
        );
    }

    /// The bars got another color; none is Lucerna's own.
    pub(crate) fn color_audience(&mut self, color: Option<Color>, cx: &mut Context<Self>) {
        self.change_audience(|s| s.color = color.map(|c| c.to_hex()), cx);
    }

    pub(crate) fn audience_named(&mut self, field: &Field, text: String, cx: &mut Context<Self>) {
        let text = text.trim().to_string();
        match *field {
            Field::AudienceTitle => self.change_audience(|s| s.title = text, cx),
            Field::PollQuestion(id) => self.change_poll(id, |p| p.question = text, cx),
            Field::PollAnswer(id, at) => self.change_poll(
                id,
                |p| match p.options.get_mut(at) {
                    Some(option) => *option = text,
                    None if !text.is_empty() => p.options.push(text),
                    None => {}
                },
                cx,
            ),
            _ => {}
        }
    }

    /// Puts something of the audience's on the screens, and says so if
    /// nobody sees it.
    fn show_audience(
        &mut self,
        show: impl FnOnce(
            &mut crate::audience::Audience,
            &mut Context<crate::audience::Audience>,
        ) -> Option<String>,
        cx: &mut Context<Self>,
    ) {
        let problem = self.audience.update(cx, show);
        let problem = problem.or_else(|| self.seen_nowhere(ON_SCREEN.0, ON_SCREEN.1, cx));
        if let Some(problem) = problem {
            self.document.update(cx, |d, cx| d.tell(problem, cx));
        }
        cx.notify();
    }

    /// The button that shows `what`, or takes it off again.
    fn audience_button(
        &self,
        id: impl Into<gpui::SharedString>,
        (picture, tip): (&'static str, &'static str),
        what: Showing,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = match (self.audience.read(cx).showing(), &what) {
            (Some(Showing::Poll(on)), Showing::Poll(this)) => on.id == this.id,
            (on, this) => on == Some(this),
        };
        let tip = if on {
            t("On the screens. Click to take it off.")
        } else {
            tip
        };
        icon_button(id, picture, tip, on, true).on_click(cx.listener(move |this, _, _, cx| {
            if on {
                this.audience.update(cx, |a, cx| a.hide(cx));
                return;
            }
            let what = what.clone();
            this.show_audience(
                |a, cx| match what {
                    Showing::Question(id) => {
                        a.show_question(id, cx);
                        None
                    }
                    Showing::Poll(poll) => a.show_poll(poll.id, cx),
                    Showing::Join => {
                        a.show_join(cx);
                        None
                    }
                },
                cx,
            );
        }))
    }

    /// Opens or closes the voting on a poll.
    fn voting_button(&self, poll: &Poll, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = poll.id;
        let open = self.audience.read(cx).open() == Some(id);
        icon_button(
            format!("poll-voting-{id}"),
            "smartphone",
            if open {
                t("Phones can vote on it. Click to close the voting.")
            } else {
                t("Open the voting on the phones")
            },
            open,
            poll.is_ready(),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.audience.update(cx, |a, cx| {
                if open {
                    a.close_voting(cx)
                } else {
                    a.open_voting(id, cx)
                }
            })
        }))
    }

    /// Questions and polls under the messages in Present.
    pub(crate) fn audience_rows(&self, cx: &mut Context<Self>) -> Option<Div> {
        let setting = self.settings.read(cx).get().audience.clone();
        if !setting.on {
            return None;
        }
        let audience = self.audience.read(cx);
        let problem = audience.error().map(str::to_string);
        let there = audience.address().is_some();
        let asked = audience.questions();
        let (total, waiting) = (asked.len(), asked.iter().filter(|q| !q.shown).count());
        // Those that wait first, the newest on top.
        let (new, old): (Vec<_>, Vec<_>) = asked.iter().rev().cloned().partition(|q| !q.shown);
        let listed: Vec<_> = new.into_iter().chain(old).take(LISTED).collect();
        let taking = setting.taking;
        let headed = |name: String| {
            div()
                .pt_3()
                .flex()
                .items_center()
                .gap_2()
                .child(heading(name))
                .child(div().flex_1())
        };
        let mut list = div()
            .flex()
            .flex_col()
            .children(problem.map(alert))
            .child(headed(t("Polls").into()));
        if setting.polls.is_empty() {
            list = list.child(detail(t("No polls yet.")).py_2());
        }
        for (at, poll) in setting.polls.iter().enumerate().filter(|(_, p)| !p.hidden) {
            let audience = self.audience.read(cx);
            let open = audience.open() == Some(poll.id);
            let state = votes(audience.tally(poll).voters, open);
            let row = side_row(name_of(poll), state, open, false)
                .child(self.voting_button(poll, cx))
                .child(self.audience_button(
                    format!("poll-show-{}", poll.id),
                    (
                        "monitor",
                        t("Show it on the screens. The first time, this opens the voting too."),
                    ),
                    Showing::Poll(poll.clone()),
                    cx,
                ));
            list = list.child(self.arranged(Arranged::Polls, at, &name_of(poll), row, cx));
        }
        let hidden = setting.polls.iter().filter(|p| p.hidden).count();
        list = list.children(hidden_note(hidden));
        let title = if waiting > 0 {
            tf("Questions, new: {n}", &[&waiting])
        } else {
            t("Questions").into()
        };
        list = list
            .child(headed(title).children(there.then(|| {
                self.audience_button(
                    "audience-join",
                    ("qr-code", t("Show the code people scan to take part")),
                    Showing::Join,
                    cx,
                )
            })))
            .child(
                switch("audience-taking", t("Take questions"), taking)
                    .py_1()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_audience(|s| s.taking = !taking, cx)
                    })),
            );
        if listed.is_empty() {
            list = list.child(detail(t("Nobody has asked anything yet.")).py_2());
        }
        for q in &listed {
            let id = q.id;
            let on = self.audience.read(cx).showing() == Some(&Showing::Question(id));
            let state = match (q.by.as_str(), q.shown) {
                ("", false) => String::new(),
                ("", true) => t("Was shown").into(),
                (by, false) => by.into(),
                (by, true) => tf("{name}, was shown", &[&by]),
            };
            // Whole, since it is read before it is shown.
            let words = div()
                .flex_1()
                .min_w_0()
                .py_1()
                .child(
                    div()
                        .when(q.shown && !on, |d| d.text_color(theme::mist()))
                        .child(q.text.clone()),
                )
                .children((!state.is_empty()).then(|| detail(state)));
            list = list.child(
                div()
                    .flex()
                    .items_start()
                    .gap_1()
                    .py_1()
                    .border_b_1()
                    .border_color(theme::line())
                    .child(words)
                    .child(self.audience_button(
                        format!("question-show-{id}"),
                        ("monitor", t("Show it on the screens")),
                        Showing::Question(id),
                        cx,
                    ))
                    .child(
                        icon_button(
                            format!("question-delete-{id}"),
                            "x",
                            t("Delete this question"),
                            false,
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.audience
                                .update(cx, |a, cx| a.delete_questions(|q| q.id == id, cx))
                        })),
                    ),
            );
        }
        if total > LISTED {
            list = list.child(
                detail(tf(
                    "The other {n} are in Setup, Questions and polls.",
                    &[&(total - LISTED)],
                ))
                .py_2(),
            );
        }
        Some(
            list.child(
                push_button(
                    "audience-set-up",
                    Some("messages-square"),
                    t("Set up questions and polls"),
                    false,
                )
                .mt_2()
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.may_set_up(cx) {
                        this.go_to(Section::Audience, cx)
                    }
                })),
            ),
        )
    }

    fn add_poll(&mut self, like: Option<Poll>, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let id = self.settings.update(cx, |s, _| s.fresh_id());
        let poll = Poll {
            id,
            ..like.unwrap_or_default()
        };
        let question = poll.question.clone();
        self.change_audience(|s| s.polls.push(poll), cx);
        self.ui.picked_poll = Some(id);
        self.edit_field(Field::PollQuestion(id), &question, window, cx);
    }

    /// Their page in Setup.
    pub(crate) fn audience_section(&self, cx: &mut Context<Self>) -> Div {
        let setting = self.settings.read(cx).get().audience.clone();
        let picked = self
            .ui
            .picked_poll
            .and_then(|id| setting.polls.iter().find(|p| p.id == id));
        let row = |id: Option<u32>, picture, name: String, hidden: bool, cx: &mut Context<Self>| {
            let on = picked.map(|p| p.id) == id;
            div().child(
                div()
                    .id(ElementId::Name(format!("audience-{id:?}").into()))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::raised())))
                    .when(hidden, |d| d.text_color(theme::mist()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.finish_typing(cx);
                        this.ui.picked_poll = id;
                        cx.notify();
                    }))
                    .child(icon(picture, 16.0, theme::mist()))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .children(hidden.then(|| icon("eye-off", 14.0, theme::mist()))),
            )
        };
        let add = icon_button("poll-new", "plus", t("New poll"), false, true)
            .on_click(cx.listener(|this, _, window, cx| this.add_poll(None, window, cx)));
        let mut list = div()
            .id("audience-list")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .px_4()
            .scrolls("audience-list")
            .child(row(
                None,
                "messages-square",
                t("Questions and the page").into(),
                false,
                cx,
            ))
            .child(
                div()
                    .pt_2()
                    .flex()
                    .items_center()
                    .child(heading(t("Polls")))
                    .child(div().flex_1())
                    .child(add),
            );
        for (at, poll) in setting.polls.iter().enumerate() {
            let name = name_of(poll);
            let row = row(Some(poll.id), "chart-bar", name.clone(), poll.hidden, cx);
            list = list.child(self.arranged(Arranged::Polls, at, &name, row, cx));
        }
        let side = pick_side("audience-from")
            .child(
                page(
                    t("Questions and polls"),
                    t(
                        "People open a page on their phones to send a question or to vote. They \
                         have to be on the same network as this computer; some guest Wi-Fi keeps \
                         phones from reaching it. Nothing they send shows until you show it, from \
                         Messages in Present. To use a service such as Slido or Mentimeter \
                         instead, add the address of its results as a web page in Library, Media.",
                    ),
                )
                .px_4(),
            )
            .child(list);
        let middle = match picked {
            Some(poll) => self.poll_editor(poll, cx),
            None => self.questions_editor(&setting, cx),
        };
        div().size_full().flex().child(side).child(middle)
    }

    fn questions_editor(&self, setting: &AudienceSetting, cx: &mut Context<Self>) -> Stateful<Div> {
        let audience = self.audience.read(cx);
        let address = audience.address();
        let problem = audience.error().map(str::to_string);
        let asked = audience.questions().to_vec();
        let (taking, names) = (setting.taking, setting.names);
        let page_row = match address {
            Some(address) => {
                let copied = address.clone();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(address)
                    .child(
                        icon_button("audience-copy", "copy", t("Copy the address"), false, true)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()))
                            })),
                    )
                    .child(self.audience_button(
                        "audience-page-join",
                        ("qr-code", t("Show the code people scan to take part")),
                        Showing::Join,
                        cx,
                    ))
            }
            None => div().flex().child(
                push_button("audience-again", Some("refresh-cw"), t("Try again"), true).on_click(
                    cx.listener(|this, _, _, cx| this.audience.update(cx, |a, cx| a.try_again(cx))),
                ),
            ),
        };
        let looks: Vec<String> = self
            .document
            .read(cx)
            .templates()
            .iter()
            .filter(|t| crate::design_pages::for_messages(t))
            .map(|t| t.name.clone())
            .collect();
        let own = t("Lucerna\u{2019}s own");
        let shown = setting
            .template
            .clone()
            .filter(|name| looks.contains(name))
            .unwrap_or_else(|| own.into());
        let set = |name: Option<String>| {
            move |this: &mut Self, _: &mut gpui::Window, cx: &mut Context<Self>| {
                let name = name.clone();
                this.change_audience(|s| s.template = name, cx)
            }
        };
        let mut choices = vec![choice(own, set(None))];
        choices.extend(
            looks
                .into_iter()
                .map(|name| choice(name.clone(), set(Some(name)))),
        );
        choices.push(choice(
            t("See or change the looks\u{2026}"),
            |this: &mut Self, _, cx| this.go_to(Section::MessageLooks, cx),
        ));
        let look = self.dropdown("audience-look", shown, 220.0, choices, cx);
        let accent = setting
            .color
            .as_deref()
            .and_then(Color::from_hex)
            .unwrap_or(AudienceLook::default().accent);
        let all = asked
            .iter()
            .map(|q| format!("{}\t{}\t{}", q.at, q.by, q.text))
            .collect::<Vec<_>>()
            .join("\n");
        let mut list = div().flex().flex_col();
        for q in asked.iter().rev() {
            let id = q.id;
            let mut about = Vec::new();
            about.extend((!q.by.is_empty()).then(|| q.by.clone()));
            about.push(asked_at(&q.at));
            about.extend(q.shown.then(|| t("Was shown").to_string()));
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_2()
                    .border_b_1()
                    .border_color(theme::line())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(q.text.clone())
                            .child(detail(about.join(" \u{b7} "))),
                    )
                    .child(
                        icon_button(
                            format!("asked-delete-{id}"),
                            "x",
                            t("Delete this question"),
                            false,
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.audience
                                .update(cx, |a, cx| a.delete_questions(|q| q.id == id, cx))
                        })),
                    ),
            );
        }
        let any = !asked.is_empty();
        editor("audience-page")
            .child(crate::ui::big_name().child(t("Questions and the page")))
            .children(problem.map(alert))
            .child(labeled(t("Page"), page_row))
            .child(labeled(
                t("Heading"),
                told(
                    self.boxed_field(
                        Field::AudienceTitle,
                        &setting.title,
                        t("Your church\u{2019}s name, or the event"),
                        cx,
                    ),
                    "audience-title-info",
                    t("Stands at the top of the page on the phones."),
                ),
            ))
            .child(
                switch("audience-taking-setup", t("Take questions"), taking).on_click(cx.listener(
                    move |this, _, _, cx| this.change_audience(|s| s.taking = !taking, cx),
                )),
            )
            .child(
                switch("audience-names", t("Ask for a name"), names).on_click(cx.listener(
                    move |this, _, _, cx| this.change_audience(|s| s.names = !names, cx),
                )),
            )
            .child(labeled(
                t("Where"),
                self.place_choice(OverlayKind::Audience, 1, &setting.place, 220.0, cx),
            ))
            .child(labeled(
                t("Look"),
                told(
                    look,
                    "audience-look-info",
                    t("How a question looks on the screens. A template with a \
                         \u{201c}Words\u{201d} placeholder can be its look, the same as for \
                         messages."),
                ),
            ))
            .child(labeled(
                t("Color"),
                told(
                    self.color_button("audience-color", HexTarget::Audience, Some(accent), cx),
                    "audience-color-info",
                    t("The bars of a poll, and the name under a question."),
                ),
            ))
            .child(
                div()
                    .pt_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(heading(t("Questions")))
                    .child(div().flex_1())
                    .children(any.then(|| {
                        icon_button("asked-copy", "copy", t("Copy all questions"), false, true)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(all.clone()))
                            }))
                    }))
                    .children(any.then(|| {
                        self.delete_button(
                            "asked-clear",
                            t("Delete all questions"),
                            cx,
                            |this, cx| {
                                this.audience
                                    .update(cx, |a, cx| a.delete_questions(|_| true, cx))
                            },
                        )
                    })),
            )
            .children((!any).then(|| detail(t("Nobody has asked anything yet."))))
            .child(list)
    }

    fn poll_editor(&self, poll: &Poll, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = poll.id;
        let audience = self.audience.read(cx);
        let tally = audience.tally(poll);
        let open = audience.open() == Some(id);
        let (several, after, hidden) = (poll.several, poll.results_after, poll.hidden);
        let copy = Poll {
            hidden: false,
            ..poll.clone()
        };
        let head = head(self.field(
            Field::PollQuestion(id),
            &poll.question,
            t("What do you want to ask?"),
            cx,
        ))
        .child(
            icon_button("poll-copy", "copy", t("Make a copy"), false, true).on_click(cx.listener(
                move |this, _, window, cx| this.add_poll(Some(copy.clone()), window, cx),
            )),
        )
        .child(listed_button("poll-listed", hidden).on_click(
            cx.listener(move |this, _, _, cx| this.change_poll(id, |p| p.hidden = !hidden, cx)),
        ))
        .child(self.delete_button(
            "poll-delete",
            t("Delete this poll"),
            cx,
            move |this, cx| {
                this.audience.update(cx, |a, cx| a.forget_poll(id, cx));
                this.change_audience(|s| s.polls.retain(|p| p.id != id), cx);
                this.ui.picked_poll = None;
            },
        ));
        let mut answers = div().flex().flex_col().gap_2();
        let places = (poll.options.len() + 1).min(MOST_OPTIONS);
        for at in 0..places {
            let answer = poll.options.get(at);
            let count = tally.counts.get(at).filter(|_| tally.voters > 0);
            answers = answers.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .w(px(16.0))
                            .text_color(theme::mist())
                            .child((at + 1).to_string()),
                    )
                    .child(div().w(px(380.0)).flex().child(self.boxed_field(
                        Field::PollAnswer(id, at),
                        answer.map_or("", String::as_str),
                        if answer.is_some() {
                            t("Answer")
                        } else {
                            t("Add an answer")
                        },
                        cx,
                    )))
                    .children(answer.is_some().then(|| {
                        icon_button(
                            format!("poll-answer-remove-{at}"),
                            "x",
                            t("Take this answer out"),
                            false,
                            // The votes go by the answers' places.
                            tally.voters == 0,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.finish_typing(cx);
                            this.change_poll(
                                id,
                                |p| {
                                    if at < p.options.len() {
                                        p.options.remove(at);
                                    }
                                },
                                cx,
                            )
                        }))
                    }))
                    .children(count.map(|n| {
                        let share = (tally.share(at) * 100.0).round();
                        detail(tf("{n} ({percent}%)", &[n, &share]))
                    })),
            );
        }
        let state = votes(tally.voters, open);
        editor("poll-page")
            .child(head)
            .child(heading(t("Answers")))
            .child(answers)
            .child(
                switch("poll-several", t("More than one can be picked"), several).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.change_poll(id, |p| p.several = !several, cx)
                    }),
                ),
            )
            .child(
                switch(
                    "poll-after",
                    t("Keep the results back until the voting is closed"),
                    after,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_poll(id, |p| p.results_after = !after, cx)
                })),
            )
            .children((!state.is_empty()).then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(detail(state))
                    .children((tally.voters > 0).then(|| {
                        self.sure_button(
                            "poll-clear",
                            (
                                "rotate-ccw",
                                t("Clear the votes, so everyone can vote again"),
                                t("Clear the votes?"),
                            ),
                            cx,
                            move |this, cx| this.audience.update(cx, |a, cx| a.clear_votes(id, cx)),
                        )
                    }))
            }))
    }

    /// Their card in the add-ons.
    pub(crate) fn audience_card(&self, cx: &mut Context<Self>) -> Div {
        let on = self.settings.read(cx).get().audience.on;
        let turn = switch("add-on-audience", if on { t("On") } else { t("Off") }, on).on_click(
            cx.listener(move |this, _, _, cx| {
                if this.may_set_up(cx) {
                    this.change_audience(|s| s.on = !on, cx);
                }
            }),
        );
        let card = add_on(
            "messages-square",
            t("Questions and polls"),
            t(
                "People send questions and vote with their phones, on your own network. It adds \
                 both to Messages in Present, and a page to Setup.",
            ),
            turn,
        );
        if !on {
            return card;
        }
        card.child(
            div().flex().child(
                push_button(
                    "audience-open",
                    Some("messages-square"),
                    t("Set up questions and polls"),
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| this.go_to(Section::Audience, cx))),
            ),
        )
    }
}
