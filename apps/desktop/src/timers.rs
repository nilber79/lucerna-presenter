//! The operator's timers: kept in the settings, counted with core's
//! arithmetic against the app's clock, and shown on outputs whose layout
//! has a timer box. "On screen" timers also show over the slides.

use crate::language::{t, tf};
use std::time::{Duration, Instant};

use gpui::{Context, Entity, Task};
use lucerna_core::{TimerKind, TimerRun, format_seconds};
use lucerna_storage::settings::TimerSetting;

use crate::{session::TimerState, settings::AppSettings};

/// How often running timers redraw.
const TICK: Duration = Duration::from_millis(250);

struct Timer {
    id: u32,
    name: String,
    run: TimerRun,
    on_screen: bool,
    /// The days a countdown to a time counts, as bits; 0 is none.
    days: u8,
    hidden: bool,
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
    /// The days a countdown to a time counts, as bits; 0 is none.
    pub days: u8,
    /// Switched off, or paused.
    pub off: bool,
    /// Left out of Present.
    pub hidden: bool,
}

/// Sunday among [`Timer::days`].
const SUNDAY: u8 = 1 << 6;

impl Timer {
    /// Whether it counts at this time of this day.
    fn counts(&self, seconds: u32, weekday: u8) -> bool {
        let today = self.days & (1 << weekday) != 0;
        self.run.counts_at(seconds) && (today || !matches!(self.run.kind(), TimerKind::Until(_)))
    }

    fn setting(&self) -> TimerSetting {
        let (kind, seconds) = match self.run.kind() {
            TimerKind::Countdown(s) => ("countdown", s),
            TimerKind::CountUp => ("countup", 0),
            TimerKind::Until(s) => ("until", s),
        };
        TimerSetting {
            id: self.id,
            name: self.name.clone(),
            kind: kind.to_string(),
            seconds,
            days: self.days | TimerSetting::CHOSEN,
            off: seconds > 0 && kind == "until" && !self.run.running(),
            hidden: self.hidden,
        }
    }

    fn from_setting(t: TimerSetting) -> Self {
        let days = t.on_days();
        let mut run = TimerRun::new(kind_of(&t.kind, t.seconds));
        if t.off {
            run.pause(0);
        }
        Timer {
            id: t.id,
            name: t.name,
            run,
            on_screen: false,
            days,
            hidden: t.hidden,
            over: true,
        }
    }

    fn new(id: u32, name: &str, kind: TimerKind) -> Self {
        Timer {
            id,
            name: name.to_string(),
            run: TimerRun::new(kind),
            on_screen: false,
            days: 0,
            hidden: false,
            over: true,
        }
    }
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
        let timers = if saved.is_empty() {
            vec![
                Timer::new(1, "Countdown", TimerKind::Countdown(300)),
                Timer {
                    days: SUNDAY,
                    ..Timer::new(2, "Service starts", TimerKind::Until(10 * 3600 + 30 * 60))
                },
                Timer::new(3, "Sermon", TimerKind::CountUp),
            ]
        } else {
            saved.into_iter().map(Timer::from_setting).collect()
        };
        // Everything that shows a timer is drawn again when one of them
        // reads differently, not at every look.
        let tick = cx.spawn(async move |this, cx| {
            let mut shown = Vec::new();
            loop {
                cx.background_executor().timer(TICK).await;
                let alive = this.update(cx, |this, cx| {
                    this.look_for_ends();
                    let reads: Vec<_> = this
                        .list()
                        .into_iter()
                        .map(|t| (t.text, t.running, t.overtime))
                        .collect();
                    if reads != shown || !this.ended.is_empty() {
                        shown = reads;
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
        let (day, weekday) = (seconds_of_day(), weekday());
        for t in &mut self.timers {
            let counts = t.counts(day, weekday);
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
            // The days are the operator's to pick: none are lit to begin with.
            let until = |kind| matches!(kind, TimerKind::Until(_));
            if until(kind) && !until(t.run.kind()) {
                t.days = 0;
            }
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
        let (day, weekday) = (seconds_of_day(), weekday());
        self.timers
            .iter()
            .map(|t| {
                let seconds = t.run.seconds(now, day);
                let running = t.counts(day, weekday);
                TimerView {
                    id: t.id,
                    name: t.name.clone(),
                    kind: t.run.kind(),
                    text: match t.run.kind() {
                        // Not today, over or off: only the time it is for.
                        TimerKind::Until(at) if !running => time_of_day(at),
                        _ => format_seconds(seconds),
                    },
                    overtime: running && seconds < 0,
                    running,
                    on_screen: t.on_screen,
                    days: t.days,
                    off: !t.run.running(),
                    hidden: t.hidden,
                }
            })
            .collect()
    }

    /// Where every timer is, to go on from after a crash.
    pub fn states(&self) -> Vec<TimerState> {
        let now = self.now_ms();
        self.timers
            .iter()
            .map(|t| TimerState {
                id: t.id,
                counted: t.run.counted(now),
                running: t.run.running() && !matches!(t.run.kind(), TimerKind::Until(_)),
                on_screen: t.on_screen,
            })
            .collect()
    }

    /// Goes on from `states`, `away` milliseconds later.
    pub fn carry_on(&mut self, states: &[TimerState], away: i64, cx: &mut Context<Self>) {
        let now = self.now_ms();
        for state in states {
            if let Some(t) = self.find(state.id) {
                if !matches!(t.run.kind(), TimerKind::Until(_)) {
                    let away = if state.running { away } else { 0 };
                    t.run.carry_on(state.counted + away, state.running, now);
                }
                t.on_screen = state.on_screen;
            }
        }
        cx.notify();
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
            // On or off is kept for a countdown to a time.
            if matches!(t.run.kind(), TimerKind::Until(_)) {
                self.save(cx);
            }
        }
        cx.notify();
    }

    /// Turns one day of a countdown to a time on or off.
    pub fn toggle_day(&mut self, id: u32, day: u8, cx: &mut Context<Self>) {
        if let Some(t) = self.find(id) {
            t.days ^= 1 << day;
        }
        self.save(cx);
    }

    /// Shows a timer in Present, or leaves it out.
    pub fn toggle_hidden(&mut self, id: u32, cx: &mut Context<Self>) {
        if let Some(t) = self.find(id) {
            t.hidden = !t.hidden;
        }
        self.save(cx);
    }

    /// Moves a timer to another place in the list.
    pub fn move_to(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from < self.timers.len() && to < self.timers.len() {
            let timer = self.timers.remove(from);
            self.timers.insert(to, timer);
        }
        self.save(cx);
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

    /// Adds a five-minute countdown.
    pub fn add(&mut self, cx: &mut Context<Self>) -> u32 {
        let id = self.settings.update(cx, |s, _| s.fresh_id());
        let number = self.timers.len() + 1;
        self.timers.push(Timer::new(
            id,
            &tf("Timer {id}", &[&number]),
            TimerKind::Countdown(300),
        ));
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

    /// Puts the timers in the settings, also the ones there are from the
    /// start.
    pub fn keep(&mut self, cx: &mut Context<Self>) {
        if self.settings.read(cx).get().timers.len() != self.timers.len() {
            self.save(cx);
        }
    }

    /// Takes in the timers that something else added to the settings.
    pub fn take_new(&mut self, cx: &mut Context<Self>) {
        let saved = self.settings.read(cx).get().timers.clone();
        let new = saved
            .into_iter()
            .filter(|s| !self.timers.iter().any(|t| t.id == s.id));
        let new: Vec<Timer> = new.map(Timer::from_setting).collect();
        self.timers.extend(new);
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let list: Vec<TimerSetting> = self.timers.iter().map(Timer::setting).collect();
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

/// Today, counted from Monday (0).
pub fn weekday() -> u8 {
    jiff::Zoned::now().weekday().to_monday_zero_offset() as u8
}

/// "10:30", for a time of day in seconds after midnight.
pub fn time_of_day(seconds: u32) -> String {
    let (hour, minute, second) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    let half = if hour < 12 { t("AM") } else { t("PM") };
    let hour = (hour + 11) % 12 + 1;
    if second == 0 {
        tf(
            "{hour}:{minute} {half}",
            &[&hour, &format!("{:02}", minute), &half],
        )
    } else {
        tf(
            "{hour}:{minute}:{second} {half}",
            &[
                &hour,
                &format!("{:02}", minute),
                &format!("{:02}", second),
                &half,
            ],
        )
    }
}

fn kind_of(kind: &str, seconds: u32) -> TimerKind {
    match kind {
        "countup" => TimerKind::CountUp,
        "until" => TimerKind::Until(seconds % 86_400),
        _ => TimerKind::Countdown(seconds.max(1)),
    }
}
