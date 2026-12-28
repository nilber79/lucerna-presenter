//! Variables: named values slides show wherever their words say
//! `{name}`. The live engine holds them; every change is also saved in the
//! settings, so they are there after a restart.

use crate::language::{t, tf, tr};
use std::{cell::RefCell, path::Path, rc::Rc, time::Duration};

use gpui::{App, AppContext as _, Entity};
use lucerna_core::Command;
use lucerna_media::SoundTags;
use lucerna_storage::settings::{Settings, VariableSetting};

use crate::{live::Live, media::Media, music::Music, settings::AppSettings, song_details};

/// Title, artist and album of the song that plays, in one line and without
/// gaps for what isn't known.
pub const MUSIC_CREDITS: &str = "Music credits";

/// How long what plays is, and how long it has left. The left ones count
/// down every second.
const PLACES: [(&str, &str); 4] = [
    ("Media length", tr!("How long the video on the screens is")),
    ("Media time left", tr!("How long that video still plays")),
    ("Music length", tr!("How long the song that plays is")),
    ("Music time left", tr!("How long that song still plays")),
];

/// How often the times above are looked at.
const TICK: Duration = Duration::from_millis(200);

/// What the designer shows for a variable that is empty now.
pub fn sample(name: &str) -> String {
    match name {
        "Media length" | "Music length" => "4:30".into(),
        "Media time left" | "Music time left" => "1:15".into(),
        "Weather" => "Partly cloudy".into(),
        "Temperature" => "72\u{b0}".into(),
        "Weather high" => "78\u{b0}".into(),
        "Weather low" => "61\u{b0}".into(),
        name => name.to_string(),
    }
}

/// The two times as shown: whole seconds, the time left rounded up so that
/// it reaches 0:00 at the very end. One that loops counts to the end of
/// each round.
fn times(at: Option<Duration>, length: Option<Duration>) -> [String; 2] {
    let clock = crate::background_bar::clock;
    let Some(length) = length.filter(|l| !l.is_zero()) else {
        return Default::default();
    };
    let left = at.map(|at| {
        let left = length.saturating_sub(at).as_millis() as u64;
        clock(Duration::from_secs(left.div_ceil(1000)))
    });
    [
        clock(Duration::from_secs_f64(length.as_secs_f64().round())),
        left.unwrap_or_default(),
    ]
}

/// Where a file is and how long it is, counted within the part of it from
/// `start` to `end` (0 for the file's own), in milliseconds.
fn playing_part(
    at: Option<Duration>,
    length: Option<Duration>,
    (start, end): (u32, u32),
) -> (Option<Duration>, Option<Duration>) {
    let ms = |ms: u32| Duration::from_millis(ms.into());
    let last = match length {
        Some(length) if end > start => Some(length.min(ms(end))),
        length => length,
    };
    (
        at.map(|at| at.saturating_sub(ms(start))),
        last.map(|last| last.saturating_sub(ms(start))),
    )
}

/// Keeps the variables with the times of what plays.
pub fn follow_times(
    media: &Entity<Media>,
    music: &Entity<Music>,
    live: &Entity<Live>,
    cx: &mut App,
) {
    let (media, music, live) = (media.downgrade(), music.downgrade(), live.downgrade());
    cx.spawn(async move |cx| {
        loop {
            let going = cx.update(|cx| {
                let (media, music, live) = (media.upgrade()?, music.upgrade()?, live.upgrade()?);
                let video = media.read(cx).background_status(cx);
                let song = music.read(cx).status();
                // Only the part of the file that plays counts.
                let background = live.read(cx).snapshot().background.clone();
                let part = background.map_or((0, 0), |m| (m.start_ms, m.end_ms));
                let [length, left] = video.map_or_else(Default::default, |v| {
                    let (at, length) = playing_part(v.at, v.length, part);
                    times(at, length)
                });
                let [song_length, song_left] =
                    song.map_or_else(Default::default, |s| times(Some(s.at), Some(s.length)));
                let now = [length, left, song_length, song_left];
                let variables = &live.read(cx).snapshot().variables;
                let changed: Vec<_> = PLACES
                    .iter()
                    .zip(now)
                    .filter(|((name, _), now)| variables.get(*name) != Some(now))
                    .map(|((name, _), now)| Command::SetVariable(name.to_string(), now))
                    .collect();
                if !changed.is_empty() {
                    live.update(cx, |l, cx| {
                        for command in changed {
                            l.apply(command, cx);
                        }
                    });
                }
                Some(())
            });
            if going.is_none() {
                break;
            }
            cx.background_executor().timer(TICK).await;
        }
    })
    .detach();
}

/// The variables Lucerna sets itself, and what they are. They aren't saved.
pub fn own(settings: &Settings) -> Vec<(String, String)> {
    let mut all: Vec<_> = song_details::names(settings)
        .into_iter()
        .map(|name| {
            let about = match name.as_str() {
                "Title" => t("The song that plays").to_string(),
                "Artist" => t("Who plays it").into(),
                "Album" => t("The album it is on").into(),
                own => tf("{own} of the song that plays", &[&own]),
            };
            (song_details::variable(&name), about)
        })
        .collect();
    let line = t("Title, artist and album in one line").into();
    all.insert(3, (MUSIC_CREDITS.into(), line));
    let more = PLACES.into_iter().chain(crate::weather::NAMES);
    all.extend(more.map(|(name, about)| (name.to_string(), t(about).to_string())));
    all
}

/// Whether Lucerna sets this variable itself.
pub fn is_own(settings: &Settings, name: &str) -> bool {
    own(settings).iter().any(|(own, _)| own == name)
}

/// The song the music variables are for, with what its file says once read.
type Song = Rc<RefCell<Option<(String, Option<SoundTags>)>>>;

/// Keeps the music variables as the song that plays, and as what the
/// operator writes about it.
pub fn follow_music(
    music: &Entity<Music>,
    live: &Entity<Live>,
    settings: &Entity<AppSettings>,
    cx: &mut App,
) {
    let song = Song::default();
    let set: Rc<RefCell<Vec<String>>> = Rc::default();
    let show = {
        let (song, live, settings) = (song.clone(), live.clone(), settings.clone());
        move |cx: &mut App| {
            let settings = settings.read(cx).get();
            let values = match &*song.borrow() {
                Some((path, Some(tags))) => song_details::of(settings, Path::new(path), tags),
                Some((_, None)) => return,
                None => song_details::names(settings)
                    .into_iter()
                    .map(|name| (name, String::new()))
                    .collect(),
            };
            let credits: Vec<&str> = values[..3]
                .iter()
                .map(|(_, value)| value.as_str())
                .filter(|v| !v.is_empty())
                .collect();
            let credits = credits.join(" \u{00b7} ");
            let mut all = vec![(MUSIC_CREDITS.to_string(), credits)];
            all.extend(
                values
                    .into_iter()
                    .map(|(name, value)| (song_details::variable(&name), value)),
            );
            let names = all.iter().map(|(name, _)| name.clone()).collect();
            let before = set.replace(names);
            live.update(cx, |l, cx| {
                for name in before {
                    if !all.iter().any(|(n, _)| *n == name) {
                        l.apply(Command::RemoveVariable(name), cx);
                    }
                }
                for (name, value) in all {
                    if l.snapshot().variables.get(&name) != Some(&value) {
                        l.apply(Command::SetVariable(name, value), cx);
                    }
                }
            });
        }
    };
    show(cx);
    let again = show.clone();
    cx.observe(settings, move |_, cx| again(cx)).detach();
    cx.observe(music, move |music, cx| {
        let plays = music.read(cx).song().map(str::to_string);
        if song.borrow().as_ref().map(|(path, _)| path) == plays.as_ref() {
            return;
        }
        *song.borrow_mut() = plays.clone().map(|path| (path, None));
        let Some(plays) = plays else {
            show(cx);
            return;
        };
        let file = plays.clone();
        let read = cx.background_spawn(async move { lucerna_media::sound_tags(&file) });
        let (song, show) = (song.clone(), show.clone());
        cx.spawn(async move |cx| {
            let tags = read.await;
            cx.update(|cx| {
                // Another song may play by now.
                if let Some((path, read)) = &mut *song.borrow_mut()
                    && *path == plays
                {
                    *read = Some(tags);
                }
                show(cx);
            });
        })
        .detach();
    })
    .detach();
}

/// Puts the saved variables into the live engine, at startup.
pub fn load(live: &Entity<Live>, settings: &Entity<AppSettings>, cx: &mut App) {
    let saved = settings.read(cx).get().variables.clone();
    live.update(cx, |l, cx| {
        for v in saved {
            l.apply(Command::SetVariable(v.name, v.value), cx);
        }
    });
}

/// Sets a variable and saves it.
pub fn set(
    live: &Entity<Live>,
    settings: &Entity<AppSettings>,
    name: &str,
    value: &str,
    cx: &mut App,
) {
    if is_own(settings.read(cx).get(), name) {
        return;
    }
    live.update(cx, |l, cx| {
        l.apply(Command::SetVariable(name.into(), value.into()), cx)
    });
    save(live, settings, cx);
}

/// Removes a variable and saves.
pub fn remove(live: &Entity<Live>, settings: &Entity<AppSettings>, name: &str, cx: &mut App) {
    live.update(cx, |l, cx| {
        l.apply(Command::RemoveVariable(name.into()), cx)
    });
    save(live, settings, cx);
}

/// Renames a variable, keeping its value.
pub fn rename(
    live: &Entity<Live>,
    settings: &Entity<AppSettings>,
    from: &str,
    to: &str,
    cx: &mut App,
) {
    let to = to.trim();
    if to.is_empty() || to == from || is_own(settings.read(cx).get(), to) {
        return;
    }
    let value = live
        .read(cx)
        .snapshot()
        .variables
        .get(from)
        .cloned()
        .unwrap_or_default();
    live.update(cx, |l, cx| {
        l.apply(Command::RemoveVariable(from.into()), cx);
        l.apply(Command::SetVariable(to.into(), value), cx);
    });
    save(live, settings, cx);
}

fn save(live: &Entity<Live>, settings: &Entity<AppSettings>, cx: &mut App) {
    let list: Vec<VariableSetting> = live
        .read(cx)
        .snapshot()
        .variables
        .iter()
        .filter(|(name, _)| !is_own(settings.read(cx).get(), name))
        .map(|(name, value)| VariableSetting {
            name: name.clone(),
            value: value.clone(),
        })
        .collect();
    settings.update(cx, |s, cx| s.update(|s| s.variables = list, cx));
}

#[cfg(test)]
mod tests {
    use super::{Duration, playing_part, times};

    #[test]
    fn a_part_of_a_file_counts_from_its_own_start() {
        let s = |s: u64| Some(Duration::from_secs(s));
        assert_eq!(playing_part(s(15), s(60), (10_000, 30_000)), (s(5), s(20)));
        assert_eq!(playing_part(s(15), s(60), (10_000, 0)), (s(5), s(50)));
        assert_eq!(playing_part(s(15), s(60), (0, 0)), (s(15), s(60)));
    }

    #[test]
    fn time_left_reaches_zero_at_the_end() {
        let s = |s: f64| Some(Duration::from_secs_f64(s));
        assert_eq!(times(s(0.0), s(90.4)), ["1:30", "1:31"]);
        assert_eq!(times(s(89.5), s(90.4)), ["1:30", "0:01"]);
        assert_eq!(times(s(90.4), s(90.4)), ["1:30", "0:00"]);
        assert_eq!(times(s(3.0), s(10.0)), ["0:10", "0:07"]);
        assert_eq!(times(s(3.0), None), ["", ""]);
    }
}
