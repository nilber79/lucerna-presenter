//! Browser access (phone remote, stage screen in a browser, API) as part
//! of the app: starts and stops the server with the settings, publishes
//! the show's state after every change, and carries out what browsers ask.

use std::time::Duration;

use gpui::{Context, Entity, Subscription, Task};
use lucerna_core::{Command, Cursor};
use lucerna_remote::{Action, Extra, Server};

use crate::{live::Live, media::Media, settings::AppSettings, timers::Timers};

/// How often actions from browsers are picked up.
const POLL: Duration = Duration::from_millis(50);

/// The server, when browser access is on.
pub struct Remote {
    live: Entity<Live>,
    media: Entity<Media>,
    settings: Entity<AppSettings>,
    timers: Entity<Timers>,
    server: Option<Server>,
    /// Why the server isn't running although it should, for the operator.
    error: Option<String>,
    /// The port and PIN the server was started with.
    running_with: Option<(u16, String)>,
    /// The last state published, without its version, and its version.
    last: String,
    version: u64,
    _observers: [Subscription; 4],
    _poll: Task<()>,
}

impl Remote {
    /// Follows the settings: starts the server if browser access is on.
    pub fn new(
        live: Entity<Live>,
        media: Entity<Media>,
        settings: Entity<AppSettings>,
        timers: Entity<Timers>,
        cx: &mut Context<Self>,
    ) -> Self {
        let observers = [
            cx.observe(&settings, |this, _, cx| this.follow_settings(cx)),
            cx.observe(&live, |this, _, cx| this.publish(cx)),
            cx.observe(&media, |this, _, cx| this.publish(cx)),
            cx.observe(&timers, |this, _, cx| this.publish(cx)),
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
            server: None,
            error: None,
            running_with: None,
            last: String::new(),
            version: 0,
            _observers: observers,
            _poll: poll,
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
            media_loop: media.loop_status().map(|s| {
                format!(
                    "Looping {} \u{00b7} {} of {} \u{00b7} {}",
                    s.folder, s.position, s.count, s.file
                )
            }),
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

    fn run_actions(&mut self, cx: &mut Context<Self>) {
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
            if matches!(action, Action::ClearAll | Action::ClearTimers) {
                self.timers.update(cx, |t, cx| t.clear_screen(cx));
            }
            self.live.update(cx, |live, cx| match action {
                Action::Next if live.snapshot().is_live() => live.apply(Command::Next, cx),
                Action::Next => live.take(cx),
                Action::Previous => live.apply(Command::Previous, cx),
                Action::GoTo { item, slide } => live.show(Cursor::new(item, slide), cx),
                Action::ClearSlide => live.apply(Command::ClearSlide, cx),
                Action::ClearBackground => live.apply(Command::SetBackground(None), cx),
                Action::ClearAll => live.apply(Command::ClearAll, cx),
                Action::ClearTimers | Action::SetVariable(..) => {}
                Action::Black(on) => live.apply(Command::Blank(on), cx),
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
