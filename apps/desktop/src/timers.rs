//! The operator's timers: kept in the settings, counted with core's
//! arithmetic against the app's clock, and shown on outputs whose layout
//! has a timer box. "On screen" timers also show over the slides.

use std::time::{Duration, Instant};

use gpui::{Context, Entity, Task};
use lucerna_core::{TimerKind, TimerRun, format_seconds};
use lucerna_storage::settings::TimerSetting;

use crate::settings::AppSettings;

/// How often running timers redraw.
const TICK: Duration = Duration::from_millis(250);

struct Timer {
    id: u32,
    name: String,
    run: TimerRun,
    on_screen: bool,
    /// Whether it had passed its end when last looked at.
    over: bool,
}

/// A timer as screens show it.
#[derive(Debug, Clone)]
pub struct TimerView {
    /// Its id.
    pub id: u32,
    /// Its name.
    pub name: String,
    /// What it counts.
    pub kind: TimerKind,
    /// The time to show ("4:59", "-0:12").
    pub text: String,
    /// Past its end.
    pub overtime: bool,
    /// Counting now.
    pub running: bool,
    /// Shown over the slides for the audience.
    pub on_screen: bool,
}

/// All timers.
pub struct Timers {
    settings: Entity<AppSettings>,
    timers: Vec<Timer>,
    /// Countdowns that reached their end since last asked.
    ended: Vec<u32>,
    clock: Instant,
    _tick: Task<()>,
}

impl Timers {
    /// Reads the timers from the settings; the first time, makes a
    /// five-minute countdown, a countdown to 10:30 and a count up.
    pub fn new(settings: Entity<AppSettings>, cx: &mut Context<Self>) -> Self {
        let saved = settings.read(cx).get().timers.clone();
        let saved = if saved.is_empty() {
            vec![
                setting(1, "Countdown", TimerKind::Countdown(300)),
                setting(2, "Service starts", TimerKind::Until(10 * 3600 + 30 * 60)),
                setting(3, "Sermon", TimerKind::CountUp),
            ]
        } else {
            saved
        };
        let timers = saved
            .into_iter()
            .map(|t| Timer {
                id: t.id,
                name: t.name,
                run: TimerRun::new(kind_of(&t.kind, t.seconds)),
                on_screen: false,
                over: true,
            })
            .collect();
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let alive = this.update(cx, |this, cx| {
                    this.look_for_ends();
                    if this.timers.iter().any(|t| t.run.running()) {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        Self {
            settings,
            timers,
            ended: Vec::new(),
            clock: Instant::now(),
            _tick: tick,
        }
    }

    /// Notes countdowns that have just reached zero.
    fn look_for_ends(&mut self) {
        let now = self.now_ms();
        let day = seconds_of_day();
        for t in &mut self.timers {
            let counts = t.run.running() || matches!(t.run.kind(), TimerKind::Until(_));
            let over = !matches!(t.run.kind(), TimerKind::CountUp) && t.run.seconds(now, day) <= 0;
            // Counting down now, and over since the last look. A timer is
            // "over" until it has been seen above zero, so one that starts
            // past its end doesn't count.
            if over && !t.over && counts {
                self.ended.push(t.id);
            }
            t.over = over;
        }
    }

    /// Countdowns that ended since the last call.
    pub fn take_ended(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.ended)
    }

    /// Gives a timer another name.
    pub fn rename(&mut self, id: u32, name: &str, cx: &mut Context<Self>) {
        if let Some(t) = self.find(id)
            && !name.is_empty()
        {
            t.name = name.to_string();
        }
        self.save(cx);
    }

    /// Sets what a timer counts.
    pub fn set_kind(&mut self, id: u32, kind: TimerKind, cx: &mut Context<Self>) {
        if let Some(t) = self.find(id) {
            t.run.set_kind(kind);
            t.over = true;
        }
        self.save(cx);
    }

    fn now_ms(&self) -> i64 {
        self.clock.elapsed().as_millis() as i64
    }

    /// Every timer, as screens show it.
    pub fn list(&self) -> Vec<TimerView> {
        let now = self.now_ms();
        let day = seconds_of_day();
        self.timers
            .iter()
            .map(|t| {
                let seconds = t.run.seconds(now, day);
                TimerView {
                    id: t.id,
                    name: t.name.clone(),
                    kind: t.run.kind(),
                    text: format_seconds(seconds),
                    overtime: seconds < 0,
                    running: t.run.running(),
                    on_screen: t.on_screen,
                }
            })
            .collect()
    }

    /// Whether any timer shows over the slides.
    pub fn any_on_screen(&self) -> bool {
        self.timers.iter().any(|t| t.on_screen)
    }

    /// Starts a timer, or pauses it if it runs.
    pub fn toggle_run(&mut self, id: u32, cx: &mut Context<Self>) {
        let now = self.now_ms();
        if let Some(t) = self.find(id) {
            if t.run.running() {
                t.run.pause(now);
            } else {
                t.run.start(now);
            }
        }
        cx.notify();
    }

    /// Starts a timer from the beginning.
    pub fn restart(&mut self, id: u32, cx: &mut Context<Self>) {
        let now = self.now_ms();
        if let Some(t) = self.find(id) {
            t.run.reset();
            t.run.start(now);
        }
        cx.notify();
    }

    /// Shows a timer over the slides, or takes it off.
    pub fn set_screen(&mut self, id: u32, on: bool, cx: &mut Context<Self>) {
        if let Some(t) = self.find(id) {
            t.on_screen = on;
        }
        cx.notify();
    }

    /// Sets a timer back to its start.
    pub fn reset(&mut self, id: u32, cx: &mut Context<Self>) {
        if let Some(t) = self.find(id) {
            t.run.reset();
        }
        cx.notify();
    }

    /// Shows a timer over the slides, or takes it off.
    pub fn toggle_screen(&mut self, id: u32, cx: &mut Context<Self>) {
        if let Some(t) = self.find(id) {
            t.on_screen = !t.on_screen;
        }
        cx.notify();
    }

    /// Takes every timer off the audience's screens (the timer layer);
    /// they keep counting for the stage.
    pub fn clear_screen(&mut self, cx: &mut Context<Self>) {
        for t in &mut self.timers {
            t.on_screen = false;
        }
        cx.notify();
    }

    /// Makes a countdown longer or shorter by `minutes`, or moves a
    /// countdown to a time of day by that many minutes. Starts it over.
    pub fn adjust(&mut self, id: u32, minutes: i32, cx: &mut Context<Self>) {
        if let Some(t) = self.find(id) {
            let kind = match t.run.kind() {
                TimerKind::Countdown(s) => {
                    TimerKind::Countdown((s as i64 + i64::from(minutes) * 60).max(60) as u32)
                }
                TimerKind::Until(s) => {
                    TimerKind::Until((s as i64 + i64::from(minutes) * 60).rem_euclid(86_400) as u32)
                }
                TimerKind::CountUp => TimerKind::CountUp,
            };
            t.run.set_kind(kind);
        }
        self.save(cx);
    }

    /// Switches a timer to the next kind: countdown, to a time, count up.
    pub fn cycle_kind(&mut self, id: u32, cx: &mut Context<Self>) {
        if let Some(t) = self.find(id) {
            let kind = match t.run.kind() {
                TimerKind::Countdown(_) => {
                    // The next whole half hour from now.
                    let day = seconds_of_day();
                    TimerKind::Until(((day / 1800) + 1) * 1800 % 86_400)
                }
                TimerKind::Until(_) => TimerKind::CountUp,
                TimerKind::CountUp => TimerKind::Countdown(300),
            };
            t.run.set_kind(kind);
        }
        self.save(cx);
    }

    /// Adds a five-minute countdown.
    pub fn add(&mut self, cx: &mut Context<Self>) -> u32 {
        let id = self.timers.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        self.timers.push(Timer {
            id,
            name: format!("Timer {id}"),
            run: TimerRun::new(TimerKind::Countdown(300)),
            on_screen: false,
            over: true,
        });
        self.save(cx);
        id
    }

    /// Removes a timer.
    pub fn remove(&mut self, id: u32, cx: &mut Context<Self>) {
        self.timers.retain(|t| t.id != id);
        self.save(cx);
    }

    fn find(&mut self, id: u32) -> Option<&mut Timer> {
        self.timers.iter_mut().find(|t| t.id == id)
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let list: Vec<TimerSetting> = self
            .timers
            .iter()
            .map(|t| setting(t.id, &t.name, t.run.kind()))
            .collect();
        self.settings
            .update(cx, |s, cx| s.update(|s| s.timers = list, cx));
        cx.notify();
    }
}

/// The local time of day, in seconds after midnight.
fn seconds_of_day() -> u32 {
    let now = jiff::Zoned::now();
    (now.hour() as u32) * 3600 + (now.minute() as u32) * 60 + now.second() as u32
}

/// "10:30", for a time of day in seconds after midnight.
pub fn time_of_day(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 3600, (seconds / 60) % 60)
}

fn setting(id: u32, name: &str, kind: TimerKind) -> TimerSetting {
    let (kind, seconds) = match kind {
        TimerKind::Countdown(s) => ("countdown", s),
        TimerKind::CountUp => ("countup", 0),
        TimerKind::Until(s) => ("until", s),
    };
    TimerSetting {
        id,
        name: name.to_string(),
        kind: kind.to_string(),
        seconds,
    }
}

fn kind_of(kind: &str, seconds: u32) -> TimerKind {
    match kind {
        "countup" => TimerKind::CountUp,
        "until" => TimerKind::Until(seconds % 86_400),
        _ => TimerKind::Countdown(seconds.max(1)),
    }
}
