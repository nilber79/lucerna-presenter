//! The bottom of Present: what plays on the background and the music
//! layers, with the controls each needs.

use crate::language::{t, tf};
use std::time::Duration;

use gpui::{Context, Div, ElementId, FontWeight, ObjectFit, div, img, prelude::*, px};

use crate::{
    icons::icon,
    media::{BackgroundStatus, is_image},
    music::{MusicStatus, song_name},
    operator::OperatorWindow,
    present::tooltip_view,
    scrollbar::Scrolls,
    theme,
    ui::{Popover, detail, icon_button, push_button},
};

/// "1:05".
pub(crate) fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The icon for a file by what it is.
pub(crate) fn file_icon(path: &str) -> &'static str {
    if crate::music::is_audio(path) {
        "music"
    } else if is_image(path) {
        "image"
    } else if path.starts_with(lucerna_media::CAMERA) {
        "camera"
    } else if path.starts_with(crate::media::SCREEN) {
        "monitor"
    } else if lucerna_media::is_lyric_video(path) {
        "square-play"
    } else if path.contains("://") || path.starts_with("data:") {
        "globe"
    } else {
        "video"
    }
}

/// A web address, or a file's name without its folder and extension.
pub(crate) fn media_name(path: &str) -> String {
    if path.starts_with("data:") {
        t("Built-in web page").into()
    } else if let Some(name) = path.strip_prefix(lucerna_media::CAMERA) {
        name.to_string()
    } else if let Some(screen) = path.strip_prefix(crate::media::SCREEN) {
        let name = screen.split_once('#').map_or(t("Screen"), |(_, name)| name);
        tf("What is on {name}", &[&name])
    } else if path.contains("://") {
        crate::web_pages::name(path)
    } else {
        song_name(path)
    }
}

impl OperatorWindow {
    /// The background and the music, side by side.
    pub(crate) fn background_bar(&self, cx: &mut Context<Self>) -> Div {
        let background = self.media.read(cx).background_status(cx);
        let music = self.music.read(cx).status();
        let quiet = background.is_none() && music.is_none();
        div()
            .flex()
            .items_center()
            .gap_4()
            .min_w_0()
            .children(background.map(|status| self.background_controls(status, cx)))
            .children(music.map(|status| self.music_controls(status, cx)))
            .child(
                push_button(
                    "play-playlist",
                    Some("list-video"),
                    if quiet { t("Play a playlist") } else { "" },
                    false,
                )
                .tooltip(|_, cx| {
                    tooltip_view(t("Play a playlist of videos, pictures or music").into(), cx)
                })
                .on_click(
                    cx.listener(|this, _, _, cx| this.toggle_popover(Popover::Playlists, cx)),
                ),
            )
    }

    fn background_controls(&self, status: BackgroundStatus, cx: &mut Context<Self>) -> Div {
        const WIDTH: f32 = 64.0;
        let path = std::path::PathBuf::from(&status.path);
        let web = file_icon(&status.path) == "globe";
        let live = lucerna_core::is_live(&status.path)
            .then(|| self.media.update(cx, |m, _| m.frame()))
            .flatten();
        let still = if live.is_some() || web {
            None
        } else {
            self.media_library
                .update(cx, |l, cx| l.still_image(&path, cx))
        };
        let thumb = div()
            .w(px(WIDTH))
            .h(px(WIDTH * 9.0 / 16.0))
            .flex_none()
            .rounded_sm()
            .overflow_hidden()
            .bg(theme::output_black())
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match still {
                _ if live.is_some() => d.children(live.map(|frame| {
                    gpui::surface(frame)
                        .w(px(WIDTH))
                        .h(px(WIDTH * 9.0 / 16.0))
                        .object_fit(ObjectFit::Cover)
                })),
                Some(image) => d.child(
                    img(image)
                        .w(px(WIDTH))
                        .h(px(WIDTH * 9.0 / 16.0))
                        .object_fit(ObjectFit::Cover),
                ),
                None => d.child(icon(file_icon(&status.path), 16.0, theme::mist())),
            });
        let under = match &status.playlist {
            Some(p) => tf("{}, {} of {}", &[&p.name, &p.position, &p.count]),
            None => match (status.at, status.length) {
                (Some(at), Some(length)) => tf("{} of {}", &[&clock(at), &clock(length)]),
                _ if status.sign_in => t("Not signed in").into(),
                _ => t("Background").into(),
            },
        };
        let lyric = lucerna_media::is_lyric_video(&status.path);
        let linked = lucerna_media::player(&status.path).map(|(what, _)| what);
        let moves = status.length.is_some();
        let list = status.playlist.clone();
        let repeat = list.as_ref().map_or(status.looping, |p| p.repeat);
        let mut buttons = div().flex().items_center();
        if status.sign_in {
            buttons = buttons.child(
                crate::ui::push_button("bg-sign-in", None, t("Sign in"), true).on_click(
                    cx.listener(|this, _, window, cx| this.sign_in_to_songselect(window, cx)),
                ),
            );
        }
        if list.is_some() {
            buttons = buttons.child(
                icon_button(
                    "bg-back",
                    "skip-back",
                    t("The one before in the playlist"),
                    false,
                    true,
                )
                .on_click(
                    cx.listener(|this, _, _, cx| this.media.update(cx, |m, cx| m.back_loop(cx))),
                ),
            );
        }
        if linked == Some(lucerna_media::Linked::Pages) {
            for (id, picture, tip, forward) in [
                ("bg-page-back", "chevron-left", t("The page before"), false),
                ("bg-page-on", "chevron-right", t("The next page"), true),
            ] {
                buttons = buttons.child(icon_button(id, picture, tip, false, true).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.media.read(cx).turn_page(forward);
                    }),
                ));
            }
        }
        if moves || linked == Some(lucerna_media::Linked::Video) {
            buttons = buttons.child(
                icon_button(
                    "bg-pause",
                    if status.paused { "play" } else { "pause" },
                    if status.paused { t("Play") } else { t("Pause") },
                    status.paused,
                    true,
                )
                .on_click(
                    cx.listener(|this, _, _, cx| this.media.update(cx, |m, cx| m.toggle_pause(cx))),
                ),
            );
        }
        if list.is_some() {
            buttons = buttons.child(
                icon_button(
                    "bg-next",
                    "skip-forward",
                    t("The next one in the playlist"),
                    false,
                    true,
                )
                .on_click(
                    cx.listener(|this, _, _, cx| this.media.update(cx, |m, cx| m.skip_loop(cx))),
                ),
            );
        }
        // The player page has no looping of its own.
        if moves && !lyric {
            buttons = buttons.child(
                icon_button(
                    "bg-repeat",
                    "repeat",
                    match (list.is_some(), repeat) {
                        (true, true) => t("Loop is on: starts over after the last one"),
                        (true, false) => t("Loop is off: stops after the last one"),
                        (false, true) => t("Loop is on: the video starts over"),
                        (false, false) => t("Loop is off: the video plays once"),
                    },
                    repeat,
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let settings = this.settings.clone();
                    this.media
                        .update(cx, |m, cx| m.set_modes(None, Some(!repeat), &settings, cx))
                })),
            );
        }
        if let Some(shuffle) = list.as_ref().map(|p| p.shuffle) {
            buttons = buttons.child(
                icon_button(
                    "bg-shuffle",
                    "shuffle",
                    if shuffle {
                        t("Shuffle is on")
                    } else {
                        t("Shuffle is off")
                    },
                    shuffle,
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let settings = this.settings.clone();
                    this.media
                        .update(cx, |m, cx| m.set_modes(Some(!shuffle), None, &settings, cx))
                })),
            );
        }
        let video = moves && list.is_none() && !lyric;
        let place = match (status.at, status.length) {
            (Some(at), Some(length)) if !length.is_zero() => {
                Some((at.as_secs_f64() / length.as_secs_f64()).clamp(0.0, 1.0))
            }
            _ => None,
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(thumb)
            .child(names(&media_name(&status.path), &under))
            .child(buttons)
            .children(place.filter(|_| video).map(|place| {
                seek_line("bg-seek", place)
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if let Some(place) = this.seek_place("bg-seek", e.position.x) {
                                this.media.update(cx, |m, cx| m.seek(place, cx));
                            }
                        }),
                    )
                    .child(self.seek_bounds("bg-seek"))
            }))
    }

    fn music_controls(&self, status: MusicStatus, cx: &mut Context<Self>) -> Div {
        let list = status.count > 1;
        let under = if list {
            tf(
                "{}, {} of {}",
                &[&status.name, &status.position, &status.count],
            )
        } else {
            tf("{} of {}", &[&clock(status.at), &clock(status.length)])
        };
        let (paused, repeat, shuffle) = (status.paused, status.repeat, status.shuffle);
        let mut buttons = div().flex().items_center();
        if list {
            buttons = buttons.child(
                icon_button(
                    "music-back",
                    "skip-back",
                    t("Back to the start of the song, or the song before"),
                    false,
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| this.music.update(cx, |m, cx| m.back(cx)))),
            );
        }
        buttons = buttons.child(
            icon_button(
                "music-pause",
                if paused { "play" } else { "pause" },
                if paused { t("Play") } else { t("Pause") },
                paused,
                true,
            )
            .on_click(
                cx.listener(|this, _, _, cx| this.music.update(cx, |m, cx| m.toggle_pause(cx))),
            ),
        );
        if list {
            buttons = buttons
                .child(
                    icon_button("music-next", "skip-forward", t("Next song"), false, true)
                        .on_click(
                            cx.listener(|this, _, _, cx| this.music.update(cx, |m, cx| m.next(cx))),
                        ),
                )
                .child(
                    icon_button(
                        "music-repeat",
                        "repeat",
                        if repeat {
                            t("Loop is on: starts over after the last song")
                        } else {
                            t("Loop is off: stops after the last song")
                        },
                        repeat,
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.music
                            .update(cx, |m, cx| m.set_modes(None, Some(!repeat), cx))
                    })),
                )
                .child(
                    icon_button(
                        "music-shuffle",
                        "shuffle",
                        if shuffle {
                            t("Shuffle is on")
                        } else {
                            t("Shuffle is off")
                        },
                        shuffle,
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.music
                            .update(cx, |m, cx| m.set_modes(Some(!shuffle), None, cx))
                    })),
                );
        }
        buttons = buttons.child(
            icon_button(
                "music-stop",
                "square",
                t("Fade out and stop the music"),
                false,
                true,
            )
            .on_click(cx.listener(|this, _, _, cx| this.music.update(cx, |m, cx| m.stop(cx)))),
        );
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(icon("music", 18.0, theme::warm_gold()))
            .child(names(&status.song, &under))
            .child(buttons)
            .children((!status.length.is_zero()).then(|| {
                let place = status.at.as_secs_f64() / status.length.as_secs_f64();
                seek_line("music-seek", place.clamp(0.0, 1.0))
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if let Some(place) = this.seek_place("music-seek", e.position.x) {
                                this.music.update(cx, |m, cx| m.seek(place, cx));
                            }
                        }),
                    )
                    .child(self.seek_bounds("music-seek"))
            }))
    }

    /// Where on a seek line `x` is, from 0 to 1.
    fn seek_place(&self, id: &'static str, x: gpui::Pixels) -> Option<f64> {
        let bounds = *self.seek_lines.borrow().get(id)?;
        let place = f32::from(x - bounds.origin.x) / f32::from(bounds.size.width).max(1.0);
        Some(f64::from(place.clamp(0.0, 1.0)))
    }

    /// Notes where a seek line is drawn, for [`Self::seek_place`].
    pub(crate) fn seek_bounds(&self, id: &'static str) -> impl IntoElement + use<> {
        let lines = self.seek_lines.clone();
        gpui::canvas(
            move |bounds, _, _| {
                lines.borrow_mut().insert(id, bounds);
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The playlists to play, from the button at the bottom of Present.
    pub(crate) fn playlists_popover(&self, cx: &mut Context<Self>) -> Div {
        let playlists = self.settings.read(cx).get().playlists.clone();
        let mut list = div()
            .id("play-lists")
            .flex()
            .flex_col()
            .max_h(px(360.0))
            .scrolls_over("play-lists");
        if playlists.is_empty() {
            list = list.child(
                detail(t("No playlists yet. Make one in Library, under Playlists."))
                    .px_3()
                    .py_2(),
            );
        }
        for playlist in playlists {
            let id = playlist.id;
            let music = crate::music::is_music(&playlist);
            list = list.child(
                crate::ui::menu_row(
                    format!("play-list-{id}"),
                    if music { "music" } else { "list-video" },
                    playlist.name.clone(),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ui.popover = None;
                    this.play_playlist(id, cx);
                }))
                .child(detail(format!("{}", playlist.items.len()))),
            );
        }
        crate::ui::float()
            .bottom(px(64.0))
            .left(px(12.0))
            .w(px(300.0))
            .p_2()
            .child(list)
            .child(div().h(px(1.0)).my_1().bg(theme::line_strong()))
            .child(
                crate::ui::menu_row("play-list-edit", "pencil", t("Edit playlists")).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.go_to(crate::library_screen::Section::Playlists, cx)
                    }),
                ),
            )
    }

    /// Plays a playlist, saying why if it can't.
    pub(crate) fn play_playlist(&mut self, id: u32, cx: &mut Context<Self>) {
        let problem =
            crate::sequences::play_playlist(id, &self.media, &self.music, &self.settings, cx);
        if let Some(problem) = problem {
            self.document.update(cx, |d, cx| d.tell(problem, cx));
        }
        cx.notify();
    }
}

fn names(name: &str, under: &str) -> Div {
    div()
        .w(px(150.0))
        .min_w(px(60.0))
        .child(
            div()
                .truncate()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .child(name.to_string()),
        )
        .child(detail(under.to_string()).truncate())
}

/// A line that shows how far a video is; a click jumps there.
fn seek_line(id: &'static str, place: f64) -> gpui::Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .relative()
        .w(px(120.0))
        .h(px(20.0))
        .flex_none()
        .flex()
        .items_center()
        .cursor_pointer()
        .tooltip(|_, cx| tooltip_view(t("Click to jump there").into(), cx))
        .child(
            div()
                .w_full()
                .h(px(4.0))
                .rounded_full()
                .bg(theme::line_strong())
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(place as f32))
                        .rounded_full()
                        .bg(theme::warm_gold()),
                ),
        )
}
