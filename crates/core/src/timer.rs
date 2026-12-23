//! Timers: a countdown for a length of time, a countdown to a time of day
//! (the service start), or a count up (how long the sermon has run). Core
//! does the arithmetic from times the app passes in, so it stays testable
//! and free of clocks.

/// What a timer counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerKind {
    /// Down from this many seconds, then into overtime.
    Countdown(u32),
    /// Up from zero.
    CountUp,
    /// Down to this time of day, in seconds after midnight, then into
    /// overtime for an hour. It follows the clock, and is only on or off.
    Until(u32),
}

/// How long a countdown to a time of day goes on after it, in seconds.
const OVERTIME: i64 = 3600;

/// A running or paused timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimerRun {
    kind: TimerKind,
    /// When it last started, in milliseconds on the app's clock; `None`
    /// while paused.
    started_ms: Option<i64>,
    /// Time counted before the last start, in milliseconds.
    banked_ms: i64,
    /// Whether a countdown to a time of day is switched off.
    off: bool,
}

impl TimerRun {
    /// A timer that hasn't started.
    pub fn new(kind: TimerKind) -> Self {
        TimerRun {
            kind,
            started_ms: None,
            banked_ms: 0,
            off: false,
        }
    }

    /// What it counts.
    pub fn kind(&self) -> TimerKind {
        self.kind
    }

    /// Changes what it counts, starting over.
    pub fn set_kind(&mut self, kind: TimerKind) {
        *self = TimerRun {
            off: self.off && matches!(kind, TimerKind::Until(_)),
            ..TimerRun::new(kind)
        };
    }

    /// Whether it is counting. A countdown to a time of day does unless it
    /// is off, but see [`TimerRun::counts_at`].
    pub fn running(&self) -> bool {
        match self.kind {
            TimerKind::Until(_) => !self.off,
            _ => self.started_ms.is_some(),
        }
    }

    /// Whether it is counting at this time of day: a countdown to a time is
    /// over an hour after it.
    pub fn counts_at(&self, seconds_of_day: u32) -> bool {
        self.running()
            && match self.kind {
                TimerKind::Until(target) => {
                    i64::from(seconds_of_day) - i64::from(target) <= OVERTIME
                }
                _ => true,
            }
    }

    /// Starts or carries on counting.
    pub fn start(&mut self, now_ms: i64) {
        self.off = false;
        if self.started_ms.is_none() {
            self.started_ms = Some(now_ms);
        }
    }

    /// Stops counting, keeping the time so far.
    pub fn pause(&mut self, now_ms: i64) {
        self.off = true;
        if let Some(started) = self.started_ms.take() {
            self.banked_ms += now_ms - started;
        }
    }

    /// Back to the start, not counting.
    pub fn reset(&mut self) {
        self.started_ms = None;
        self.banked_ms = 0;
    }

    /// The milliseconds counted so far.
    pub fn counted(&self, now_ms: i64) -> i64 {
        self.banked_ms + self.started_ms.map_or(0, |started| now_ms - started)
    }

    /// Goes on from `counted_ms`, running or not.
    pub fn carry_on(&mut self, counted_ms: i64, running: bool, now_ms: i64) {
        self.banked_ms = counted_ms;
        self.started_ms = running.then_some(now_ms);
    }

    /// The seconds to show: what is left for a countdown (negative in
    /// overtime), what has passed for a count up. `now_ms` is the app's
    /// clock; `seconds_of_day` the local time, for countdowns to a time.
    pub fn seconds(&self, now_ms: i64, seconds_of_day: u32) -> i64 {
        let counted_ms = self.counted(now_ms);
        match self.kind {
            TimerKind::Countdown(total) => {
                let left_ms = i64::from(total) * 1000 - counted_ms;
                // Round up while time is left, so "0:00" means time is up.
                if left_ms > 0 {
                    (left_ms + 999) / 1000
                } else {
                    left_ms / 1000
                }
            }
            TimerKind::CountUp => counted_ms.div_euclid(1000),
            TimerKind::Until(target) => i64::from(target) - i64::from(seconds_of_day),
        }
    }
}

/// "4:59", "1:02:03", or "-0:12" in overtime.
pub fn format_seconds(seconds: i64) -> String {
    let sign = if seconds < 0 { "-" } else { "" };
    let s = seconds.unsigned_abs();
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{sign}{h}:{m:02}:{s:02}")
    } else {
        format!("{sign}{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_countdown_counts_down_pauses_and_runs_into_overtime() {
        let mut t = TimerRun::new(TimerKind::Countdown(300));
        assert_eq!(t.seconds(0, 0), 300);
        assert!(!t.running());
        t.start(1_000);
        assert_eq!(t.seconds(61_000, 0), 240);
        t.pause(61_000);
        assert_eq!(t.seconds(500_000, 0), 240);
        t.start(500_000);
        assert_eq!(t.seconds(740_000, 0), 0);
        assert_eq!(t.seconds(752_000, 0), -12);
        t.reset();
        assert_eq!(t.seconds(900_000, 0), 300);
    }

    #[test]
    fn a_count_up_counts_from_zero() {
        let mut t = TimerRun::new(TimerKind::CountUp);
        t.start(10_000);
        assert_eq!(t.seconds(72_500, 0), 62);
    }

    #[test]
    fn a_countdown_to_a_time_follows_the_clock() {
        let t = TimerRun::new(TimerKind::Until(10 * 3600 + 30 * 60)); // 10:30
        assert!(t.running());
        assert_eq!(t.seconds(0, 10 * 3600 + 25 * 60), 300);
        assert_eq!(t.seconds(0, 10 * 3600 + 31 * 60), -60);
        // It is over an hour later, and doesn't start on tomorrow's.
        assert!(t.counts_at(11 * 3600));
        assert!(!t.counts_at(23 * 3600));
        let mut off = t;
        off.pause(0);
        assert!(!off.running() && !off.counts_at(10 * 3600));
        off.start(0);
        assert!(off.running());
    }

    #[test]
    fn times_read_like_a_clock() {
        assert_eq!(format_seconds(299), "4:59");
        assert_eq!(format_seconds(3723), "1:02:03");
        assert_eq!(format_seconds(-12), "-0:12");
        assert_eq!(format_seconds(0), "0:00");
    }
}
