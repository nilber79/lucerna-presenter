//! The Library's timers, messages, variables and playlists: a row for each,
//! with everything about it changed in place.

use crate::language::{t, tf};
use gpui::{Context, Div, ElementId, FontWeight, Stateful, div, prelude::*, px};
use lucerna_core::TimerKind;
use lucerna_storage::settings::{PlaylistItem, PlaylistSetting};

use crate::{
    arrange::Arranged,
    background_bar::{file_icon, media_name},
    icons::icon,
    library_screen::{labeled, page, pick_side, side},
    media_library::MediaDrag,
    operator::OperatorWindow,
    run_list::Ghost,
    scrollbar::Scrolls,
    theme,
    timers::time_of_day,
    ui::{
        CommandPart, Field, TvPart, choice, detail, heading, icon_button, pill, push_button, switch,
    },
};

/// A playlist item being dragged to a new place.
#[derive(Debug, Clone, Copy)]
pub struct PlaylistDrag {
    from: usize,
}

/// A section that is one list.
pub(crate) fn listing(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .size_full()
        .flex()
        .flex_col()
        .gap_3()
        .p_5()
        .scrolls(id)
}

/// One row of a list.
pub(crate) fn row() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_4()
        .px_3()
        .min_h(px(52.0))
        .border_b_1()
        .border_color(theme::line())
}

pub(crate) fn name_cell(width: f32) -> Div {
    div()
        .w(px(width))
        .flex_none()
        .flex()
        .font_weight(FontWeight::MEDIUM)
}

/// "5:00" as seconds; "5" is five minutes, "1:30:00" an hour and a half.
pub(crate) fn parse_length(text: &str) -> Option<u32> {
    let parts: Vec<u32> = text
        .trim()
        .split(':')
        .map(|p| p.trim().parse().ok())
        .collect::<Option<_>>()?;
    match parts.as_slice() {
        [minutes] => minutes.checked_mul(60),
        [minutes, seconds] => minutes.checked_mul(60)?.checked_add(*seconds),
        [hours, minutes, seconds] => hours
            .checked_mul(3600)?
            .checked_add(minutes.checked_mul(60)?)?
            .checked_add(*seconds),
        _ => None,
    }
    .filter(|s| *s > 0)
}

/// "0:12.5" or "12.5" as seconds.
pub(crate) fn parse_seconds(text: &str) -> Option<f64> {
    let mut total = 0.0;
    for part in text.trim().split(':') {
        let value: f64 = part.trim().parse().ok()?;
        if value.is_nan() || value < 0.0 {
            return None;
        }
        total = total * 60.0 + value;
    }
    Some(total)
}

/// "10:30", "10:30 pm" or "7pm" as seconds after midnight.
pub(crate) fn parse_time(text: &str) -> Option<u32> {
    let text = text
        .to_lowercase()
        .replace(|c: char| c == '.' || c.is_whitespace(), "");
    let (digits, half) = match text.strip_suffix("pm") {
        Some(rest) => (rest.trim(), Some(true)),
        None => match text.strip_suffix("am") {
            Some(rest) => (rest.trim(), Some(false)),
            None => (text.as_str(), None),
        },
    };
    let mut parts = digits.split(':').map(|p| p.trim().parse::<u32>().ok());
    let mut hours = parts.next()??;
    let minutes = parts.next().unwrap_or(Some(0))?;
    let seconds = parts.next().unwrap_or(Some(0))?;
    match half {
        Some(true) if hours < 12 => hours += 12,
        Some(false) if hours == 12 => hours = 0,
        _ => {}
    }
    (hours < 24 && minutes < 60 && seconds < 60).then_some(hours * 3600 + minutes * 60 + seconds)
}

/// A countdown's length as "5:00".
fn length_text(seconds: u32) -> String {
    lucerna_core::format_seconds(i64::from(seconds))
}

/// The first letter of a day's name, for a narrow button.
fn first_letter(day: &'static str) -> String {
    t(day)
        .chars()
        .take(1)
        .flat_map(char::to_uppercase)
        .collect()
}

impl OperatorWindow {
    pub(crate) fn timers_section(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let timers = self.timers.read(cx).list();
        let mut list = div().flex().flex_col();
        if timers.is_empty() {
            list = list.child(detail(t("No timers yet.")).p_3());
        }
        let narrow = self.section_room(cx) < 1000.0;
        // One has days, so every row leaves room for them.
        let any_until = timers.iter().any(|t| matches!(t.kind, TimerKind::Until(_)));
        for (index, timer) in timers.into_iter().enumerate() {
            let id = timer.id;
            let kind = match timer.kind {
                TimerKind::Countdown(_) => t("Count down"),
                TimerKind::Until(_) => t("To a time of day"),
                TimerKind::CountUp => t("Count up"),
            };
            let set = |kind: TimerKind| {
                move |this: &mut Self, _: &mut gpui::Window, cx: &mut Context<Self>| {
                    this.timers.update(cx, |t, cx| t.set_kind(id, kind, cx));
                }
            };
            let length = match timer.kind {
                TimerKind::Countdown(s) => Some((length_text(s), t("from"))),
                TimerKind::Until(s) => Some((time_of_day(s), t("until"))),
                TimerKind::CountUp => None,
            };
            let until = matches!(timer.kind, TimerKind::Until(_));
            let row = row()
                .child(
                    name_cell(if narrow {
                        96.0
                    } else if any_until {
                        150.0
                    } else {
                        200.0
                    })
                    .child(self.field(
                        Field::TimerName(id),
                        &timer.name,
                        t("Name"),
                        cx,
                    )),
                )
                .child(self.dropdown(
                    format!("timer-kind-{id}"),
                    kind,
                    if narrow { 140.0 } else { 160.0 },
                    vec![
                        choice(t("Count down"), set(TimerKind::Countdown(300))),
                        choice(t("To a time of day"), set(TimerKind::Until(10 * 3600))),
                        choice(t("Count up"), set(TimerKind::CountUp)),
                    ],
                    cx,
                ))
                .child(
                    div()
                        .w(px(if narrow { 96.0 } else { 110.0 }))
                        .flex()
                        .gap_2()
                        .children(length.map(|(text, word)| {
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(detail(word))
                                .child(self.field(Field::TimerLength(id), &text, "5:00", cx))
                        })),
                )
                .children((any_until && !narrow).then(|| {
                    div()
                        .w(px(200.0))
                        .flex_none()
                        .children(until.then(|| self.timer_days(id, timer.days, cx)))
                }))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(20.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if timer.overtime {
                            theme::alert()
                        } else if timer.running {
                            theme::soft_white()
                        } else {
                            theme::mist()
                        })
                        .child(timer.text.clone()),
                )
                .child(
                    div()
                        .w(px(72.0))
                        .flex_none()
                        .flex()
                        .justify_end()
                        .children(until.then(|| {
                            let on = !timer.off;
                            switch(
                                format!("lt-on-{id}"),
                                if on { t("On") } else { t("Off") },
                                on,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.timers.update(cx, |t, cx| t.toggle_run(id, cx))
                                },
                            ))
                        }))
                        .children((!until).then(|| {
                            icon_button(
                                format!("lt-run-{id}"),
                                if timer.running { "pause" } else { "play" },
                                if timer.running {
                                    t("Pause")
                                } else {
                                    t("Start")
                                },
                                timer.running,
                                true,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.timers.update(cx, |t, cx| t.toggle_run(id, cx))
                                },
                            ))
                        })),
                )
                .child(
                    crate::arrange::listed_button(format!("lt-listed-{id}"), timer.hidden)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.timers.update(cx, |t, cx| t.toggle_hidden(id, cx))
                        })),
                )
                .child(self.delete_button(
                    format!("lt-delete-{id}"),
                    t("Delete this timer"),
                    cx,
                    move |this, cx| this.timers.update(cx, |t, cx| t.remove(id, cx)),
                ));
            // In a small window the days have a line of their own.
            let row = if narrow && until {
                let days = self.timer_days(id, timer.days, cx);
                div()
                    .flex()
                    .flex_col()
                    .pb_2()
                    .border_b_1()
                    .border_color(theme::line())
                    .child(row.border_b_0())
                    .child(days.px_3())
            } else {
                row
            };
            list = list.child(self.arranged(Arranged::Timers, index, &timer.name, row, cx));
        }
        listing("timers-section")
            .child(
                page(
                    t("Timers"),
                    t(
                        "Stage screens show every running timer. In Present you start them and \
                     can put them on the audience\u{2019}s screens too. One that counts to a \
                     time of day only does so on the days that are lit, and stops an hour after.",
                    ),
                )
                .child(div().flex_1())
                .child(
                    push_button("timer-new", Some("plus"), t("New timer"), true).on_click(
                        cx.listener(|this, _, window, cx| {
                            let id = this.timers.update(cx, |t, cx| t.add(cx));
                            this.edit_field(Field::TimerName(id), t("New timer"), window, cx);
                        }),
                    ),
                ),
            )
            .child(list)
    }

    /// The days a countdown to a time of day counts on.
    fn timer_days(&self, id: u32, days: u8, cx: &mut Context<Self>) -> Div {
        let mut row = div().flex().flex_none().gap_1();
        for (day, name) in crate::actions_screen::DAYS.into_iter().enumerate() {
            let on = days & (1 << day) != 0;
            row = row.child(
                pill(format!("timer-day-{id}-{day}"), first_letter(name), on)
                    .px(px(7.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.timers
                            .update(cx, |t, cx| t.toggle_day(id, day as u8, cx))
                    })),
            );
        }
        row
    }

    pub(crate) fn variables_section(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut variables = self.live.read(cx).snapshot().variables.clone();
        let music = crate::variables::own(self.settings.read(cx).get());
        variables.retain(|name, _| !music.iter().any(|(own, _)| own == name));
        let mut list = div().flex().flex_col();
        if variables.is_empty() {
            list = list.child(
                detail(t(
                    "No variables yet. Make one called Speaker, type {Speaker} on a slide, and \
                     the slide shows its value.",
                ))
                .p_3(),
            );
        }
        for (name, value) in variables {
            let gone = name.clone();
            list = list.child(
                row()
                    .child(name_cell(200.0).child(self.field(
                        Field::VariableName(name.clone()),
                        &name,
                        t("Name"),
                        cx,
                    )))
                    .child(div().flex_1().min_w_0().flex().child(self.field(
                        Field::VariableValue(name.clone()),
                        &value,
                        t("Empty"),
                        cx,
                    )))
                    .child(detail(tf("Type {{{name}}} on a slide", &[&name])))
                    .child(self.delete_button(
                        format!("variable-delete-{name}"),
                        t("Delete this variable"),
                        cx,
                        move |this, cx| {
                            crate::variables::remove(&this.live, &this.settings, &gone, cx)
                        },
                    )),
            );
        }
        let now = self.live.read(cx).snapshot().variables.clone();
        let own = music.into_iter().fold(
            div()
                .flex()
                .flex_col()
                .pt_4()
                .child(crate::ui::heading(t("From the music that plays"))),
            |list, (name, about)| {
                let value = now.get(&name).cloned().unwrap_or_default();
                list.child(
                    row()
                        .child(name_cell(200.0).child(name.clone()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(if value.is_empty() {
                                    detail(about)
                                } else {
                                    div().child(value)
                                }),
                        )
                        .child(detail(tf("Type {{{name}}} on a slide", &[&name]))),
                )
            },
        );
        listing("variables-section")
            .child(
                page(
                    t("Variables"),
                    t(
                        "A name with a value. Every slide, message and stage screen that says \
                     {Name} shows the value, and changes when it does.",
                    ),
                )
                .child(div().flex_1())
                .child(
                    push_button("variable-new", Some("plus"), t("New variable"), true).on_click(
                        cx.listener(|this, _, window, cx| {
                            let taken = this.live.read(cx).snapshot().variables.clone();
                            let mut n = 1;
                            let mut name = t("New variable").to_string();
                            while taken.contains_key(&name) {
                                n += 1;
                                name = tf("New variable {n}", &[&n]);
                            }
                            crate::variables::set(&this.live, &this.settings, &name, "", cx);
                            this.edit_field(Field::VariableName(name.clone()), &name, window, cx);
                        }),
                    ),
                ),
            )
            .child(list)
            .child(own)
    }

    pub(crate) fn change_playlist(
        &mut self,
        id: u32,
        change: impl FnOnce(&mut PlaylistSetting),
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if let Some(p) = s.playlists.iter_mut().find(|p| p.id == id) {
                        change(p);
                    }
                },
                cx,
            )
        });
        cx.notify();
    }

    /// Makes a playlist of `files` and opens it.
    pub(crate) fn new_playlist(
        &mut self,
        name: String,
        files: Vec<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) -> u32 {
        let id = self.settings.update(cx, |s, _| s.fresh_id());
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    s.playlists.push(PlaylistSetting {
                        id,
                        name,
                        items: files.into_iter().map(playlist_item).collect(),
                        ..PlaylistSetting::default()
                    })
                },
                cx,
            )
        });
        self.ui.section = crate::library_screen::Section::Playlists;
        self.ui.picked_id = Some(id);
        cx.notify();
        id
    }

    /// Asks for files, or folders whose files, to add to a playlist.
    fn add_to_playlist(&mut self, id: u32, folder: bool, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: true,
            prompt: Some(t("Add to the playlist").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let files: Vec<_> = paths
                    .into_iter()
                    .flat_map(|p| {
                        if p.is_dir() {
                            crate::media_library::list_media(&p)
                        } else {
                            vec![p]
                        }
                    })
                    .collect();
                let _ = this.update(cx, |this, cx| {
                    this.change_playlist(
                        id,
                        |p| p.items.extend(files.into_iter().map(playlist_item)),
                        cx,
                    )
                });
            }
        })
        .detach();
    }

    pub(crate) fn playlists_section(&self, cx: &mut Context<Self>) -> Div {
        let playlists = self.settings.read(cx).get().playlists.clone();
        let picked = playlists
            .iter()
            .find(|p| Some(p.id) == self.ui.picked_id)
            .or(playlists.first())
            .cloned();
        let mut list = div()
            .id("playlist-list")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .px_4()
            .scrolls("playlist-list");
        for playlist in &playlists {
            let id = playlist.id;
            let on = picked.as_ref().is_some_and(|p| p.id == id);
            list = list.child(
                div()
                    .id(ElementId::Name(format!("playlist-{id}").into()))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::raised())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui.picked_id = Some(id);
                        cx.notify();
                    }))
                    .child(icon(
                        if crate::music::is_music(playlist) {
                            "music"
                        } else {
                            "list-video"
                        },
                        16.0,
                        theme::mist(),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(playlist.name.clone()),
                    )
                    .child(detail(playlist.items.len().to_string())),
            );
        }
        div()
            .size_full()
            .flex()
            .child(
                pick_side("playlist-from")
                    .child(
                        page(
                            t("Playlists"),
                            t(
                                "Music, videos and pictures from any folder, played one after \
                             another. A playlist of only music plays on the Music fader and goes \
                             on under the slides; any other plays on the background.",
                            ),
                        )
                        .px_4()
                        .child(div().flex_1())
                        .child(
                            icon_button("playlist-new", "plus", t("New playlist"), false, true)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.name_new_playlist(window, cx)
                                })),
                        ),
                    )
                    .child(self.pick_tabs(
                        ("list-video", t("Playlists")),
                        ("image", t("Media")),
                        cx,
                    ))
                    .child(if self.ui.from_parts {
                        self.media_picker(
                            t("Drag files onto the playlist, or double-click one to add it at the \
                             end."),
                            cx,
                        )
                    } else {
                        list
                    }),
            )
            .children(picked.clone().map(|p| self.playlist_editor(p, cx)))
            .children(picked.map(|p| self.playlist_side(p, cx)))
            .when(playlists.is_empty(), |d| {
                d.child(
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(detail(t("No playlists yet.")))
                        .child(
                            push_button("playlist-first", Some("plus"), t("New playlist"), true)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.name_new_playlist(window, cx)
                                })),
                        ),
                )
            })
    }

    /// Makes a playlist with its name ready to type, and the media beside
    /// it.
    fn name_new_playlist(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let id = self.new_playlist(t("New playlist").into(), Vec::new(), cx);
        self.ui.from_parts = true;
        self.edit_field(Field::PlaylistName(id), t("New playlist"), window, cx);
    }

    /// Adds a file at the end of the open playlist.
    pub(crate) fn add_to_open_playlist(
        &mut self,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let first = self.settings.read(cx).get().playlists.first().map(|p| p.id);
        if let Some(id) = self.ui.picked_id.or(first) {
            self.add_file_to_playlist(id, path, cx);
        }
    }

    pub(crate) fn add_file_to_playlist(
        &mut self,
        id: u32,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.change_playlist(id, |p| p.items.push(playlist_item(path)), cx);
    }

    /// The settings of a playlist, and of what is picked in it.
    fn playlist_side(&self, playlist: PlaylistSetting, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = playlist.id;
        let music = crate::music::is_music(&playlist);
        let (repeat, shuffle) = (playlist.repeat, playlist.shuffle);
        let open = playlist
            .items
            .iter()
            .enumerate()
            .find(|(n, _)| self.song_open(id, *n));
        let item = open.map(|(index, item)| {
            let path = item.path.to_string_lossy().into_owned();
            let seconds = item.seconds.unwrap_or(playlist.picture_seconds);
            div()
                .pt_4()
                .border_t_1()
                .border_color(theme::line())
                .flex()
                .flex_col()
                .gap_3()
                .child(heading(media_name(&path)).truncate())
                .children(
                    (!crate::media::is_image(&path) && !crate::music::is_audio(&path))
                        .then(|| detail(t("Plays to its end, then the next one starts."))),
                )
                .children(crate::media::is_image(&path).then(|| {
                    labeled(
                        t("Shown for"),
                        div()
                            .flex()
                            .when(item.seconds.is_none(), |d| d.text_color(theme::mist()))
                            .flex_1()
                            .child(self.boxed_field(
                                Field::PlaylistItemSeconds(id, index),
                                &tf("{seconds} s", &[&seconds]),
                                "8 s",
                                cx,
                            )),
                    )
                }))
                .children(crate::music::is_audio(&path).then(|| self.song_details(&item.path, cx)))
        });
        side("playlist-side", 310.0)
            .child(heading(t("This playlist")))
            .child(switch("pl-repeat", t("Loop"), repeat).on_click(
                cx.listener(move |this, _, _, cx| this.playlist_modes(id, None, Some(!repeat), cx)),
            ))
            .child(switch("pl-shuffle", t("Shuffle"), shuffle).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.playlist_modes(id, Some(!shuffle), None, cx)
                }),
            ))
            .children((!music).then(|| {
                labeled(
                    t("Each picture"),
                    self.stepper(
                        "pl-seconds",
                        (playlist.picture_seconds as f32, 1.0),
                        format!("{} s", playlist.picture_seconds),
                        cx,
                        move |this, to, cx| {
                            this.change_playlist(
                                id,
                                |p| p.picture_seconds = to.round().clamp(1.0, 3600.0) as u32,
                                cx,
                            )
                        },
                    ),
                )
            }))
            .children(music.then(|| {
                labeled(
                    t("Crossfade"),
                    self.stepper(
                        "pl-fade",
                        (playlist.fade_seconds as f32, 1.0),
                        if playlist.fade_seconds == 0 {
                            t("Off").to_string()
                        } else {
                            format!("{} s", playlist.fade_seconds)
                        },
                        cx,
                        move |this, to, cx| {
                            this.change_playlist(
                                id,
                                |p| p.fade_seconds = to.round().clamp(0.0, 20.0) as u32,
                                cx,
                            )
                        },
                    ),
                )
            }))
            .children(item)
    }

    fn playlist_editor(&self, playlist: PlaylistSetting, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = playlist.id;
        let music = crate::music::is_music(&playlist);
        let now = self
            .media
            .read(cx)
            .background_status(cx)
            .filter(|s| s.playlist.as_ref().is_some_and(|p| p.id == Some(id)))
            .map(|s| s.path);
        let song = self
            .music
            .read(cx)
            .status()
            .filter(|s| s.playlist == Some(id))
            .map(|s| s.song);
        let playing = now.is_some() || song.is_some();
        let mut items = div().flex().flex_col();
        for (index, item) in playlist.items.iter().enumerate() {
            let path = item.path.to_string_lossy().into_owned();
            let name = media_name(&path);
            let is_now = now.as_ref() == Some(&path) || song.as_ref() == Some(&name);
            let image = crate::media::is_image(&path);
            let ghost = name.clone();
            let on = self.song_open(id, index);
            let seconds = item
                .seconds
                .map(|s| format!("{s} s"))
                .unwrap_or_else(|| format!("{} s", playlist.picture_seconds));
            let missing = !path.contains("://") && !item.path.exists();
            items = items.child(
                div()
                    .id(ElementId::Name(format!("pl-item-{index}").into()))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .h(px(40.0))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .border_b_1()
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::raised())))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_song(id, index, cx)))
                    .on_drag(PlaylistDrag { from: index }, move |_, _, _, cx| {
                        let label = ghost.clone();
                        cx.new(|_| Ghost(label))
                    })
                    .drag_over::<PlaylistDrag>(|s, _, _, _| s.border_color(theme::preview_blue()))
                    .drag_over::<MediaDrag>(|s, _, _, _| s.border_color(theme::preview_blue()))
                    .on_drop(cx.listener(move |this, drag: &PlaylistDrag, _, cx| {
                        let from = drag.from;
                        this.change_playlist(
                            id,
                            |p| {
                                if from < p.items.len() && index < p.items.len() {
                                    let item = p.items.remove(from);
                                    p.items.insert(index, item);
                                }
                            },
                            cx,
                        )
                    }))
                    .on_drop(cx.listener(move |this, drag: &MediaDrag, _, cx| {
                        cx.stop_propagation();
                        let item = playlist_item(drag.path.clone());
                        this.change_playlist(
                            id,
                            |p| p.items.insert((index + 1).min(p.items.len()), item),
                            cx,
                        )
                    }))
                    .child(
                        div()
                            .cursor_grab()
                            .child(icon("grip-vertical", 14.0, theme::slate())),
                    )
                    .child(
                        div()
                            .w(px(24.0))
                            .text_size(px(12.0))
                            .text_color(theme::mist())
                            .child(format!("{}", index + 1)),
                    )
                    .child(icon(
                        file_icon(&path),
                        16.0,
                        if is_now {
                            theme::warm_gold()
                        } else {
                            theme::mist()
                        },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when(is_now, |d| {
                                d.text_color(theme::warm_gold())
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .child(name),
                    )
                    .children(missing.then(|| {
                        div()
                            .text_size(px(12.0))
                            .text_color(theme::alert())
                            .child(t("File is missing"))
                    }))
                    .children(image.then(|| detail(seconds)))
                    .children((!music).then(|| {
                        icon_button(
                            format!("pl-play-{index}"),
                            "play",
                            t("Play from here"),
                            false,
                            true,
                        )
                        .size(px(28.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let list = this
                                .settings
                                .read(cx)
                                .get()
                                .playlists
                                .iter()
                                .find(|p| p.id == id)
                                .cloned();
                            if let Some(list) = list {
                                this.media
                                    .update(cx, |m, cx| m.play_list(&list, Some(index), cx));
                            }
                        }))
                    }))
                    .child(
                        icon_button(
                            format!("pl-remove-{index}"),
                            "x",
                            t("Take it out of the playlist"),
                            false,
                            true,
                        )
                        .size(px(28.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.ui.song = Default::default();
                            this.change_playlist(
                                id,
                                |p| {
                                    if index < p.items.len() {
                                        p.items.remove(index);
                                    }
                                },
                                cx,
                            )
                        })),
                    ),
            );
        }
        if playlist.items.is_empty() {
            items = items.child(
                detail(t(
                    "Drag files here from Media at the left, or use the buttons above.",
                ))
                .p_4(),
            );
        }
        div()
            .id("playlist-editor")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
            .scrolls("playlist-editor")
            .drag_over::<MediaDrag>(|s, _, _, _| s.bg(theme::deep_navy()))
            .on_drop(cx.listener(move |this, drag: &MediaDrag, _, cx| {
                let item = playlist_item(drag.path.clone());
                this.change_playlist(id, |p| p.items.push(item), cx)
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(crate::ui::big_name().flex_1().child(self.field(
                        Field::PlaylistName(id),
                        &playlist.name,
                        t("Name"),
                        cx,
                    )))
                    .child(
                        push_button(
                            "playlist-play",
                            Some(if playing { "square" } else { "play" }),
                            if playing { t("Stop") } else { t("Play") },
                            !playing,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !playing {
                                this.play_playlist(id, cx);
                            } else if music {
                                this.music.update(cx, |m, cx| m.stop(cx));
                            } else {
                                this.media.update(cx, |m, cx| m.clear_background(cx));
                            }
                        })),
                    )
                    .child(self.delete_button(
                        "playlist-delete",
                        t("Delete this playlist. The files stay where they are."),
                        cx,
                        move |this, cx| {
                            this.settings.update(cx, |s, cx| {
                                s.update(|s| s.playlists.retain(|p| p.id != id), cx)
                            });
                            this.ui.picked_id = None;
                            cx.notify();
                        },
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_4()
                    .child(
                        push_button("pl-add-files", Some("plus"), t("Files\u{2026}"), false)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.add_to_playlist(id, false, cx)
                            })),
                    )
                    .child(
                        push_button("pl-add-folder", Some("folder"), t("Folder\u{2026}"), false)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.add_to_playlist(id, true, cx)
                            })),
                    ),
            )
            .child(items)
    }

    /// Sets shuffle or loop of a playlist, also while it plays.
    fn playlist_modes(
        &mut self,
        id: u32,
        shuffle: Option<bool>,
        repeat: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let on_screen = self
            .media
            .read(cx)
            .background_status(cx)
            .and_then(|s| s.playlist)
            .is_some_and(|p| p.id == Some(id));
        let heard = self
            .music
            .read(cx)
            .status()
            .is_some_and(|s| s.playlist == Some(id));
        if on_screen {
            let settings = self.settings.clone();
            self.media
                .update(cx, |m, cx| m.set_modes(shuffle, repeat, &settings, cx));
        } else if heard {
            self.music
                .update(cx, |m, cx| m.set_modes(shuffle, repeat, cx));
        } else {
            self.change_playlist(
                id,
                |p| {
                    p.shuffle = shuffle.unwrap_or(p.shuffle);
                    p.repeat = repeat.unwrap_or(p.repeat);
                },
                cx,
            );
        }
    }

    /// Puts what was typed in a field where it belongs.
    pub(crate) fn field_typed(&mut self, field: Field, text: String, cx: &mut Context<Self>) {
        let number = || {
            text.trim_end_matches(|c: char| !c.is_ascii_digit())
                .trim()
                .parse::<u32>()
                .ok()
        };
        let tags = |text: &str| -> Vec<String> {
            text.split(',')
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect()
        };
        match field {
            Field::ShowName(path) => {
                self.document
                    .update(cx, |d, cx| d.rename_show(&path, &text, cx));
                self.ui.picked_show = None;
            }
            Field::ShowDate(path) => {
                let today = jiff::Zoned::now().date();
                let date = crate::library_screen::parse_date(&text, today);
                if date.is_some() || text.is_empty() {
                    self.document
                        .update(cx, |d, cx| d.edit_show(&path, |p| p.date = date, cx));
                }
            }
            Field::ShowTags(path) => {
                let tags = tags(&text);
                self.document
                    .update(cx, |d, cx| d.edit_show(&path, |p| p.tags = tags, cx));
            }
            Field::LibraryName(path) => self
                .document
                .update(cx, |d, cx| d.rename_in_library(&path, &text, cx)),
            Field::LibraryTags(path) => self
                .document
                .update(cx, |d, cx| d.set_library_tags(&path, &text, cx)),
            Field::TagName(tag) => {
                if !text.is_empty() && text != tag {
                    self.document
                        .update(cx, |d, cx| d.replace_tag(&tag, Some(&text), cx));
                }
            }
            Field::RowName(index) => self
                .document
                .update(cx, |d, cx| d.rename_row(index, &text, cx)),
            Field::TimerName(id) => self.timers.update(cx, |t, cx| t.rename(id, &text, cx)),
            Field::TimerLength(id) => {
                let kind = self
                    .timers
                    .read(cx)
                    .list()
                    .into_iter()
                    .find(|t| t.id == id)
                    .map(|t| t.kind);
                let kind = match kind {
                    Some(TimerKind::Until(_)) => parse_time(&text).map(TimerKind::Until),
                    _ => parse_length(&text).map(TimerKind::Countdown),
                };
                if let Some(kind) = kind {
                    self.timers.update(cx, |t, cx| t.set_kind(id, kind, cx));
                }
            }
            Field::ActionName(id) => {
                if !text.is_empty() {
                    self.sequences
                        .update(cx, |s, cx| s.edit(id, |q| q.name = text, cx));
                }
            }
            Field::VariableName(from) => {
                let to: String = text.chars().filter(|c| !"{}".contains(*c)).collect();
                crate::variables::rename(&self.live, &self.settings, &from, &to, cx);
            }
            Field::VariableValue(name) => {
                crate::variables::set(&self.live, &self.settings, &name, &text, cx)
            }
            Field::CommandName(id) => {
                if !text.is_empty() {
                    self.change_command(id, |c| c.name = text, cx);
                }
            }
            Field::CommandText(id, part) => self.change_command(
                id,
                |c| match part {
                    CommandPart::Address => c.address = text,
                    CommandPart::Extra => c.extra = text,
                    CommandPart::Text => c.text = text,
                },
                cx,
            ),
            Field::CompanionName(id, at) => self.companion_named(id, at, &text, cx),
            Field::CompanionValue(id, at) => self.change_command(
                id,
                |c| {
                    if let Some(variable) = c.variables.get_mut(at) {
                        variable.value = text;
                    }
                },
                cx,
            ),
            Field::TvName(id) => {
                if !text.is_empty() {
                    self.change_tv_group(id, |g| g.name = text.clone(), cx);
                    self.change_tv(id, |t| t.name = text, cx);
                }
            }
            Field::TvText(id, part) => {
                let mut changed = false;
                self.change_tv(
                    id,
                    |t| {
                        let old = match part {
                            TvPart::Address => &mut t.address,
                            TvPart::Mac => &mut t.mac,
                            TvPart::Code => &mut t.code,
                        };
                        changed = *old != text;
                        *old = text;
                    },
                    cx,
                );
                // Asking anew stops what it is doing, such as turning on.
                if changed {
                    self.equipment.update(cx, |e, cx| e.changed(id, cx));
                }
            }
            Field::OverlayName(id) => self.rename_overlay(id, text.trim(), cx),
            Field::MessageName(id) => {
                if !text.is_empty() {
                    self.change_message(id, |m| m.name = text, cx);
                }
            }
            Field::FindWords => {
                self.ui.replace.find.words = text;
                self.find_words(cx);
            }
            Field::ReplaceWords => {
                self.ui.replace.with = text;
                self.find_words(cx);
            }
            Field::SoundName(id) => self.rename_sound(id, text, cx),
            Field::QrText => {
                if !text.is_empty() {
                    self.edit_picture(cx, |p| p.path = lucerna_core::qr_address(&text));
                }
            }
            Field::Cell(row, column) => self.cell_typed(row, column, &text, cx),
            Field::SheetAddress => {
                if text.starts_with("http") {
                    self.follow_sheet(text, cx);
                }
            }
            Field::ProfileName(id) => {
                if !text.is_empty() {
                    self.change_profile(id, |p| p.name = text, cx);
                }
            }
            Field::ProfilePin => self.profile_pin_typed(&text, cx),
            Field::FullAccessPin => self.full_access_pin_typed(&text, cx),
            Field::WeatherPlace => self.find_weather_place(text, cx),
            Field::MediaKey(place) => {
                if !text.is_empty() {
                    self.media_key_typed(place, text, cx);
                }
            }
            Field::MessageText(id) => self.change_message(id, |m| m.text = text, cx),
            Field::NewWebPage => self.add_web_page(&text, cx),
            Field::WebPageName(address) => self.name_web_page(&address, text, cx),
            Field::WebPageAddress(from) => self.move_web_page(&from, &text, cx),
            Field::PlaylistName(id) => {
                if !text.is_empty() {
                    self.change_playlist(id, |p| p.name = text, cx);
                }
            }
            Field::PlaylistItemSeconds(id, index) => {
                let seconds = number().filter(|n| *n > 0);
                self.change_playlist(
                    id,
                    |p| {
                        let usual = p.picture_seconds;
                        if let Some(item) = p.items.get_mut(index) {
                            item.seconds = seconds.filter(|s| *s != usual);
                        }
                    },
                    cx,
                );
            }
            Field::SongInfo(path, name) => self.song_detail_typed(&path, &name, text.trim(), cx),
            Field::NewSongDetail => self.add_song_detail(&text, cx),
            Field::SlideTime(id, n) => self.slide_time_typed(id, Ok(n), &text, cx),
            Field::AudienceTitle | Field::PollQuestion(_) | Field::PollAnswer(..) => {
                self.audience_named(&field, text, cx)
            }
            Field::LightName(_) | Field::LightSceneName(_) | Field::LightsAddress => {
                self.light_named(&field, text, cx)
            }
            Field::ItemTimecode(id) => self.item_timecode_typed(id, &text, cx),
            Field::TriggerTimecode(id, index) => self.trigger_timecode_typed(id, index, &text, cx),
            Field::SlideTimeNew(id, slide) => self.slide_time_typed(id, Err(slide), &text, cx),
            Field::SliceName(id, index) => self.outputs.update(cx, |o, cx| {
                let name = text.trim().to_string();
                let change = |list: &mut Vec<_>, _: &mut _| {
                    if let Some(slice) = list.get_mut(index)
                        && !name.is_empty()
                    {
                        let slice: &mut lucerna_storage::settings::SliceSetting = slice;
                        slice.name = name;
                    }
                };
                o.change_slices(id, true, change, cx)
            }),
            Field::OutputName(id) => self.outputs.update(cx, |o, cx| o.rename(id, &text, cx)),
            Field::MixName(index) => self
                .settings
                .update(cx, |s, cx| s.update(|s| s.name_mix(index, &text), cx)),
            Field::DisplayName(key) => self
                .outputs
                .update(cx, |o, cx| o.name_display(&key, &text, cx)),
            Field::LookName(id) => {
                if !text.is_empty() {
                    self.settings.update(cx, |s, cx| {
                        s.update(
                            |s| {
                                if let Some(l) = s.looks.iter_mut().find(|l| l.id == id) {
                                    l.name = text;
                                }
                            },
                            cx,
                        )
                    });
                }
            }
            Field::ItemName => {
                let index = self.work_item();
                if !text.is_empty() {
                    self.work()
                        .clone()
                        .update(cx, |d, cx| d.rename_item(index, &text, cx));
                    self.save_library_copy(index, cx);
                }
            }
            Field::ItemTags => {
                let index = self.work_item();
                self.work()
                    .clone()
                    .update(cx, |d, cx| d.set_tags(index, &text, cx));
                self.save_library_copy(index, cx);
            }
            Field::SongDetail(_) | Field::ArrangementName => {
                self.song_field_typed(field, &text, cx)
            }
            Field::NextAfter(Some(cursor)) => {
                if let Some(ms) = crate::slide_menu::parse_next_after(&text) {
                    self.change_show_slide(cursor, cx, |s| s.cue.next_after_ms = ms);
                }
            }
            Field::DesignTags(key) => {
                let tags = tags(&text);
                self.settings.update(cx, |s, cx| {
                    s.update(
                        |s| {
                            if tags.is_empty() {
                                s.design_tags.remove(&key);
                            } else {
                                s.design_tags.insert(key, tags);
                            }
                        },
                        cx,
                    )
                });
            }
            Field::Number(id) => self.number_typed(&id, &text, cx),
            Field::LayerName(_)
            | Field::BoxName
            | Field::ShowValue
            | Field::ColorCode(_)
            | Field::MediaTime(_)
            | Field::NextAfter(None) => self.design_field_typed(field, &text, cx),
            Field::DesignName => self.rename_on_bench(&text, cx),
            Field::TemplateName(_) | Field::LayoutName(_) => self.rename_design(&field, &text, cx),
            Field::EventName(_) | Field::EventTime(_) | Field::EventDate(_) => {
                self.event_field_typed(field, text, cx)
            }
            other => self.action_field_typed(other, text, cx),
        }
    }
}

fn playlist_item(path: std::path::PathBuf) -> PlaylistItem {
    PlaylistItem {
        path,
        seconds: None,
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_length, parse_time};

    #[test]
    fn lengths_and_times_read_as_typed() {
        assert_eq!(parse_length("5"), Some(300));
        assert_eq!(parse_length("5:30"), Some(330));
        assert_eq!(parse_length("1:00:00"), Some(3600));
        assert_eq!(parse_length("0"), None);
        assert_eq!(parse_length("soon"), None);
        assert_eq!(parse_time("10:30"), Some(37_800));
        assert_eq!(parse_time("7pm"), Some(68_400));
        assert_eq!(parse_time("12:15 am"), Some(900));
        assert_eq!(parse_time("25:00"), None);
    }
}
