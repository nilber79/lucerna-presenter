//! The Library's timers, messages, variables and playlists: a row for each,
//! with everything about it changed in place.

use gpui::{Context, Div, ElementId, FontWeight, Stateful, div, prelude::*, px};
use lucerna_core::TimerKind;
use lucerna_storage::settings::{MessageSetting, PlaylistItem, PlaylistSetting};

use crate::{
    background_bar::{file_icon, media_name},
    icons::icon,
    library_screen::page,
    media_library::MediaDrag,
    operator::OperatorWindow,
    run_list::Ghost,
    theme,
    timers::time_of_day,
    ui::{Field, choice, detail, icon_button, push_button, stepper, switch},
};

/// A playlist item being dragged to a new place.
#[derive(Debug, Clone, Copy)]
pub struct PlaylistDrag {
    from: usize,
}

/// A section that is one list.
fn listing(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .size_full()
        .flex()
        .flex_col()
        .gap_3()
        .p_5()
        .overflow_y_scroll()
}

/// One row of a list.
fn row() -> Div {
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

fn name_cell(width: f32) -> Div {
    div()
        .w(px(width))
        .flex_none()
        .flex()
        .font_weight(FontWeight::MEDIUM)
}

fn new_id(used: impl Iterator<Item = u32>) -> u32 {
    used.max().unwrap_or(0) + 1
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
    let text = text.trim().to_lowercase().replace('.', "");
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

impl OperatorWindow {
    pub(crate) fn timers_section(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let timers = self.timers.read(cx).list();
        let mut list = div().flex().flex_col();
        if timers.is_empty() {
            list = list.child(detail("No timers yet.").p_3());
        }
        for timer in timers {
            let id = timer.id;
            let kind = match timer.kind {
                TimerKind::Countdown(_) => "Count down",
                TimerKind::Until(_) => "To a time of day",
                TimerKind::CountUp => "Count up",
            };
            let set = |kind: TimerKind| {
                move |this: &mut Self, _: &mut gpui::Window, cx: &mut Context<Self>| {
                    this.timers.update(cx, |t, cx| t.set_kind(id, kind, cx));
                }
            };
            let length = match timer.kind {
                TimerKind::Countdown(s) => Some((length_text(s), "from")),
                TimerKind::Until(s) => Some((time_of_day(s), "until")),
                TimerKind::CountUp => None,
            };
            list = list.child(
                row()
                    .child(name_cell(200.0).child(self.field(
                        Field::TimerName(id),
                        &timer.name,
                        "Name",
                        cx,
                    )))
                    .child(self.dropdown(
                        format!("timer-kind-{id}"),
                        kind,
                        160.0,
                        vec![
                            choice("Count down", set(TimerKind::Countdown(300))),
                            choice("To a time of day", set(TimerKind::Until(10 * 3600))),
                            choice("Count up", set(TimerKind::CountUp)),
                        ],
                        cx,
                    ))
                    .child(div().w(px(110.0)).flex().gap_2().children(length.map(
                        |(text, word)| {
                            div().flex().gap_2().child(detail(word)).child(self.field(
                                Field::TimerLength(id),
                                &text,
                                "5:00",
                                cx,
                            ))
                        },
                    )))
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
                    .children((!matches!(timer.kind, TimerKind::Until(_))).then(|| {
                        icon_button(
                            format!("lt-run-{id}"),
                            if timer.running { "pause" } else { "play" },
                            if timer.running { "Pause" } else { "Start" },
                            timer.running,
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.timers.update(cx, |t, cx| t.toggle_run(id, cx))
                        }))
                    }))
                    .child(self.delete_button(
                        format!("lt-delete-{id}"),
                        "Delete this timer",
                        cx,
                        move |this, cx| this.timers.update(cx, |t, cx| t.remove(id, cx)),
                    )),
            );
        }
        listing("timers-section")
            .child(
                page(
                    "Timers",
                    "Stage screens show every running timer. In Present you start them and \
                     can put them on the audience\u{2019}s screens too.",
                )
                .child(div().flex_1())
                .child(
                    push_button("timer-new", Some("plus"), "New timer", true).on_click(
                        cx.listener(|this, _, window, cx| {
                            let id = this.timers.update(cx, |t, cx| t.add(cx));
                            this.edit_field(Field::TimerName(id), "New timer", window, cx);
                        }),
                    ),
                ),
            )
            .child(list)
    }

    fn change_message(
        &mut self,
        id: u32,
        change: impl FnOnce(&mut MessageSetting),
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if let Some(m) = s.messages.iter_mut().find(|m| m.id == id) {
                        change(m);
                    }
                },
                cx,
            )
        });
        // One that is on the screens changes there too.
        let shown = self
            .live
            .read(cx)
            .snapshot()
            .overlays
            .iter()
            .any(|o| o.id == id);
        if shown {
            crate::messages::show(&self.live, &self.settings, id, cx);
        }
    }

    pub(crate) fn messages_section(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let messages = self.settings.read(cx).get().messages.clone();
        let templates: Vec<String> = self
            .document
            .read(cx)
            .templates()
            .iter()
            .map(|t| t.name.clone())
            .collect();
        let shown: Vec<u32> = self
            .live
            .read(cx)
            .snapshot()
            .overlays
            .iter()
            .map(|o| o.id)
            .collect();
        let mut list = div().flex().flex_col();
        if messages.is_empty() {
            list = list.child(
                detail(
                    "No messages yet. Make one for the nursery, a parked car, a speaker\u{2019}s \
                     name, or your logo.",
                )
                .p_3(),
            );
        }
        for message in messages {
            let id = message.id;
            let on = shown.contains(&id);
            let mut looks = vec![choice(
                "Bar at the bottom",
                move |this: &mut Self, _: &mut gpui::Window, cx: &mut Context<Self>| {
                    this.change_message(id, |m| m.template = None, cx)
                },
            )];
            for name in &templates {
                let pick = name.clone();
                looks.push(choice(
                    name.clone(),
                    move |this: &mut Self, _: &mut gpui::Window, cx: &mut Context<Self>| {
                        let name = pick.clone();
                        this.change_message(id, |m| m.template = Some(name), cx)
                    },
                ));
            }
            list = list.child(
                row()
                    .child(name_cell(150.0).child(self.field(
                        Field::MessageName(id),
                        &message.name,
                        "Name",
                        cx,
                    )))
                    .child(div().flex_1().min_w_0().flex().child(self.field(
                        Field::MessageText(id),
                        &message.text,
                        "Type the message",
                        cx,
                    )))
                    .child(
                        self.dropdown(
                            format!("message-look-{id}"),
                            message
                                .template
                                .clone()
                                .unwrap_or_else(|| "Bar at the bottom".into()),
                            170.0,
                            looks,
                            cx,
                        ),
                    )
                    .child(stepper(
                        format!("message-time-{id}"),
                        if message.hide_after == 0 {
                            "Stays".to_string()
                        } else {
                            format!("{} s", message.hide_after)
                        },
                        cx,
                        move |this, by, cx| {
                            this.change_message(
                                id,
                                |m| m.hide_after = m.hide_after.saturating_add_signed(by),
                                cx,
                            )
                        },
                    ))
                    .child(
                        icon_button(
                            format!("lm-show-{id}"),
                            if on { "eye-off" } else { "eye" },
                            if on {
                                "Take it off the screens"
                            } else {
                                "Show it now"
                            },
                            on,
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if on {
                                this.live.update(cx, |l, cx| {
                                    l.apply(lucerna_core::Command::HideOverlay(id), cx)
                                });
                            } else {
                                crate::messages::show(&this.live, &this.settings, id, cx);
                            }
                            cx.notify();
                        })),
                    )
                    .child(self.delete_button(
                        format!("lm-delete-{id}"),
                        "Delete this message",
                        cx,
                        move |this, cx| {
                            this.live.update(cx, |l, cx| {
                                l.apply(lucerna_core::Command::HideOverlay(id), cx)
                            });
                            this.settings.update(cx, |s, cx| {
                                s.update(|s| s.messages.retain(|m| m.id != id), cx)
                            });
                        },
                    )),
            );
        }
        listing("messages-section")
            .child(
                page(
                    "Messages",
                    "Shown over the slides until taken off, or for the seconds you set. A \
                     template with a \u{201c}Words\u{201d} placeholder can be its design: a \
                     lower third, or your logo in a corner.",
                )
                .child(div().flex_1())
                .child(
                    push_button("message-new", Some("plus"), "New message", true).on_click(
                        cx.listener(|this, _, window, cx| {
                            let id =
                                new_id(this.settings.read(cx).get().messages.iter().map(|m| m.id));
                            this.settings.update(cx, |s, cx| {
                                s.update(
                                    |s| {
                                        s.messages.push(MessageSetting {
                                            id,
                                            name: "New message".into(),
                                            text: String::new(),
                                            template: None,
                                            hide_after: 0,
                                        })
                                    },
                                    cx,
                                )
                            });
                            this.edit_field(Field::MessageName(id), "New message", window, cx);
                        }),
                    ),
                ),
            )
            .child(list)
    }

    pub(crate) fn variables_section(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let variables = self.live.read(cx).snapshot().variables.clone();
        let mut list = div().flex().flex_col();
        if variables.is_empty() {
            list = list.child(
                detail(
                    "No variables yet. Make one called Speaker, type {Speaker} on a slide, and \
                     the slide shows its value.",
                )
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
                        "Name",
                        cx,
                    )))
                    .child(div().flex_1().min_w_0().flex().child(self.field(
                        Field::VariableValue(name.clone()),
                        &value,
                        "Empty",
                        cx,
                    )))
                    .child(detail(format!("Type {{{name}}} on a slide")))
                    .child(self.delete_button(
                        format!("variable-delete-{name}"),
                        "Delete this variable",
                        cx,
                        move |this, cx| {
                            crate::variables::remove(&this.live, &this.settings, &gone, cx)
                        },
                    )),
            );
        }
        listing("variables-section")
            .child(
                page(
                    "Variables",
                    "A name with a value. Every slide, message and stage screen that says \
                     {Name} shows the value, and changes when it does.",
                )
                .child(div().flex_1())
                .child(
                    push_button("variable-new", Some("plus"), "New variable", true).on_click(
                        cx.listener(|this, _, window, cx| {
                            let taken = this.live.read(cx).snapshot().variables.clone();
                            let mut n = 1;
                            let mut name = "New variable".to_string();
                            while taken.contains_key(&name) {
                                n += 1;
                                name = format!("New variable {n}");
                            }
                            crate::variables::set(&this.live, &this.settings, &name, "", cx);
                            this.edit_field(Field::VariableName(name.clone()), &name, window, cx);
                        }),
                    ),
                ),
            )
            .child(list)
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
        let id = new_id(self.settings.read(cx).get().playlists.iter().map(|p| p.id));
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
            prompt: Some("Add to the playlist".into()),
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
        let mut list = div().flex().flex_col().gap_1();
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
                div()
                    .id("playlist-list")
                    .w(px(230.0))
                    .flex_none()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_4()
                    .border_r_1()
                    .border_color(theme::line())
                    .overflow_y_scroll()
                    .child(page(
                        "Playlists",
                        "Music, videos and pictures from any folder, played one after another. \
                         A playlist of only music plays on the Music fader and goes on under \
                         the slides; any other plays on the background.",
                    ))
                    .child(
                        push_button(
                            "playlist-new",
                            Some("plus"),
                            "New playlist",
                            playlists.is_empty(),
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            let id = this.new_playlist("New playlist".into(), Vec::new(), cx);
                            this.edit_field(Field::PlaylistName(id), "New playlist", window, cx);
                        })),
                    )
                    .child(list),
            )
            .children(picked.map(|p| self.playlist_editor(p, cx)))
            .child(
                div()
                    .id("playlist-media")
                    .w(px(360.0))
                    .flex_none()
                    .h_full()
                    .p_4()
                    .bg(theme::deep_navy())
                    .border_l_1()
                    .border_color(theme::line())
                    .overflow_y_scroll()
                    .child(self.media_picker("Drag files onto the playlist.", cx)),
            )
    }

    fn playlist_editor(&self, playlist: PlaylistSetting, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = playlist.id;
        let music = crate::music::is_music(&playlist);
        let pictures = playlist
            .items
            .iter()
            .any(|i| crate::media::is_image(&i.path.to_string_lossy()));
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
                    .hover(|s| s.bg(theme::raised()))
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
                            .child("File is missing")
                    }))
                    .children(image.then(|| {
                        div()
                            .flex()
                            .text_size(px(12.0))
                            .when(item.seconds.is_none(), |d| d.text_color(theme::mist()))
                            .child(self.field(
                                Field::PlaylistItemSeconds(id, index),
                                &seconds,
                                "8 s",
                                cx,
                            ))
                    }))
                    .children((!music).then(|| {
                        icon_button(
                            format!("pl-play-{index}"),
                            "play",
                            "Play from here",
                            false,
                            true,
                        )
                        .size(px(28.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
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
                            "Take it out of the playlist",
                            false,
                            true,
                        )
                        .size(px(28.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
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
            items = items
                .child(detail("Drag files here from the right, or use the buttons above.").p_4());
        }
        let (repeat, shuffle) = (playlist.repeat, playlist.shuffle);
        div()
            .id("playlist-editor")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
            .overflow_y_scroll()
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
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.field(Field::PlaylistName(id), &playlist.name, "Name", cx)),
                    )
                    .child(
                        push_button(
                            "playlist-play",
                            Some(if playing { "square" } else { "play" }),
                            if playing { "Stop" } else { "Play" },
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
                        "Delete this playlist. The files stay where they are.",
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
                    .child(switch("pl-repeat", "Loop", repeat).on_click(cx.listener(
                        move |this, _, _, cx| this.playlist_modes(id, None, Some(!repeat), cx),
                    )))
                    .child(
                        switch("pl-shuffle", "Shuffle", shuffle).on_click(cx.listener(
                            move |this, _, _, cx| this.playlist_modes(id, Some(!shuffle), None, cx),
                        )),
                    )
                    .children((pictures || !music).then(|| {
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(detail("Each picture"))
                            .child(stepper(
                                "pl-seconds",
                                format!("{} s", playlist.picture_seconds),
                                cx,
                                move |this, by, cx| {
                                    this.change_playlist(
                                        id,
                                        |p| {
                                            p.picture_seconds = p
                                                .picture_seconds
                                                .saturating_add_signed(by)
                                                .clamp(1, 3600)
                                        },
                                        cx,
                                    )
                                },
                            ))
                    }))
                    .children(music.then(|| {
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(detail("Crossfade"))
                            .child(stepper(
                                "pl-fade",
                                if playlist.fade_seconds == 0 {
                                    "Off".to_string()
                                } else {
                                    format!("{} s", playlist.fade_seconds)
                                },
                                cx,
                                move |this, by, cx| {
                                    this.change_playlist(
                                        id,
                                        |p| {
                                            p.fade_seconds =
                                                p.fade_seconds.saturating_add_signed(by).min(20)
                                        },
                                        cx,
                                    )
                                },
                            ))
                    }))
                    .child(div().flex_1())
                    .child(
                        push_button("pl-add-files", Some("plus"), "Files\u{2026}", false).on_click(
                            cx.listener(move |this, _, _, cx| this.add_to_playlist(id, false, cx)),
                        ),
                    )
                    .child(
                        push_button("pl-add-folder", Some("folder"), "Folder\u{2026}", false)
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
                .update(cx, |d, cx| d.rename_item(index, &text, cx)),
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
            Field::MessageName(id) => {
                if !text.is_empty() {
                    self.change_message(id, |m| m.name = text, cx);
                }
            }
            Field::MessageText(id) => self.change_message(id, |m| m.text = text, cx),
            Field::NewWebPage => self.add_web_page(&text, cx),
            Field::WebPageName(address) => self.name_web_page(&address, text, cx),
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
            Field::ColorCode(_)
            | Field::Place(_)
            | Field::MediaTime(_)
            | Field::NextAfter(None) => self.design_field_typed(field, &text, cx),
            Field::TemplateName(_) | Field::LayoutName(_) => self.rename_design(&field, &text, cx),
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
