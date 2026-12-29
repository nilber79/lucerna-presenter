//! Browser access (phone remote, stage screen in a browser, API) as part
//! of the app: starts and stops the server with the settings, publishes
//! the show's state after every change, and carries out what browsers ask.

use crate::language::tf;
use std::time::Duration;

use gpui::{Context, Entity, Subscription, Task};
use lucerna_core::{ALL_TVS, Command, Cursor, Step};
use lucerna_remote::{Action, Extra, Lists, Server, StageTimer, Which};

use crate::{
    live::Live,
    media::Media,
    outputs::{Outputs, Status},
    sequences::Sequences,
    settings::AppSettings,
    timers::Timers,
};

/// How often actions from browsers are picked up.
const POLL: Duration = Duration::from_millis(50);

/// The server, when browser access is on.
pub struct Remote {
    live: Entity<Live>,
    media: Entity<Media>,
    settings: Entity<AppSettings>,
    timers: Entity<Timers>,
    sequences: Entity<Sequences>,
    outputs: Entity<Outputs>,
    server: Option<Server>,
    /// Why the server isn't running although it should, for the operator.
    error: Option<String>,
    /// The port and PIN the server was started with.
    running_with: Option<(u16, String)>,
    /// The last state published, without its version, and its version.
    last: String,
    version: u64,
    _observers: [Subscription; 6],
    _poll: Task<()>,
    /// Makes the picture for those who draw on a phone.
    picture: Option<Task<()>>,
}

impl Remote {
    /// What the picture for phones is made of.
    pub(crate) fn shown(&self) -> (Entity<Live>, Entity<Media>, Entity<Outputs>, Entity<Timers>) {
        (
            self.live.clone(),
            self.media.clone(),
            self.outputs.clone(),
            self.timers.clone(),
        )
    }

    /// Whether a phone has the page to draw on open.
    pub(crate) fn is_drawn_on(&self) -> bool {
        self.server.as_ref().is_some_and(Server::wants_picture)
    }

    pub(crate) fn show_picture(&self, file: Vec<u8>) {
        if let Some(server) = &self.server {
            server.show_picture(file);
        }
    }

    pub(crate) fn pointer_off(&mut self, cx: &mut Context<Self>) {
        self.picture = None;
        self.live.update(cx, |live, cx| {
            live.change_marks(
                |m| {
                    m.point(None);
                },
                cx,
            )
        });
    }

    /// Carries out what was drawn on phones, and starts their picture.
    fn draw(&mut self, cx: &mut Context<Self>) {
        let Some(server) = &self.server else { return };
        let drawn: Vec<_> = std::iter::from_fn(|| server.try_drawn()).collect();
        if !drawn.is_empty() {
            self.live.update(cx, |live, cx| {
                live.change_marks(
                    |m| {
                        for one in &drawn {
                            crate::speaker::draw(m, one);
                        }
                    },
                    cx,
                )
            });
        }
        if self.picture.is_none() && self.is_drawn_on() {
            self.picture = Some(cx.spawn(async move |this, cx| {
                crate::speaker::show(this.clone(), cx).await;
                this.update(cx, |this, _| this.picture = None).ok();
            }));
        }
    }

    /// Follows the settings: starts the server if browser access is on.
    pub fn new(
        live: Entity<Live>,
        media: Entity<Media>,
        settings: Entity<AppSettings>,
        timers: Entity<Timers>,
        sequences: Entity<Sequences>,
        outputs: Entity<Outputs>,
        cx: &mut Context<Self>,
    ) -> Self {
        let observers = [
            cx.observe(&settings, |this, _, cx| this.follow_settings(cx)),
            cx.observe(&live, |this, _, cx| this.publish(cx)),
            cx.observe(&media, |this, _, cx| this.publish(cx)),
            cx.observe(&timers, |this, _, cx| this.publish(cx)),
            cx.observe(&sequences, |this, _, cx| this.publish(cx)),
            cx.observe(&outputs, |this, _, cx| this.publish(cx)),
        ];
        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                if this.update(cx, |this, cx| this.run_actions(cx)).is_err() {
                    break;
                }
            }
        });
        let mut this = Self {
            live,
            media,
            settings,
            timers,
            sequences,
            outputs,
            server: None,
            error: None,
            running_with: None,
            last: String::new(),
            version: 0,
            _observers: observers,
            _poll: poll,
            picture: None,
        };
        this.follow_settings(cx);
        this
    }

    /// The addresses to open, while the server runs.
    pub fn addresses(&self) -> Option<Vec<String>> {
        self.server
            .as_ref()
            .map(|s| lucerna_remote::addresses(s.port()))
    }

    /// Why browser access isn't working, if it should be.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn follow_settings(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx).get();
        let wanted = settings
            .remote_enabled
            .then(|| (settings.remote_port, settings.remote_pin.clone()));
        if wanted.as_ref().map(|w| w.0) != self.running_with.as_ref().map(|r| r.0) {
            self.server = None;
            self.running_with = None;
            self.error = None;
            if let Some((port, pin)) = wanted.clone() {
                match Server::start(port, &pin) {
                    Ok(server) => {
                        self.server = Some(server);
                        self.running_with = Some((port, pin));
                        self.last.clear();
                        self.publish(cx);
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            cx.notify();
        } else if let (Some(server), Some((_, pin))) = (&self.server, &wanted) {
            server.set_pin(pin);
            if let Some(running) = self.running_with.as_mut() {
                running.1 = pin.clone();
            }
        }
        let osc = self.settings.read(cx).get().osc_enabled;
        if let Some(server) = &mut self.server
            && server.osc_port().is_some() != osc
        {
            self.error = server.set_osc(osc).err();
            cx.notify();
        }
        // Names of actions, looks and so on may have changed.
        self.publish(cx);
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        let Some(server) = self.server.as_ref() else {
            return;
        };
        let snapshot = self.live.read(cx).snapshot();
        let media = self.media.read(cx);
        let extra = Extra {
            background: snapshot.background.as_ref().map(|b| {
                std::path::Path::new(&b.path)
                    .file_name()
                    .map_or_else(|| b.path.clone(), |n| n.to_string_lossy().into_owned())
            }),
            timers: self
                .timers
                .read(cx)
                .list()
                .into_iter()
                .filter(|t| t.running)
                .map(|t| (t.name, t.text, t.overtime))
                .collect(),
            media_loop: media
                .background_status(cx)
                .and_then(|s| s.playlist)
                .map(|p| tf("{}, {} of {}", &[&p.name, &p.position, &p.count])),
            lists: self.lists(cx),
            stage_layouts: crate::layouts::all_shown(cx),
            chord_color: crate::chord_view::color_code(),
            stage_timers: self
                .timers
                .read(cx)
                .list()
                .into_iter()
                .map(|t| StageTimer {
                    id: t.id,
                    name: t.name,
                    time: t.text,
                    overtime: t.overtime,
                    running: t.running,
                    on_screen: t.on_screen,
                })
                .collect(),
        };
        // Browsers redraw only when the version changes, so it changes only
        // when something they show does.
        let unversioned = lucerna_remote::state_json(&snapshot, &extra, 0);
        if unversioned == self.last {
            return;
        }
        self.last = unversioned;
        self.version += 1;
        server.publish(lucerna_remote::state_json(&snapshot, &extra, self.version));
    }

    fn lists(&self, cx: &Context<Self>) -> Lists {
        let settings = self.settings.read(cx).get();
        Lists {
            actions: self
                .sequences
                .read(cx)
                .list()
                .iter()
                .map(|a| (a.id, a.name.clone()))
                .collect(),
            timers: self
                .timers
                .read(cx)
                .list()
                .into_iter()
                .map(|t| (t.id, t.name))
                .collect(),
            playlists: settings
                .playlists
                .iter()
                .map(|p| (p.id, p.name.clone()))
                .collect(),
            messages: settings
                .messages
                .iter()
                .map(|m| (m.id, m.name.clone()))
                .collect(),
            scripture: !crate::scripture::list(cx).is_empty(),
            overlays: settings
                .overlays
                .iter()
                .map(|o| (o.id, o.name.clone()))
                .collect(),
            commands: settings
                .commands
                .iter()
                .map(|c| (c.id, c.name.clone()))
                .collect(),
            tvs: settings
                .tvs
                .iter()
                .map(|t| (t.id, t.name.clone()))
                .chain(settings.tv_groups.iter().map(|g| (g.id, g.name.clone())))
                .collect(),
            looks: settings
                .looks
                .iter()
                .map(|l| (l.id, l.name.clone()))
                .collect(),
            outputs: self
                .outputs
                .read(cx)
                .list()
                .into_iter()
                .map(|o| (o.id, o.name, matches!(o.status, Status::Live(_))))
                .collect(),
        }
    }

    /// The step that does `action`, for those that name something of the
    /// operator's. `None` if there is no such thing.
    fn step(&self, action: &Action, cx: &Context<Self>) -> Option<Step> {
        let lists = self.lists(cx);
        let id = |which: &Which, list: &[(u32, String)]| match which {
            Which::Id(id) => list.iter().find(|(i, _)| i == id).map(|(i, _)| *i),
            // A number sent as text is an id if nothing has it as a name.
            Which::Name(name) => list
                .iter()
                .find(|(_, n)| n.eq_ignore_ascii_case(name.trim()))
                .or_else(|| {
                    let number: u32 = name.trim().parse().ok()?;
                    list.iter().find(|(i, _)| *i == number)
                })
                .map(|(i, _)| *i),
        };
        let tv = |which: &Which| {
            id(which, &lists.tvs).or_else(|| {
                matches!(which, Which::Name(n) if n.trim().eq_ignore_ascii_case("all"))
                    .then_some(ALL_TVS)
            })
        };
        Some(match action {
            Action::RunAction(which) => Step::RunAction(id(which, &lists.actions)?),
            Action::StartTimer(which) => Step::StartTimer(id(which, &lists.timers)?),
            Action::PauseTimer(which) => Step::PauseTimer(id(which, &lists.timers)?),
            Action::ResetTimer(which) => Step::ResetTimer(id(which, &lists.timers)?),
            Action::TimerOnScreen(which, on) => Step::TimerOnScreen(id(which, &lists.timers)?, *on),
            Action::PlayPlaylist(which) => Step::PlayPlaylist(id(which, &lists.playlists)?),
            Action::StopMusic => Step::StopMusic,
            Action::ShowMessage(which) => Step::ShowMessage(id(which, &lists.messages)?),
            Action::ShowPassage(reference) => Step::ShowPassage(reference.clone()),
            Action::HideMessages => Step::HideMessages,
            Action::Overlay(which, on) => Step::OverlayOn(id(which, &lists.overlays)?, *on),
            Action::HideOverlays => Step::HideOverlays,
            Action::UseLook(which) => Step::UseLook(id(which, &lists.looks)?),
            Action::Output(which, on) => {
                let outputs: Vec<(u32, String)> = lists
                    .outputs
                    .into_iter()
                    .map(|(id, name, _)| (id, name))
                    .collect();
                Step::OutputOn(id(which, &outputs)?, *on)
            }
            Action::SendCommand(which) => Step::SendCommand(id(which, &lists.commands)?),
            Action::Tv(which, on) => Step::TvOn(tv(which)?, *on),
            Action::TvInput(which, input) => Step::TvInput(tv(which)?, *input),
            Action::Mute(strip, on) => Step::Mute(strip.clone(), *on),
            Action::Fader(strip, db) => Step::SetFader(strip.clone(), *db),
            Action::ClearAll => Step::ClearAll,
            _ => return None,
        })
    }

    /// The port programs stay connected on, and the OSC port, while on.
    pub fn ports(&self) -> (Option<u16>, Option<u16>) {
        self.server
            .as_ref()
            .map_or((None, None), |s| (s.socket_port(), s.osc_port()))
    }

    fn run_actions(&mut self, cx: &mut Context<Self>) {
        self.draw(cx);
        let mut actions = Vec::new();
        if let Some(server) = self.server.as_ref() {
            while let Some(action) = server.try_recv() {
                actions.push(action);
            }
        }
        for action in actions {
            if let Action::SetVariable(name, value) = &action {
                crate::variables::set(&self.live, &self.settings, name, value, cx);
                continue;
            }
            if let Some(step) = self.step(&action, cx) {
                self.sequences.update(cx, |s, cx| {
                    if step == Step::ClearAll {
                        s.clear_everything(cx);
                    } else {
                        s.carry_out(step, cx);
                    }
                });
                continue;
            }
            if matches!(action, Action::ClearTimers) {
                self.timers.update(cx, |t, cx| t.clear_screen(cx));
            }
            if matches!(action, Action::Next | Action::Previous) {
                let up = self.live.read(cx).snapshot().is_live();
                match action {
                    Action::Next if !up => self.live.update(cx, |l, cx| l.take(cx)),
                    Action::Next => self.sequences.update(cx, |s, cx| s.next(cx)),
                    _ => self.sequences.update(cx, |s, cx| s.previous(cx)),
                }
                continue;
            }
            self.live.update(cx, |live, cx| match action {
                Action::GoTo { item, slide } => live.show(Cursor::new(item, slide), cx),
                Action::ClearSlide => live.apply(Command::ClearSlide, cx),
                Action::ClearBackground => live.apply(Command::SetBackground(None), cx),
                Action::Black(on) => live.apply(Command::Blank(on), cx),
                // Done above, or it names something that isn't there.
                _ => {}
            });
        }
    }
}

/// A new four-digit PIN.
pub fn new_pin() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| {
            d.subsec_nanos() ^ (d.as_secs() as u32).rotate_left(7)
        });
    format!("{:04}", nanos % 10_000)
}
