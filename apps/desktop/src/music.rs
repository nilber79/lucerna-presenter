//! The music layer: playlists of songs, and sounds that slides and actions
//! play. It has its own strip in the mixer and keeps going whatever the
//! slides do.

use crate::language::tf;
use std::time::{Duration, Instant};

use gpui::{Context, Entity, Task};
use lucerna_core::Playlist;
use lucerna_media::{Player, PlayerState};
use lucerna_storage::settings::PlaylistSetting;

use crate::{media::Media, settings::AppSettings};

/// How often fades and the ends of songs are looked at.
const TICK: Duration = Duration::from_millis(50);

/// How long music takes to fade out when stopped.
const STOP_FADE: Duration = Duration::from_millis(800);

/// What the operator sees of the music.
#[derive(Debug, Clone, PartialEq)]
pub struct MusicStatus {
    /// The playlist's id; `None` for a single sound.
    pub playlist: Option<u32>,
    /// The playlist's name, or the sound's.
    pub name: String,
    /// The song playing, by file name.
    pub song: String,
    pub position: usize,
    pub count: usize,
    pub paused: bool,
    pub repeat: bool,
    pub shuffle: bool,
    pub at: Duration,
    pub length: Duration,
}

struct Playing {
    player: Box<dyn Player>,
    since: Instant,
    fade_in: Duration,
}

struct Leaving {
    player: Box<dyn Player>,
    since: Instant,
    fade: Duration,
}

struct Running {
    id: Option<u32>,
    name: String,
    list: Playlist,
    fade: Duration,
    paused: bool,
}

/// Plays music.
pub struct Music {
    media: Entity<Media>,
    settings: Entity<AppSettings>,
    running: Option<Running>,
    now: Option<Playing>,
    leaving: Vec<Leaving>,
    last_error: Option<String>,
    /// Playlists that ended by themselves since last asked, for actions
    /// that wait for it.
    ended: Vec<u32>,
    /// Songs played on their own that ended, by their files.
    ended_files: Vec<String>,
    /// The sound buttons that play, by id.
    pads: Vec<(u32, Box<dyn Player>)>,
    _tick: Task<()>,
}

impl Music {
    /// Nothing playing yet.
    pub fn new(
        media: Entity<Media>,
        settings: Entity<AppSettings>,
        cx: &mut Context<Self>,
    ) -> Self {
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        });
        Self {
            media,
            settings,
            running: None,
            now: None,
            leaving: Vec::new(),
            last_error: None,
            ended: Vec::new(),
            ended_files: Vec::new(),
            pads: Vec::new(),
            _tick: tick,
        }
    }

    /// Whether music plays (or is paused).
    pub fn active(&self) -> bool {
        self.running.is_some()
    }

    /// The file of the song that plays.
    pub fn song(&self) -> Option<&str> {
        self.running.as_ref()?.list.current()
    }

    /// Why the last song could not play.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Playlists that ended since the last call.
    pub fn take_ended(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.ended)
    }

    /// Single songs that ended since the last call.
    pub fn take_ended_files(&mut self) -> Vec<String> {
        std::mem::take(&mut self.ended_files)
    }

    /// What plays now.
    pub fn status(&self) -> Option<MusicStatus> {
        let running = self.running.as_ref()?;
        let player = self.now.as_ref().map(|n| &n.player);
        Some(MusicStatus {
            playlist: running.id,
            name: running.name.clone(),
            song: running.list.current().map(song_name).unwrap_or_default(),
            position: running.list.position() + 1,
            count: running.list.len(),
            paused: running.paused,
            repeat: running.list.repeats(),
            shuffle: running.list.shuffled(),
            at: player.and_then(|p| p.position()).unwrap_or_default(),
            length: player.and_then(|p| p.duration()).unwrap_or_default(),
        })
    }

    /// Plays a playlist's sound files from the top.
    pub fn play_list(&mut self, playlist: &PlaylistSetting, cx: &mut Context<Self>) {
        let files: Vec<String> = playlist
            .items
            .iter()
            .filter(|i| is_audio(&i.path.to_string_lossy()))
            .map(|i| i.path.to_string_lossy().into_owned())
            .collect();
        if files.is_empty() {
            self.last_error = Some(tf("{} has no music", &[&playlist.name]));
            cx.notify();
            return;
        }
        let mut list = Playlist::new(files, playlist.shuffle, crate::media::seed());
        list.set_repeat(playlist.repeat);
        self.running = Some(Running {
            id: Some(playlist.id),
            name: playlist.name.clone(),
            list,
            fade: Duration::from_secs(u64::from(playlist.fade_seconds)),
            paused: false,
        });
        self.start_current(cx);
    }

    /// Plays one sound once.
    pub fn play_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let mut list = Playlist::new(vec![path.to_string()], false, 1);
        list.set_repeat(false);
        self.running = Some(Running {
            id: None,
            name: song_name(path),
            list,
            fade: Duration::ZERO,
            paused: false,
        });
        self.start_current(cx);
    }

    /// Plays the sound of a button over everything else, or stops it.
    pub fn toggle_pad(&mut self, id: u32, path: &str, cx: &mut Context<Self>) {
        self.last_error = None;
        if self.pads.iter().any(|(pad, _)| *pad == id) {
            self.stop_pad(id, cx);
            return;
        }
        let route = self.media.read(cx).route();
        match lucerna_media::open_audio(path, &route, 1.0) {
            Ok(player) => self.pads.push((id, player)),
            Err(error) => self.last_error = Some(tf("{}: {error}", &[&song_name(path), &error])),
        }
        cx.notify();
    }

    /// Stops the sound of a button.
    pub fn stop_pad(&mut self, id: u32, cx: &mut Context<Self>) {
        let (stopped, kept) = std::mem::take(&mut self.pads)
            .into_iter()
            .partition(|(pad, _)| *pad == id);
        self.pads = kept;
        self.let_pads_go(stopped);
        cx.notify();
    }

    fn let_pads_go(&mut self, pads: Vec<(u32, Box<dyn Player>)>) {
        self.leaving
            .extend(pads.into_iter().map(|(_, player)| Leaving {
                player,
                since: Instant::now(),
                fade: Duration::from_millis(150),
            }));
    }

    /// Whether the sound of any button plays.
    pub fn pads_play(&self) -> bool {
        !self.pads.is_empty()
    }

    /// How far a button's sound is and how long it lasts, while it plays.
    pub fn pad_place(&self, id: u32) -> Option<(Duration, Duration)> {
        let (_, player) = self.pads.iter().find(|(pad, _)| *pad == id)?;
        Some((
            player.position().unwrap_or_default(),
            player.duration().unwrap_or_default(),
        ))
    }

    /// Fades out and stops.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.running = None;
        let pads = std::mem::take(&mut self.pads);
        self.let_pads_go(pads);
        self.let_go(STOP_FADE);
        cx.notify();
    }

    /// Pauses, or carries on.
    pub fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        if let (Some(running), Some(now)) = (self.running.as_mut(), self.now.as_ref()) {
            running.paused = !running.paused;
            if running.paused {
                now.player.pause();
            } else {
                now.player.play();
            }
        }
        cx.notify();
    }

    /// The next song now.
    pub fn next(&mut self, cx: &mut Context<Self>) {
        self.move_on(cx);
    }

    /// Back to the start of the song, or to the one before if it has only
    /// just started.
    pub fn back(&mut self, cx: &mut Context<Self>) {
        let early = self
            .now
            .as_ref()
            .and_then(|n| n.player.position())
            .is_none_or(|p| p < Duration::from_secs(3));
        if early {
            if let Some(running) = self.running.as_mut() {
                running.list.back();
            }
            self.start_current(cx);
        } else if let Some(now) = &self.now {
            now.player.seek(Duration::ZERO);
        }
        cx.notify();
    }

    /// Jumps to a place in the song, from 0 to 1.
    pub fn seek(&mut self, place: f64, cx: &mut Context<Self>) {
        if let Some(now) = &self.now
            && let Some(length) = now.player.duration()
        {
            now.player.seek(length.mul_f64(place.clamp(0.0, 1.0)));
        }
        cx.notify();
    }

    /// Turns shuffle or repeat on or off for the running playlist, and
    /// keeps that in the playlist.
    pub fn set_modes(
        &mut self,
        shuffle: Option<bool>,
        repeat: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        if let Some(shuffle) = shuffle {
            running.list.set_shuffle(shuffle);
        }
        if let Some(repeat) = repeat {
            running.list.set_repeat(repeat);
        }
        let id = running.id;
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if let Some(p) = s.playlists.iter_mut().find(|p| Some(p.id) == id) {
                        p.shuffle = shuffle.unwrap_or(p.shuffle);
                        p.repeat = repeat.unwrap_or(p.repeat);
                    }
                },
                cx,
            )
        });
        cx.notify();
    }

    fn let_go(&mut self, fade: Duration) {
        if let Some(now) = self.now.take() {
            self.leaving.push(Leaving {
                player: now.player,
                since: Instant::now(),
                fade,
            });
        }
    }

    fn start_current(&mut self, cx: &mut Context<Self>) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        running.paused = false;
        let fade = running.fade;
        let Some(path) = running.list.current().map(str::to_string) else {
            return;
        };
        // Nothing to fade over: start at full level.
        let fade_in = if self.now.is_some() {
            fade
        } else {
            Duration::ZERO
        };
        self.let_go(fade.max(Duration::from_millis(150)));
        let route = self.media.read(cx).route();
        let level = if fade_in.is_zero() { 1.0 } else { 0.0 };
        match lucerna_media::open_audio(&path, &route, level) {
            Ok(player) => {
                self.last_error = None;
                self.now = Some(Playing {
                    player,
                    since: Instant::now(),
                    fade_in,
                });
            }
            Err(error) => self.last_error = Some(tf("{}: {error}", &[&song_name(&path), &error])),
        }
        cx.notify();
    }

    fn move_on(&mut self, cx: &mut Context<Self>) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        if running.list.advance().is_some() {
            self.start_current(cx);
        } else {
            if let Some(id) = running.id {
                self.ended.push(id);
            } else if let Some(path) = running.list.current() {
                self.ended_files.push(path.to_string());
            }
            self.running = None;
            self.let_go(Duration::ZERO);
            cx.notify();
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        self.leaving.retain(|l| {
            let done = l.since.elapsed() >= l.fade;
            if !done {
                let gone = l.since.elapsed().as_secs_f64() / l.fade.as_secs_f64();
                l.player.set_fade(1.0 - gone);
            }
            !done
        });
        if !self.pads.is_empty() {
            self.pads.retain(|(_, player)| match player.state() {
                PlayerState::Failed(error) => {
                    self.last_error = Some(error);
                    false
                }
                state => state != PlayerState::Ended,
            });
            // The buttons show how far they are.
            cx.notify();
        }
        let Some(now) = &self.now else {
            return;
        };
        if !now.fade_in.is_zero() {
            let level = now.since.elapsed().as_secs_f64() / now.fade_in.as_secs_f64();
            now.player.set_fade(level.min(1.0));
        }
        let (fade, more) = self.running.as_ref().map_or((Duration::ZERO, false), |r| {
            (r.fade, r.list.repeats() || r.list.upcoming().is_some())
        });
        let ending = match (now.player.position(), now.player.duration()) {
            // Fade into the next song while this one still plays.
            (Some(at), Some(length)) if more && !fade.is_zero() && length > fade * 2 => {
                at + fade >= length
            }
            _ => false,
        };
        match now.player.state() {
            PlayerState::Ended => self.move_on(cx),
            PlayerState::Failed(error) => {
                let failed_at_once = self.running.as_ref().is_some_and(|r| r.list.len() == 1);
                self.last_error = Some(error);
                if failed_at_once {
                    self.running = None;
                    self.now = None;
                    cx.notify();
                } else if now.since.elapsed() > Duration::from_secs(1) {
                    // Skip a broken file, at most one a second.
                    self.move_on(cx);
                }
            }
            _ if ending => self.move_on(cx),
            _ => {}
        }
    }
}

/// A song's file name without the extension.
pub fn song_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .map_or_else(|| path.to_string(), |s| s.to_string_lossy().into_owned())
}

/// Whether `path` names a sound file.
pub fn is_audio(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [
        ".mp3", ".wav", ".flac", ".ogg", ".opus", ".m4a", ".aac", ".aif", ".aiff", ".wma",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

/// Whether a playlist is music: it goes to the music layer, not the
/// background.
pub fn is_music(playlist: &PlaylistSetting) -> bool {
    !playlist.items.is_empty()
        && playlist
            .items
            .iter()
            .all(|i| is_audio(&i.path.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use lucerna_storage::settings::PlaylistItem;

    use super::*;

    #[test]
    fn a_playlist_of_songs_is_music() {
        let item = |p: &str| PlaylistItem {
            path: p.into(),
            seconds: None,
        };
        let mut list = PlaylistSetting {
            items: vec![item("/m/a.MP3"), item("/m/b.wav")],
            ..PlaylistSetting::default()
        };
        assert!(is_music(&list));
        list.items.push(item("/m/loop.mp4"));
        assert!(!is_music(&list));
        assert_eq!(song_name("/m/Holy Night.mp3"), "Holy Night");
    }
}
