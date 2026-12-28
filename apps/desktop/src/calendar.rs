//! What Lucerna does by itself on a day and at a time: calendar events,
//! once or again and again, that carry out steps.

use crate::language::{t, tf, tr};
use jiff::{
    ToSpan,
    civil::{Date, DateTime, Time, Weekday},
};
use lucerna_storage::settings::{EventSetting, RepeatSetting};

/// An event missed by more than this many seconds, because the computer
/// slept or Lucerna wasn't open, isn't made up for.
const LATE: i64 = 60;

/// Whether `event` is on this day, skipped or not.
pub fn falls_on(event: &EventSetting, date: Date) -> bool {
    let bit = 1u8 << date.weekday().to_monday_zero_offset();
    match &event.repeat {
        RepeatSetting::Once(day) => day.parse().is_ok_and(|d: Date| d == date),
        RepeatSetting::Weekly { days, every, from } => {
            if days & bit == 0 {
                return false;
            }
            let Ok(from) = from.parse::<Date>() else {
                return true;
            };
            // Weeks are counted from the one the event starts in.
            let weeks = sunday_of(from)
                .until(sunday_of(date))
                .map_or(0, |s| s.get_days() / 7);
            date >= from && weeks.rem_euclid((*every).max(1) as i32) == 0
        }
        RepeatSetting::Monthly { week, day } => {
            date.weekday() == weekday(*day)
                && match week {
                    0 => date.day() + 7 > date.days_in_month(),
                    n => (date.day() - 1) / 7 + 1 == *n as i8,
                }
        }
    }
}

fn sunday_of(date: Date) -> Date {
    date.checked_sub(i64::from(date.weekday().to_sunday_zero_offset()).days())
        .unwrap_or(date)
}

/// A day of the week counted from Monday (0).
pub fn weekday(day: u8) -> Weekday {
    Weekday::from_monday_zero_offset(day.min(6) as i8).unwrap_or(Weekday::Sunday)
}

/// Whether `event` runs on this day: it falls on it, is on, and wasn't
/// skipped.
pub fn runs_on(event: &EventSetting, date: Date) -> bool {
    !event.off && falls_on(event, date) && !event.skip.contains(&date.to_string())
}

fn moment(event: &EventSetting, date: Date) -> DateTime {
    let s = event.seconds.min(86_399);
    let time = Time::new((s / 3600) as i8, (s / 60 % 60) as i8, (s % 60) as i8, 0);
    date.to_datetime(time.unwrap_or(Time::midnight()))
}

/// Whether its moment came between the last look and now.
pub fn due(event: &EventSetting, last: DateTime, now: DateTime) -> bool {
    let at = moment(event, now.date());
    let late = at.until(now).map_or(i64::MAX, |s| {
        i64::from(s.get_hours()) * 3600 + s.get_minutes() * 60 + s.get_seconds()
    });
    runs_on(event, now.date()) && last < at && at <= now && late < LATE
}

/// The next time it runs within a day from now.
pub fn next(event: &EventSetting, now: DateTime) -> Option<DateTime> {
    [now.date(), now.date().tomorrow().ok()?]
        .into_iter()
        .filter(|d| runs_on(event, *d))
        .map(|d| moment(event, d))
        .find(|at| *at > now)
}

/// When it happens, in words: "Every Sun at 10:30 AM".
pub fn when(event: &EventSetting) -> String {
    let at = crate::timers::time_of_day(event.seconds);
    match &event.repeat {
        RepeatSetting::Once(day) => tf("{} at {at}", &[&crate::shell::show_date(day), &at]),
        RepeatSetting::Weekly { days, every, .. } => {
            let names: Vec<_> = (0..7u8)
                .filter(|d| days & (1 << d) != 0)
                .map(|d| t(crate::actions_screen::DAYS[usize::from(d)]))
                .collect();
            let names = match names.len() {
                0 => return t("On no day").into(),
                7 => {
                    return match every {
                        0 | 1 => tf("Every day at {at}", &[&at]),
                        2 => tf("Every day, every other week, at {at}", &[&at]),
                        n => tf("Every day, every {n} weeks, at {at}", &[&n, &at]),
                    };
                }
                _ => names.join(", "),
            };
            match every {
                0 | 1 => tf("Every {names} at {at}", &[&names, &at]),
                2 => tf("Every other {names} at {at}", &[&names, &at]),
                n => tf("Every {n} weeks on {names} at {at}", &[&n, &names, &at]),
            }
        }
        RepeatSetting::Monthly { week, day } => tf(
            "{} {} of the month at {at}",
            &[
                &t(WEEKS[usize::from(*week).min(4)]),
                &t(crate::actions_screen::DAYS[usize::from(*day).min(6)]),
                &at,
            ],
        ),
    }
}

/// Which week of the month, by number; 0 is the last.
pub const WEEKS: [&str; 5] = [
    tr!("Last"),
    tr!("First"),
    tr!("Second"),
    tr!("Third"),
    tr!("Fourth"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn event(repeat: RepeatSetting) -> EventSetting {
        EventSetting {
            id: 1,
            name: "Pre-service".into(),
            seconds: 37_800,
            repeat,
            ..Default::default()
        }
    }

    const SUNDAY: u8 = 0b100_0000;

    #[test]
    fn events_fall_on_their_days() {
        let once = event(RepeatSetting::Once("2026-12-24".into()));
        assert!(falls_on(&once, date(2026, 12, 24)));
        assert!(!falls_on(&once, date(2027, 12, 24)));
        let weekly = |every| {
            event(RepeatSetting::Weekly {
                days: SUNDAY,
                every,
                from: "2026-12-20".into(),
            })
        };
        assert!(falls_on(&weekly(1), date(2026, 12, 27)));
        assert!(
            !falls_on(&weekly(1), date(2026, 12, 13)),
            "before it starts"
        );
        assert!(!falls_on(&weekly(2), date(2026, 12, 27)));
        assert!(falls_on(&weekly(2), date(2027, 1, 3)));
        let first = event(RepeatSetting::Monthly { week: 1, day: 6 });
        assert!(falls_on(&first, date(2027, 1, 3)));
        assert!(!falls_on(&first, date(2027, 1, 10)));
        let last = event(RepeatSetting::Monthly { week: 0, day: 6 });
        assert!(falls_on(&last, date(2027, 1, 31)));
        assert!(!falls_on(&last, date(2027, 1, 24)));
    }

    #[test]
    fn an_event_runs_once_and_never_late() {
        let mut e = event(RepeatSetting::Weekly {
            days: SUNDAY,
            every: 1,
            from: String::new(),
        });
        let day = date(2026, 12, 27);
        let at = |h, m, s| day.at(h, m, s, 0);
        assert!(due(&e, at(10, 29, 59), at(10, 30, 0)));
        assert!(!due(&e, at(10, 30, 0), at(10, 30, 1)));
        // The computer slept through it.
        assert!(!due(&e, at(9, 0, 0), at(14, 0, 0)));
        assert_eq!(next(&e, at(9, 0, 0)), Some(at(10, 30, 0)));
        assert_eq!(next(&e, at(11, 0, 0)), None);
        e.skip.push("2026-12-27".into());
        assert!(!due(&e, at(10, 29, 59), at(10, 30, 0)));
        assert_eq!(when(&e), "Every Sun at 10:30 AM");
    }
}
