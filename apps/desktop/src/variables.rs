//! Variables: named values slides show wherever their words say
//! `{name}`. The live engine holds them; every change is also saved in the
//! settings, so they are there after a restart.

use std::{cell::RefCell, path::Path, rc::Rc};

use gpui::{App, AppContext as _, Entity};
use lucerna_core::Command;
use lucerna_media::SoundTags;
use lucerna_storage::settings::{Settings, VariableSetting};

use crate::{live::Live, music::Music, settings::AppSettings, song_details};

/// Title, artist and album of the song that plays, in one line and without
/// gaps for what isn't known.
pub const MUSIC_CREDITS: &str = "Music credits";

/// The variables Lucerna sets itself, and what they are. They aren't saved.
pub fn own(settings: &Settings) -> Vec<(String, String)> {
    let mut all: Vec<_> = song_details::names(settings)
        .into_iter()
        .map(|name| {
            let about = match name.as_str() {
                "Title" => "The song that plays".to_string(),
                "Artist" => "Who plays it".into(),
                "Album" => "The album it is on".into(),
                own => format!("{own} of the song that plays"),
            };
            (song_details::variable(&name), about)
        })
        .collect();
    let line = "Title, artist and album in one line".into();
    all.insert(3, (MUSIC_CREDITS.into(), line));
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
