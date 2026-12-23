//! Variables: named values slides show wherever their words say
//! `{name}`. The live engine holds them; every change is also saved in the
//! settings, so they are there after a restart.

use std::cell::RefCell;

use gpui::{App, AppContext as _, Entity};
use lucerna_core::Command;
use lucerna_storage::settings::VariableSetting;

use crate::{live::Live, music::Music, settings::AppSettings};

/// The song that plays now, for words such as `{Music title}`. Lucerna
/// sets these itself, and they aren't saved.
pub const MUSIC_TITLE: &str = "Music title";
/// Who plays it.
pub const MUSIC_ARTIST: &str = "Music artist";
/// The album it is on.
pub const MUSIC_ALBUM: &str = "Music album";
/// All of it in one line, without gaps for what the file doesn't say.
pub const MUSIC_CREDITS: &str = "Music credits";

/// The variables Lucerna sets itself, and what they are.
pub const OWN: [(&str, &str); 4] = [
    (MUSIC_TITLE, "The song that plays"),
    (MUSIC_ARTIST, "Who plays it"),
    (MUSIC_ALBUM, "The album it is on"),
    (MUSIC_CREDITS, "Title, artist and album in one line"),
];

/// Whether Lucerna sets this variable itself.
pub fn is_own(name: &str) -> bool {
    OWN.iter().any(|(own, _)| *own == name)
}

/// Keeps the music variables as the song that plays.
pub fn follow_music(music: &Entity<Music>, live: &Entity<Live>, cx: &mut App) {
    set_music(live, None, cx);
    let last = RefCell::new(None);
    let live = live.clone();
    cx.observe(music, move |music, cx| {
        let song = music.read(cx).song().map(str::to_string);
        if *last.borrow() == song {
            return;
        }
        *last.borrow_mut() = song.clone();
        let Some(song) = song else {
            set_music(&live, None, cx);
            return;
        };
        let file = song.clone();
        let read = cx.background_spawn(async move { lucerna_media::sound_tags(&file) });
        let (live, music) = (live.clone(), music.downgrade());
        cx.spawn(async move |cx| {
            let tags = read.await;
            cx.update(|cx| {
                // Another song may play by now.
                let still = music
                    .upgrade()
                    .is_some_and(|m| m.read(cx).song() == Some(song.as_str()));
                if still {
                    let title = tags.title.unwrap_or_else(|| crate::music::song_name(&song));
                    let rest = [tags.artist, tags.album].map(Option::unwrap_or_default);
                    set_music(&live, Some((title, rest)), cx);
                }
            });
        })
        .detach();
    })
    .detach();
}

fn set_music(live: &Entity<Live>, song: Option<(String, [String; 2])>, cx: &mut App) {
    let (title, [artist, album]) = song.unwrap_or_default();
    let credits = [&title, &artist, &album]
        .into_iter()
        .filter(|s| !s.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" \u{00b7} ");
    live.update(cx, |l, cx| {
        for (name, value) in [
            (MUSIC_TITLE, title),
            (MUSIC_ARTIST, artist),
            (MUSIC_ALBUM, album),
            (MUSIC_CREDITS, credits),
        ] {
            l.apply(Command::SetVariable(name.into(), value), cx);
        }
    });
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
    if is_own(name) {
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
    if to.is_empty() || to == from || is_own(to) {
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
        .filter(|(name, _)| !is_own(name))
        .map(|(name, value)| VariableSetting {
            name: name.clone(),
            value: value.clone(),
        })
        .collect();
    settings.update(cx, |s, cx| s.update(|s| s.variables = list, cx));
}
