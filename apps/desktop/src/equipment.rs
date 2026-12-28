//! Other equipment: sends the operator's commands, and turns TVs and
//! projectors on and off. What waits for the network runs on threads of its
//! own, one for each address, so things for one device go out in order and a
//! silent one holds up no other.

use crate::language::{t, tf};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

use gpui::{Context, Entity, Task};
use lucerna_control::{
    Message, Method, MidiKind, ObsRequest, Press,
    screen::{Kind, Screen, State},
};
use lucerna_core::{ALL_TVS, projection::fill};
use lucerna_storage::settings::{CommandSetting, TvSetting};

use crate::{document::Document, live::Live, settings::AppSettings};

/// How often TVs and projectors are asked what they are doing.
const LOOK: Duration = Duration::from_secs(15);

type Job = Box<dyn FnOnce() + Send>;

/// What is known about a TV or projector.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Tv {
    /// Nothing yet.
    #[default]
    Unknown,
    /// What it said last.
    Is(State),
    /// Told by commands, which bring no answer: on or off.
    Told(bool),
    /// Turning on (true) or off.
    Turning(bool),
    /// Something to set right.
    Problem(String),
}

impl Tv {
    /// Whether it is on or turning on, if that is known.
    pub fn on(&self) -> Option<bool> {
        match self {
            Tv::Is(State::On(_)) => Some(true),
            Tv::Is(State::Off | State::Silent) => Some(false),
            Tv::Told(on) | Tv::Turning(on) => Some(*on),
            Tv::Is(State::Busy) | Tv::Unknown | Tv::Problem(_) => None,
        }
    }

    /// It in words.
    pub fn words(&self) -> String {
        match self {
            Tv::Unknown => t("Not asked yet").into(),
            Tv::Is(State::On(0)) => t("On").into(),
            Tv::Is(State::On(hdmi)) => tf("On, HDMI {hdmi}", &[&hdmi]),
            Tv::Is(State::Off) => t("Off").into(),
            Tv::Is(State::Busy) => t("Warming up or cooling down").into(),
            Tv::Is(State::Silent) => t("Off, or not on this network").into(),
            Tv::Told(true) => t("Told to turn on").into(),
            Tv::Told(false) => t("Told to turn off").into(),
            Tv::Turning(true) => t("Turning on\u{2026}").into(),
            Tv::Turning(false) => t("Turning off\u{2026}").into(),
            Tv::Problem(problem) => problem.clone(),
        }
    }
}

/// A TV as last seen, and what is on its way to it.
#[derive(Default)]
struct Seen {
    tv: Tv,
    /// Goes up with every on and off, so an older one gives up.
    turn: Arc<AtomicU64>,
    /// Whether it is being asked right now.
    asked: bool,
    /// The code it last answered to.
    proven: Option<String>,
}

/// The commands, TVs and projectors of the settings, at work.
pub struct Equipment {
    live: Entity<Live>,
    settings: Entity<AppSettings>,
    document: Entity<Document>,
    seen: HashMap<u32, Seen>,
    /// What came of each command when it was sent last.
    sent: HashMap<u32, Result<(), String>>,
    /// The threads, by what they send to.
    lines: HashMap<String, mpsc::Sender<Job>>,
    midi: Vec<String>,
    /// What came of asking Companion for a variable, by command and name.
    asked: HashMap<(u32, String), Result<(), String>>,
    /// Values from Companion that nobody took yet.
    values: Vec<(u32, String, String)>,
    _look: Task<()>,
}

impl Equipment {
    /// Starts asking the TVs what they are doing.
    pub fn new(
        live: Entity<Live>,
        settings: Entity<AppSettings>,
        document: Entity<Document>,
        cx: &mut Context<Self>,
    ) -> Self {
        let look = cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |this, cx| this.look(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(LOOK).await;
            }
        });
        Self {
            live,
            settings,
            document,
            seen: HashMap::new(),
            sent: HashMap::new(),
            lines: HashMap::new(),
            midi: Vec::new(),
            asked: HashMap::new(),
            values: Vec::new(),
            _look: look,
        }
    }

    /// What is known about a TV.
    pub fn tv(&self, id: u32) -> Tv {
        self.seen.get(&id).map(|s| s.tv.clone()).unwrap_or_default()
    }

    /// Whether the TV has answered to `code`, so it is the right one.
    pub fn proven(&self, id: u32, code: &str) -> bool {
        let seen = self.seen.get(&id);
        seen.is_some_and(|s| s.proven.as_deref() == Some(code))
    }

    /// What is known about TVs together: on or off if all are, and how many
    /// are on.
    pub fn together(&self, ids: &[u32]) -> (Option<bool>, usize) {
        let states: Vec<_> = ids.iter().map(|id| self.tv(*id).on()).collect();
        let on = states.iter().filter(|s| **s == Some(true)).count();
        let first = states.first().copied().flatten();
        (first.filter(|f| states.iter().all(|s| *s == Some(*f))), on)
    }

    /// What came of a command when it was sent last.
    pub fn outcome(&self, id: u32) -> Option<&Result<(), String>> {
        self.sent.get(&id)
    }

    /// The devices MIDI can go to, as last looked up.
    pub fn midi_devices(&self) -> &[String] {
        &self.midi
    }

    /// Looks up the devices MIDI can go to.
    pub fn find_midi(&mut self, cx: &mut Context<Self>) {
        self.on_line("midi", lucerna_control::midi_outputs, cx, |this, found| {
            this.midi = found;
        });
    }

    /// Asks the Companion that a command goes to for a custom variable.
    pub fn read_variable(&mut self, id: u32, name: &str, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx).get();
        let Some(command) = settings.commands.iter().find(|c| c.id == id) else {
            return;
        };
        let to = command.address.clone();
        let name = name.to_string();
        self.asked.remove(&(id, name.clone()));
        let asked = name.clone();
        let line = host(&to).to_string();
        self.on_line(
            &line,
            move || lucerna_control::companion_variable(&to, &asked),
            cx,
            move |this, value| {
                let result = value.map(|value| this.values.push((id, name.clone(), value)));
                this.asked.insert((id, name), result);
            },
        );
        cx.notify();
    }

    /// What came of asking for a variable, once known.
    pub fn variable(&self, id: u32, name: &str) -> Option<&Result<(), String>> {
        self.asked.get(&(id, name.to_string()))
    }

    /// Whether values came that nobody took yet.
    pub fn has_values(&self) -> bool {
        !self.values.is_empty()
    }

    /// The values that came: the command, the variable and its value.
    pub fn take_values(&mut self) -> Vec<(u32, String, String)> {
        std::mem::take(&mut self.values)
    }

    /// Does `work` after everything else on that line, then `done` here.
    fn on_line<T: Send + 'static>(
        &mut self,
        line: &str,
        work: impl FnOnce() -> T + Send + 'static,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, T) + 'static,
    ) {
        let (tell, told) = async_channel::bounded(1);
        let mut job: Job = Box::new(move || {
            let _ = tell.send_blocking(work());
        });
        if let Some(open) = self.lines.get(line) {
            match open.send(job) {
                Ok(()) => return Self::wait(told, cx, done),
                Err(back) => job = back.0,
            }
        }
        let (open, jobs) = mpsc::channel::<Job>();
        std::thread::spawn(move || jobs.into_iter().for_each(|job| job()));
        let _ = open.send(job);
        self.lines.insert(line.to_string(), open);
        Self::wait(told, cx, done);
    }

    fn wait<T: 'static>(
        told: async_channel::Receiver<T>,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, T) + 'static,
    ) {
        cx.spawn(async move |this, cx| {
            if let Ok(found) = told.recv().await {
                let _ = this.update(cx, |this, cx| {
                    done(this, found);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Sends a command. Returns why, if it can't even be tried; what comes
    /// of it is told once known.
    pub fn send(&mut self, id: u32, cx: &mut Context<Self>) -> Option<String> {
        let settings = self.settings.read(cx).get();
        let Some(command) = settings.commands.iter().find(|c| c.id == id).cloned() else {
            return Some(t("That command was deleted").into());
        };
        let message = message(&command, &self.live.read(cx).snapshot().variables);
        let line = match &message {
            Message::Midi { .. } => "midi".to_string(),
            _ => host(&command.address).to_string(),
        };
        let name = command.name;
        let document = self.document.downgrade();
        let (tell, told) = async_channel::bounded(1);
        self.sent.remove(&id);
        self.on_line(
            &line,
            move || lucerna_control::send(&message),
            cx,
            move |this, sent| {
                if let Err(problem) = &sent {
                    let _ = tell.try_send(tf("{name}: {problem}", &[&name, &problem]));
                }
                this.sent.insert(id, sent);
            },
        );
        Self::pass_on(told, document, cx);
        cx.notify();
        None
    }

    /// Shows the problem that comes, if one does, at the bottom of Present.
    fn pass_on(
        told: async_channel::Receiver<String>,
        document: gpui::WeakEntity<Document>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |_, cx| {
            if let Ok(problem) = told.recv().await {
                let _ = document.update(cx, |d, cx| d.tell(problem, cx));
            }
        })
        .detach();
    }

    /// The TVs `id` stands for.
    fn tvs(&self, id: u32, cx: &Context<Self>) -> Result<Vec<TvSetting>, String> {
        let settings = self.settings.read(cx).get();
        let tvs = &settings.tvs;
        if let Some(group) = settings.tv_groups.iter().find(|g| g.id == id) {
            let mut tvs = tvs.clone();
            tvs.retain(|t| group.tvs.contains(&t.id));
            return if tvs.is_empty() {
                Err(tf("{} has no TVs in it yet", &[&group.name]))
            } else {
                Ok(tvs)
            };
        }
        if id == ALL_TVS {
            return if tvs.is_empty() {
                Err(t("There are no TVs or projectors in Outputs yet").into())
            } else {
                Ok(tvs.clone())
            };
        }
        tvs.iter()
            .find(|t| t.id == id)
            .map(|t| vec![t.clone()])
            .ok_or(t("That TV was deleted").into())
    }

    /// Turns a TV or a group on or off, or all TVs ([`ALL_TVS`]). Off cancels an On
    /// that is still waiting for the TV to start, and the other way around.
    pub fn turn(&mut self, id: u32, on: bool, cx: &mut Context<Self>) -> Option<String> {
        let tvs = match self.tvs(id, cx) {
            Ok(tvs) => tvs,
            Err(problem) => return Some(problem),
        };
        let mut problems = Vec::new();
        for tv in tvs {
            let Some(screen) = screen(&tv) else {
                let command = if on { tv.on_command } else { tv.off_command };
                let problem = if command == 0 {
                    Some(if on {
                        tf("Choose the command that turns {} on", &[&tv.name])
                    } else {
                        tf("Choose the command that turns {} off", &[&tv.name])
                    })
                } else {
                    self.send(command, cx)
                };
                match problem {
                    Some(problem) => problems.push(problem),
                    None => self.seen.entry(tv.id).or_default().tv = Tv::Told(on),
                }
                continue;
            };
            let seen = self.seen.entry(tv.id).or_default();
            seen.tv = Tv::Turning(on);
            let turn = seen.turn.clone();
            let mine = turn.fetch_add(1, Ordering::Relaxed) + 1;
            let document = self.document.downgrade();
            let (tell, told) = async_channel::bounded(1);
            let current = turn.clone();
            self.on_line(
                &tf("tv {}", &[&tv.id]),
                move || {
                    let late = || turn.load(Ordering::Relaxed) != mine;
                    if late() {
                        return Ok(None);
                    }
                    if on {
                        screen.turn_on(&late)?;
                        Ok(screen.state().ok())
                    } else {
                        screen.turn_off().map(|()| Some(State::Off))
                    }
                },
                cx,
                move |this, done: Result<Option<State>, String>| {
                    if current.load(Ordering::Relaxed) != mine {
                        return;
                    }
                    let now = match done {
                        Ok(Some(state)) => Tv::Is(state),
                        Ok(None) => Tv::Unknown,
                        Err(problem) => {
                            let _ = tell.try_send(tf("{}: {problem}", &[&tv.name, &problem]));
                            Tv::Problem(problem)
                        }
                    };
                    this.seen.entry(tv.id).or_default().tv = now;
                },
            );
            Self::pass_on(told, document, cx);
        }
        cx.notify();
        (!problems.is_empty()).then(|| problems.join(". "))
    }

    /// Puts a TV or a group on an HDMI input, or all TVs ([`ALL_TVS`]).
    pub fn set_input(&mut self, id: u32, hdmi: u8, cx: &mut Context<Self>) -> Option<String> {
        let tvs = match self.tvs(id, cx) {
            Ok(tvs) => tvs,
            Err(problem) => return Some(problem),
        };
        let mut problems = Vec::new();
        for tv in tvs {
            let Some(screen) = screen(&tv) else {
                problems.extend(if tv.input_command == 0 {
                    Some(tf("Choose the command that sets {}'s input", &[&tv.name]))
                } else {
                    self.send(tv.input_command, cx)
                });
                continue;
            };
            let document = self.document.downgrade();
            let (tell, told) = async_channel::bounded(1);
            self.on_line(
                &tf("tv {}", &[&tv.id]),
                move || screen.set_input(hdmi),
                cx,
                move |this, done| match done {
                    Ok(()) => {
                        let seen = this.seen.entry(tv.id).or_default();
                        if matches!(seen.tv, Tv::Is(_)) {
                            seen.tv = Tv::Is(State::On(hdmi));
                        }
                    }
                    Err(problem) => {
                        let _ = tell.try_send(tf("{}: {problem}", &[&tv.name, &problem]));
                    }
                },
            );
            Self::pass_on(told, document, cx);
        }
        (!problems.is_empty()).then(|| problems.join(". "))
    }

    /// Asks every TV what it is doing.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        let tvs = self.settings.read(cx).get().tvs.clone();
        self.seen.retain(|id, _| tvs.iter().any(|t| t.id == *id));
        for tv in tvs {
            let Some(screen) = screen(&tv).filter(|s| !s.address.is_empty()) else {
                continue;
            };
            let seen = self.seen.entry(tv.id).or_default();
            if seen.asked || matches!(seen.tv, Tv::Turning(_)) {
                continue;
            }
            seen.asked = true;
            let (id, code) = (tv.id, tv.code);
            self.on_line(
                &tf("tv {id}", &[&id]),
                move || screen.state(),
                cx,
                move |this, state| {
                    let seen = this.seen.entry(id).or_default();
                    seen.asked = false;
                    if matches!(&state, Ok(s) if *s != State::Silent) {
                        seen.proven = Some(code);
                    }
                    // Told to turn on or off since: this answer is old.
                    if !matches!(seen.tv, Tv::Turning(_)) {
                        seen.tv = state.map_or_else(Tv::Problem, Tv::Is);
                    }
                },
            );
        }
    }

    /// Forgets what a TV said, after its settings changed, and asks again.
    pub fn changed(&mut self, id: u32, cx: &mut Context<Self>) {
        if let Some(seen) = self.seen.get_mut(&id) {
            seen.turn.fetch_add(1, Ordering::Relaxed);
            seen.tv = Tv::Unknown;
        }
        self.look(cx);
        cx.notify();
    }
}

/// A TV as the network part wants it; `None` for one run by commands.
fn screen(tv: &TvSetting) -> Option<Screen> {
    let kind = match tv.kind.as_str() {
        "lg" => Kind::Lg,
        "sony" => Kind::Sony,
        "roku" => Kind::Roku,
        "pjlink" => Kind::PjLink,
        _ => return None,
    };
    Some(Screen {
        kind,
        address: tv.address.trim().to_string(),
        mac: tv.mac.clone(),
        code: tv.code.clone(),
        input: tv.input,
    })
}

/// The computer an address is on.
fn host(address: &str) -> &str {
    let address = address.trim();
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split(['/', '?']).next().unwrap_or(rest)
}

/// What a command sends, with its variables filled in.
fn message(command: &CommandSetting, variables: &BTreeMap<String, String>) -> Message {
    let values = |change: fn(&str) -> String| -> BTreeMap<String, String> {
        variables
            .iter()
            .map(|(name, value)| (name.clone(), change(value)))
            .collect()
    };
    match command.kind.as_str() {
        "osc" => Message::Osc {
            to: command.address.clone(),
            path: command.extra.clone(),
            // Between quotes a variable goes in as it is, elsewhere it
            // brings its own.
            values: command
                .text
                .split('"')
                .enumerate()
                .map(|(n, part)| match n % 2 {
                    0 => fill(part, &values(quoted)),
                    _ => fill(part, &values(|v| v.replace('"', "'"))),
                })
                .collect::<Vec<_>>()
                .join("\""),
        },
        "text" => Message::Text {
            to: command.address.clone(),
            udp: command.how == "udp",
            text: fill(&command.text, &values(|v| v.replace('\\', "\\\\"))),
        },
        "companion" => Message::Companion {
            to: command.address.clone(),
            variables: command
                .variables
                .iter()
                .filter(|v| !v.name.is_empty())
                .map(|v| (v.name.clone(), fill(&v.value, variables)))
                .collect(),
            button: fill(&command.text, variables),
            press: match command.how.as_str() {
                "down" => Press::Down,
                "up" => Press::Up,
                _ => Press::Press,
            },
        },
        "obs" => {
            let name = fill(&command.text, variables).trim().to_string();
            Message::Obs {
                to: command.address.clone(),
                password: command.extra.clone(),
                request: match command.how.as_str() {
                    "record_start" => ObsRequest::Record(true),
                    "record_stop" => ObsRequest::Record(false),
                    "stream_start" => ObsRequest::Stream(true),
                    "stream_stop" => ObsRequest::Stream(false),
                    "camera_start" => ObsRequest::VirtualCamera(true),
                    "camera_stop" => ObsRequest::VirtualCamera(false),
                    "replay" => ObsRequest::SaveReplay,
                    "mute" => ObsRequest::Mute(name, true),
                    "unmute" => ObsRequest::Mute(name, false),
                    _ => ObsRequest::Scene(name),
                },
            }
        }
        "midi" => Message::Midi {
            device: command.extra.clone(),
            kind: match command.how.as_str() {
                "note_on" => MidiKind::NoteOn,
                "note_off" => MidiKind::NoteOff,
                "control" => MidiKind::Control,
                "program" => MidiKind::Program,
                _ => MidiKind::Note,
            },
            channel: command.channel,
            number: command.number,
            value: command.value,
        },
        _ => {
            let json = command.text.trim_start().starts_with(['{', '[']);
            Message::Web {
                method: match command.how.as_str() {
                    "post" => Method::Post,
                    "put" => Method::Put,
                    _ => Method::Get,
                },
                address: fill(&command.address, &values(in_address)),
                header: fill(&command.extra, variables),
                body: if json {
                    fill(&command.text, &values(in_json))
                } else {
                    fill(&command.text, variables)
                },
            }
        }
    }
}

/// `value` as one OSC value, also with spaces in it.
fn quoted(value: &str) -> String {
    if value.is_empty() || value.contains(char::is_whitespace) {
        format!("\"{}\"", value.replace('"', "'"))
    } else {
        value.to_string()
    }
}

/// `value` as part of a web address.
fn in_address(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            b => format!("%{b:02X}"),
        })
        .collect()
}

/// `value` as it goes between the quotes of JSON.
fn in_json(value: &str) -> String {
    let quoted = serde_json::Value::from(value).to_string();
    quoted[1..quoted.len() - 1].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(kind: &str, address: &str, text: &str) -> CommandSetting {
        CommandSetting {
            kind: kind.into(),
            address: address.into(),
            text: text.into(),
            ..CommandSetting::default()
        }
    }

    #[test]
    fn variables_fit_where_they_go() {
        let variables = BTreeMap::from([("Speaker".to_string(), "Ann \"A\" Lee".to_string())]);
        let web = command(
            "web",
            "10.0.0.2/say?who={Speaker}",
            r#"{"who": "{Speaker}"}"#,
        );
        let Message::Web { address, body, .. } = message(&web, &variables) else {
            panic!()
        };
        assert_eq!(address, "10.0.0.2/say?who=Ann%20%22A%22%20Lee");
        assert_eq!(body, r#"{"who": "Ann \"A\" Lee"}"#);
        let osc = command("osc", "10.0.0.2:8000", r#"1 {Speaker} "by {Speaker}""#);
        let Message::Osc { values, .. } = message(&osc, &variables) else {
            panic!()
        };
        assert_eq!(values, "1 \"Ann 'A' Lee\" \"by Ann 'A' Lee\"");
        let plain = command("text", "10.0.0.2:23", r"{Speaker}\r");
        let Message::Text { text, udp, .. } = message(&plain, &variables) else {
            panic!()
        };
        assert_eq!((text.as_str(), udp), (r#"Ann "A" Lee\r"#, false));
    }

    #[test]
    fn one_computer_is_one_line() {
        assert_eq!(host("http://10.0.0.2:8000/a/b?c"), "10.0.0.2:8000");
        assert_eq!(host(" 10.0.0.2:8000 "), "10.0.0.2:8000");
        assert_eq!(host("lights.local?on"), "lights.local");
    }

    #[test]
    fn a_tv_is_on_only_when_that_is_known() {
        assert_eq!(Tv::Is(State::On(2)).on(), Some(true));
        assert_eq!(Tv::Is(State::Silent).on(), Some(false));
        assert_eq!(Tv::Problem("Wrong keycode".into()).on(), None);
        assert_eq!(Tv::Turning(true).on(), Some(true));
    }
}
