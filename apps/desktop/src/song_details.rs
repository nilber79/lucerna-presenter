//! What is known about a song: what its file says, what the operator
//! wrote instead, and details of their own, such as a website that has to
//! be named. Every detail is a variable for slides and overlays.

use crate::language::{t, tf};
use std::path::{Path, PathBuf};

use gpui::{AppContext as _, Context, Div, div, prelude::*, px};
use lucerna_media::SoundTags;
use lucerna_storage::settings::{Settings, SongInfo};

use crate::{
    operator::OperatorWindow,
    theme,
    ui::{Field, icon_button},
};

/// The details every song has, which its file may say.
const USUAL: [&str; 3] = ["Title", "Artist", "Album"];

/// The song whose details are open in a playlist, and what its file says.
#[derive(Default)]
pub(crate) struct OpenSong {
    /// The playlist and the song's place in it.
    at: Option<(u32, usize)>,
    /// The song picked in the Library's media, when it is that.
    file: Option<PathBuf>,
    /// What its file says, once read.
    tags: SoundTags,
}

/// The variable that shows a detail, such as "Music website".
pub(crate) fn variable(detail: &str) -> String {
    let mut letters = detail.chars();
    let first = letters.next().map(|c| c.to_lowercase().to_string());
    let rest = letters.as_str();
    // "ISRC" stays as it is.
    if rest.chars().next().is_some_and(char::is_uppercase) {
        format!("Music {detail}")
    } else {
        format!("Music {}{rest}", first.unwrap_or_default())
    }
}

/// The names of all details, the operator's own last.
pub(crate) fn names(settings: &Settings) -> Vec<String> {
    let own = settings.song_fields.iter().cloned();
    USUAL.into_iter().map(str::to_string).chain(own).collect()
}

/// What the operator wrote for a detail of the song at `path`.
pub(crate) fn written<'a>(settings: &'a Settings, path: &Path, name: &str) -> Option<&'a str> {
    let info = settings.songs.iter().find(|s| s.path == path)?;
    info.details.get(name).map(String::as_str)
}

/// What the file says for a detail.
fn in_file<'a>(tags: &'a SoundTags, name: &str) -> Option<&'a str> {
    match name {
        "Title" => tags.title.as_deref(),
        "Artist" => tags.artist.as_deref(),
        "Album" => tags.album.as_deref(),
        _ => None,
    }
}

/// Every detail of the song at `path` with its value.
pub(crate) fn of(settings: &Settings, path: &Path, tags: &SoundTags) -> Vec<(String, String)> {
    names(settings)
        .into_iter()
        .map(|name| {
            let value = written(settings, path, &name)
                .or_else(|| in_file(tags, &name))
                .map(str::to_string)
                .unwrap_or_else(|| match name.as_str() {
                    "Title" => crate::music::song_name(&path.to_string_lossy()),
                    _ => String::new(),
                });
            (name, value)
        })
        .collect()
}

/// Writes a detail for the song at `path`; nothing goes back to the file's.
fn write(settings: &mut Settings, path: &Path, name: &str, value: &str) {
    let at = settings.songs.iter().position(|s| s.path == path);
    let at = at.unwrap_or_else(|| {
        settings.songs.push(SongInfo {
            path: path.to_path_buf(),
            ..SongInfo::default()
        });
        settings.songs.len() - 1
    });
    let details = &mut settings.songs[at].details;
    if value.is_empty() {
        details.remove(name);
    } else {
        details.insert(name.to_string(), value.to_string());
    }
    if details.is_empty() {
        settings.songs.remove(at);
    }
}

impl OperatorWindow {
    /// Whether the details of this song in this playlist are open.
    pub(crate) fn song_open(&self, playlist: u32, index: usize) -> bool {
        self.ui.song.at == Some((playlist, index))
    }

    /// Opens or closes the details of a song in a playlist.
    pub(crate) fn pick_song(&mut self, playlist: u32, index: usize, cx: &mut Context<Self>) {
        let at = Some((playlist, index));
        if self.ui.song.at == at {
            return;
        }
        self.ui.song = OpenSong::default();
        cx.notify();
        let Some(path) = self.song_path(playlist, index, cx) else {
            return;
        };
        self.ui.song.at = at;
        self.read_song(path, cx);
    }

    /// Opens the details of a file picked in the Library's media.
    pub(crate) fn pick_song_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.ui.song.file.as_deref() == Some(path) {
            return;
        }
        self.ui.song = OpenSong {
            file: Some(path.to_path_buf()),
            ..OpenSong::default()
        };
        self.read_song(path.to_path_buf(), cx);
        cx.notify();
    }

    /// Reads what the open song's file says about it.
    fn read_song(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let file = path.to_string_lossy().into_owned();
        if !crate::music::is_audio(&file) {
            return;
        }
        let open = (self.ui.song.at, self.ui.song.file.clone());
        let read = cx.background_spawn(async move { lucerna_media::sound_tags(&file) });
        cx.spawn(async move |this, cx| {
            let tags = read.await;
            this.update(cx, |this, cx| {
                if (this.ui.song.at, this.ui.song.file.clone()) == open {
                    this.ui.song.tags = tags;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn song_path(&self, playlist: u32, index: usize, cx: &Context<Self>) -> Option<PathBuf> {
        let lists = &self.settings.read(cx).get().playlists;
        let list = lists.iter().find(|p| p.id == playlist)?;
        Some(list.items.get(index)?.path.clone())
    }

    /// The details of the song that is open, to change.
    pub(crate) fn song_details(&self, path: &Path, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get().clone();
        let mut list = div().flex().flex_col().gap_1();
        for (name, value) in of(&settings, path, &self.ui.song.tags) {
            let own = !USUAL.contains(&name.as_str());
            let tip = tf("In any text box, {{{}}} shows this", &[&variable(&name)]);
            let gone = name.clone();
            let shared = name.clone();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(32.0))
                    .child(
                        div()
                            .id(gpui::ElementId::Name(format!("song-name-{name}").into()))
                            .tooltip(move |_, cx| crate::present::tooltip_view(tip.clone(), cx))
                            .w(px(74.0))
                            .flex_none()
                            .text_size(px(13.0))
                            .truncate()
                            .text_color(theme::mist())
                            .child(name.clone()),
                    )
                    .child(div().flex_1().min_w_0().flex().child(self.field(
                        Field::SongInfo(path.to_path_buf(), name.clone()),
                        &value,
                        t("Empty"),
                        cx,
                    )))
                    // No two songs have the same title, and only a playlist
                    // has other songs to give it to.
                    .child(if name == "Title" || self.ui.song.at.is_none() {
                        div().w(px(26.0)).flex_none().into_any_element()
                    } else {
                        icon_button(
                            format!("song-all-{name}"),
                            "copy",
                            t("Use this for every song in the playlist"),
                            false,
                            !value.is_empty(),
                        )
                        .size(px(26.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !value.is_empty() {
                                this.share_detail(&shared, &value, cx);
                            }
                        }))
                        .into_any_element()
                    })
                    .child(if own {
                        self.delete_button(
                            format!("song-field-{name}"),
                            t("Delete this detail from every song"),
                            cx,
                            move |this, cx| this.delete_detail(&gone, cx),
                        )
                        .into_any_element()
                    } else {
                        div().w(px(26.0)).flex_none().into_any_element()
                    }),
            );
        }
        list.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .pt_1()
                .child(div().flex().child(self.field(
                    Field::NewSongDetail,
                    "",
                    t("Add a detail\u{2026}"),
                    cx,
                )))
                .child(crate::present::info(
                    "song-details-info",
                    t("Title, artist and album come from the song\u{2019}s file; what you type here \
                     is used instead, and the file stays as it is. Add details of your own, such \
                     as Website. Type a name in braces in any text box to show it, or pick it \
                     under Insert while designing."),
                )),
        )
    }

    /// Gives every song in the playlist the same detail.
    fn share_detail(&mut self, name: &str, value: &str, cx: &mut Context<Self>) {
        let Some((playlist, _)) = self.ui.song.at else {
            return;
        };
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    let list = s.playlists.iter().find(|p| p.id == playlist);
                    let paths: Vec<_> = list
                        .into_iter()
                        .flat_map(|p| p.items.iter().map(|i| i.path.clone()))
                        .collect();
                    for path in paths {
                        write(s, &path, name, value);
                    }
                },
                cx,
            )
        });
        let said = tf(
            "Every song in the playlist has this {}",
            &[&name.to_lowercase()],
        );
        self.document.update(cx, |d, cx| d.tell(said, cx));
        cx.notify();
    }

    fn delete_detail(&mut self, name: &str, cx: &mut Context<Self>) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    s.song_fields.retain(|f| f != name);
                    for song in &mut s.songs {
                        song.details.remove(name);
                    }
                    s.songs.retain(|s| !s.details.is_empty());
                },
                cx,
            )
        });
        cx.notify();
    }

    /// Keeps what was typed for a detail of a song.
    pub(crate) fn song_detail_typed(
        &mut self,
        path: &Path,
        name: &str,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        // What the file says itself need not be kept.
        let value = match in_file(&self.ui.song.tags, name) {
            Some(same) if same == value => "",
            _ => value,
        };
        self.settings
            .update(cx, |s, cx| s.update(|s| write(s, path, name, value), cx));
        cx.notify();
    }

    /// Adds a detail for all songs.
    pub(crate) fn add_song_detail(&mut self, name: &str, cx: &mut Context<Self>) {
        let name: String = name.chars().filter(|c| !"{}".contains(*c)).collect();
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let taken = crate::variables::own(self.settings.read(cx).get())
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(&variable(&name)));
        if taken {
            let said = tf("There is a detail called {name} already", &[&name]);
            self.document.update(cx, |d, cx| d.tell(said, cx));
            return;
        }
        self.settings
            .update(cx, |s, cx| s.update(|s| s.song_fields.push(name), cx));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_written_goes_before_what_the_file_says() {
        let mut settings = Settings {
            song_fields: vec!["Website".into()],
            ..Settings::default()
        };
        let path = Path::new("/music/still.mp3");
        let tags = SoundTags {
            title: Some("Still".into()),
            artist: Some("Someone".into()),
            album: None,
        };
        write(&mut settings, path, "Artist", "Someone Else");
        write(&mut settings, path, "Website", "example.org");
        let all: Vec<String> = of(&settings, path, &tags)
            .into_iter()
            .map(|(name, value)| format!("{}={value}", variable(&name)))
            .collect();
        assert_eq!(
            all,
            [
                "Music title=Still",
                "Music artist=Someone Else",
                "Music album=",
                "Music website=example.org"
            ]
        );
        write(&mut settings, path, "Artist", "");
        write(&mut settings, path, "Website", "");
        assert!(settings.songs.is_empty(), "nothing left to keep");
        assert_eq!(variable("ISRC"), "Music ISRC");
    }
}
