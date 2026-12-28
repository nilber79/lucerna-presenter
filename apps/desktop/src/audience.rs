//! Questions and polls from the people in the room, while that add-on is
//! on: takes in what their phones send, and puts it on the screens when the
//! operator says so. Nothing anyone sends shows by itself.

use std::time::Duration;

use gpui::{Context, Entity, Subscription, Task};
use lucerna_core::{
    Color, Command, Overlay, OverlayKind,
    audience::{
        AudienceLook, CLOSE_VOTING, Poll, PollWords, Tally, cleaned, join_slide, poll_slide,
        question_slide,
    },
};
use lucerna_remote::audience::{
    AUDIENCE_PORT, AudienceServer, FromPhone, LONGEST_NAME, LONGEST_QUESTION, Offer, OpenPoll,
};
use lucerna_storage::{
    audience::{self, Asked, CameIn},
    settings::{AudienceSetting, MessageSetting},
    templates,
};

use crate::{
    folders,
    language::{t, tf, tr},
    live::Live,
    settings::AppSettings,
};

/// How often it is looked whether something came in.
const POLL_EVERY: Duration = Duration::from_millis(200);
/// How long the file waits for more before it is written.
const SAVE_AFTER: Duration = Duration::from_secs(2);
/// The most questions that are kept.
const MOST_QUESTIONS: usize = 1000;
/// The most phones that can vote on one poll.
const MOST_VOTES: usize = 20_000;

/// The one thing of the audience's that is on the screens. Another takes
/// its place.
pub const ON_SCREEN: (OverlayKind, u32) = (OverlayKind::Audience, 1);

/// What is on the screens.
#[derive(Debug, Clone, PartialEq)]
pub enum Showing {
    /// A question, by id.
    Question(u32),
    /// A poll, as it was when it was put on.
    Poll(Poll),
    /// How to get to the page.
    Join,
}

/// Everything about the audience's questions and polls.
pub struct Audience {
    settings: Entity<AppSettings>,
    live: Entity<Live>,
    server: Option<AudienceServer>,
    /// Why it isn't running although it should.
    error: Option<String>,
    came_in: CameIn,
    /// The poll that can be voted on, as it was when the voting opened.
    open: Option<Poll>,
    showing: Option<Showing>,
    /// The file is to be written.
    saving: Option<Task<()>>,
    offered: Option<Offer>,
    _observers: [Subscription; 2],
    _poll: Task<()>,
}

fn look(setting: &AudienceSetting) -> AudienceLook {
    let mut look = AudienceLook::default();
    if let Some(color) = setting.color.as_deref().and_then(Color::from_hex) {
        look.accent = color;
    }
    look
}

impl Audience {
    pub fn new(live: Entity<Live>, settings: Entity<AppSettings>, cx: &mut Context<Self>) -> Self {
        let observers = [
            cx.observe(&settings, |this, _, cx| this.follow_settings(cx)),
            cx.observe(&live, |this, _, cx| this.follow_screens(cx)),
        ];
        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL_EVERY).await;
                if this.update(cx, |this, cx| this.take_in(cx)).is_err() {
                    break;
                }
            }
        });
        let mut this = Self {
            live,
            settings,
            server: None,
            error: None,
            came_in: audience::load(&folders::audience_file()),
            open: None,
            showing: None,
            saving: None,
            offered: None,
            _observers: observers,
            _poll: poll,
        };
        this.follow_settings(cx);
        this
    }

    fn setting<'a>(&self, cx: &'a gpui::App) -> &'a AudienceSetting {
        &self.settings.read(cx).get().audience
    }

    fn follow_settings(&mut self, cx: &mut Context<Self>) {
        let on = self.setting(cx).on;
        if on && self.server.is_none() && self.error.is_none() {
            match AudienceServer::start(AUDIENCE_PORT) {
                Ok(server) => self.server = Some(server),
                Err(error) => self.error = Some(error),
            }
            self.offered = None;
            cx.notify();
        } else if !on {
            if self.server.take().is_some() {
                self.open = None;
                self.hide(cx);
            }
            self.error = None;
        }
        self.offer(cx);
    }

    /// Tries again to start, after it couldn't.
    pub fn try_again(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.follow_settings(cx);
        cx.notify();
    }

    /// It may have been cleared from the screens.
    fn follow_screens(&mut self, cx: &mut Context<Self>) {
        let there = crate::messages::is_shown(&self.live, ON_SCREEN.0, ON_SCREEN.1, cx);
        if !there && self.showing.take().is_some() {
            cx.notify();
        }
    }

    /// Tells the page what there is now.
    fn offer(&mut self, cx: &mut Context<Self>) {
        let Some(server) = &self.server else { return };
        let settings = self.settings.read(cx).get();
        let setting = &settings.audience;
        let offer = Offer {
            title: setting.title.clone(),
            asks: setting.taking,
            names: setting.names,
            poll: self.open.as_ref().map(|poll| OpenPoll {
                id: poll.id,
                round: self.came_in.rounds.get(&poll.id).copied().unwrap_or(0),
                question: poll.question.trim().into(),
                answers: poll.answers().map(|(at, a)| (at, a.into())).collect(),
                several: poll.several,
            }),
            words: PAGE.iter().map(|e| (*e, t(e).to_string())).collect(),
            language: settings.language.clone().unwrap_or_else(|| "en".into()),
        };
        if self.offered.as_ref() != Some(&offer) {
            server.offer(&offer);
            self.offered = Some(offer);
        }
    }

    fn take_in(&mut self, cx: &mut Context<Self>) {
        let mut voted = false;
        let mut any = false;
        while let Some(sent) = self.server.as_ref().and_then(AudienceServer::try_recv) {
            match sent {
                FromPhone::Question { text, by } => {
                    let text = cleaned(&text, LONGEST_QUESTION);
                    if text.is_empty() {
                        continue;
                    }
                    let questions = &mut self.came_in.questions;
                    // The oldest make room.
                    if questions.len() >= MOST_QUESTIONS {
                        questions.remove(0);
                    }
                    let by = if self.settings.read(cx).get().audience.names {
                        cleaned(&by, LONGEST_NAME)
                    } else {
                        String::new()
                    };
                    questions.push(Asked {
                        id: questions.iter().map(|q| q.id).max().unwrap_or(0) + 1,
                        text,
                        by,
                        at: jiff::Zoned::now().strftime("%Y-%m-%d %H:%M").to_string(),
                        shown: false,
                    });
                    any = true;
                }
                FromPhone::Vote { poll, phone, picks } => {
                    let Some(open) = self.open.as_ref().filter(|p| p.id == poll) else {
                        continue;
                    };
                    let taken = open.taken(&picks);
                    let votes = self.came_in.votes.entry(poll).or_default();
                    if taken.is_empty() || votes.len() >= MOST_VOTES && !votes.contains_key(&phone)
                    {
                        continue;
                    }
                    votes.insert(phone, taken);
                    voted = true;
                }
            }
        }
        if any || voted {
            self.save(cx);
            cx.notify();
        }
        if voted {
            self.draw_poll(cx);
        }
    }

    /// Writes the file a little later, once for everything until then.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving.is_some() {
            return;
        }
        self.saving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_AFTER).await;
            let _ = this.update(cx, |this, _| {
                this.saving = None;
                if let Err(error) = audience::save(&folders::audience_file(), &this.came_in) {
                    eprintln!("Could not keep the audience's questions: {error}");
                }
            });
        }));
    }

    /// The address of the page, while it is up.
    pub fn address(&self) -> Option<String> {
        let server = self.server.as_ref()?;
        lucerna_remote::addresses(server.port()).into_iter().next()
    }

    /// Why phones can't reach it, if they should.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The questions, oldest first.
    pub fn questions(&self) -> &[Asked] {
        &self.came_in.questions
    }

    /// What is on the screens.
    pub fn showing(&self) -> Option<&Showing> {
        self.showing.as_ref()
    }

    /// The poll that is on the screens, by id.
    pub fn poll_shown(&self) -> Option<u32> {
        match &self.showing {
            Some(Showing::Poll(poll)) => Some(poll.id),
            _ => None,
        }
    }

    /// The poll that can be voted on, by id.
    pub fn open(&self) -> Option<u32> {
        self.open.as_ref().map(|p| p.id)
    }

    /// How the votes on a poll stand.
    pub fn tally(&self, poll: &Poll) -> Tally {
        Tally::of(poll, self.came_in.votes.get(&poll.id))
    }

    fn put(
        &mut self,
        showing: Showing,
        name: String,
        slide: lucerna_core::Slide,
        cx: &mut Context<Self>,
    ) {
        let place = crate::messages::place(&self.setting(cx).place);
        self.showing = Some(showing);
        let shown = Overlay {
            kind: ON_SCREEN.0,
            id: ON_SCREEN.1,
            name,
            place,
            slide,
        };
        self.live
            .update(cx, |l, cx| l.apply(Command::ShowOverlay(shown), cx));
        cx.notify();
    }

    /// Takes whatever it is off the screens.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.showing = None;
        crate::messages::hide(&self.live, ON_SCREEN.0, ON_SCREEN.1, cx);
        cx.notify();
    }

    /// Puts a question on the screens.
    pub fn show_question(&mut self, id: u32, cx: &mut Context<Self>) {
        let setting = self.setting(cx).clone();
        let Some(asked) = self.came_in.questions.iter_mut().find(|q| q.id == id) else {
            return;
        };
        asked.shown = true;
        let (text, by) = (asked.text.clone(), asked.by.clone());
        // A look of the messages, or its own.
        let designs = match setting.template {
            Some(_) => templates::list(&crate::document::templates_folder()),
            None => Vec::new(),
        };
        let design = setting
            .template
            .filter(|name| designs.iter().any(|t| &t.name == name));
        let slide = match design {
            Some(name) => {
                let says = if by.is_empty() {
                    text.clone()
                } else {
                    format!("{text}\n{by}")
                };
                let message = MessageSetting {
                    text: says,
                    template: Some(name),
                    ..MessageSetting::default()
                };
                crate::messages::message(&message, &designs).slide
            }
            None => question_slide(&text, &by, &look(self.setting(cx))),
        };
        self.save(cx);
        self.put(Showing::Question(id), text, slide, cx);
    }

    /// Puts a poll on the screens. One that nobody voted on yet is opened.
    pub fn show_poll(&mut self, id: u32, cx: &mut Context<Self>) -> Option<String> {
        let Some(poll) = self.setting(cx).polls.iter().find(|p| p.id == id).cloned() else {
            return Some(t("That poll was deleted").into());
        };
        if !poll.is_ready() {
            return Some(t("That poll needs a question and at least two answers").into());
        }
        if self.tally(&poll).voters == 0 {
            self.open_voting(id, cx);
        }
        self.showing = Some(Showing::Poll(poll));
        self.draw_poll(cx);
        None
    }

    /// The poll on the screens, as it stands now.
    fn draw_poll(&mut self, cx: &mut Context<Self>) {
        let Some(Showing::Poll(poll)) = self.showing.clone() else {
            return;
        };
        let open = self.open() == Some(poll.id);
        let tally = self.tally(&poll);
        let said = PollWords {
            scan: t("Scan to vote").into(),
            votes: match tally.voters {
                0 => String::new(),
                1 => t("1 vote").into(),
                n => tf("{n} votes", &[&n]),
            },
        };
        let address = self.address().filter(|_| open);
        let results = !(open && poll.results_after);
        let look = look(self.setting(cx));
        let slide = poll_slide(&poll, &tally, results, address.as_deref(), &said, &look);
        self.put(Showing::Poll(poll.clone()), poll.question, slide, cx);
    }

    /// Shows people how to get to the page.
    pub fn show_join(&mut self, cx: &mut Context<Self>) {
        let Some(address) = self.address() else {
            return;
        };
        let setting = self.setting(cx);
        let title = if setting.taking {
            t("Ask a question")
        } else {
            t("Take part")
        };
        let slide = join_slide(
            title,
            &address,
            t("Scan it with your phone"),
            &look(setting),
        );
        self.put(Showing::Join, title.into(), slide, cx);
    }

    /// Opens the voting on a poll, and closes any other.
    pub fn open_voting(&mut self, id: u32, cx: &mut Context<Self>) {
        let polls = &self.setting(cx).polls;
        self.open = polls.iter().find(|p| p.id == id && p.is_ready()).cloned();
        self.voting_changed(cx);
    }

    /// Closes the voting. The votes stay.
    pub fn close_voting(&mut self, cx: &mut Context<Self>) {
        self.open = None;
        self.voting_changed(cx);
    }

    fn voting_changed(&mut self, cx: &mut Context<Self>) {
        self.offer(cx);
        self.draw_poll(cx);
        cx.notify();
    }

    /// Carries out a step of an action. Says what is wrong, if anything.
    pub fn go(&mut self, id: u32, cx: &mut Context<Self>) -> Option<String> {
        if !self.setting(cx).on {
            return Some(t("Questions and polls are turned off in Setup, Add-ons").into());
        }
        if id == CLOSE_VOTING {
            self.close_voting(cx);
            return None;
        }
        let problem = self.show_poll(id, cx);
        if problem.is_none() && self.open() != Some(id) {
            self.open_voting(id, cx);
        }
        problem
    }

    /// Forgets the votes on a poll. Phones that voted can vote again.
    pub fn clear_votes(&mut self, id: u32, cx: &mut Context<Self>) {
        self.came_in.votes.remove(&id);
        *self.came_in.rounds.entry(id).or_default() += 1;
        self.save(cx);
        self.voting_changed(cx);
    }

    /// Forgets a poll that is deleted.
    pub fn forget_poll(&mut self, id: u32, cx: &mut Context<Self>) {
        if self.open() == Some(id) {
            self.close_voting(cx);
        }
        if self.poll_shown() == Some(id) {
            self.hide(cx);
        }
        self.clear_votes(id, cx);
    }

    /// Deletes the questions that `which` picks.
    pub fn delete_questions(&mut self, which: impl Fn(&Asked) -> bool, cx: &mut Context<Self>) {
        let shown = match self.showing {
            Some(Showing::Question(id)) => Some(id),
            _ => None,
        };
        let gone = |q: &Asked| Some(q.id) == shown && which(q);
        if self.came_in.questions.iter().any(gone) {
            self.hide(cx);
        }
        self.came_in.questions.retain(|q| !which(q));
        self.save(cx);
        cx.notify();
    }
}

/// The words of the page on the phones; it asks for them in English.
const PAGE: [&str; 13] = [
    tr!("Ask a question"),
    tr!("Your question"),
    tr!("Your name, if you like"),
    tr!("Send"),
    tr!("Nothing to answer right now. Keep this page open."),
    tr!("Pick as many as you like."),
    tr!("Vote"),
    tr!("Your vote is in. You can still change it."),
    tr!("That didn\u{2019}t get through. Try again."),
    tr!("Thank you. Your question was sent."),
    tr!("Questions are closed now."),
    tr!("Give it a few seconds, then send the next one."),
    tr!("Not connected. Stay on this Wi-Fi; it tries again by itself."),
];
