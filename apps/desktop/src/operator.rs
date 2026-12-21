//! The operator window: a top bar with the presentation menu and the
//! screens (Present, Prepare, Media, Sound, Outputs). Present and Prepare
//! live in their own modules; the panels for media, sound and outputs are
//! here, carried over from the test panel until they get their own design.

use std::{sync::Arc, time::Duration};

use gpui::{
    AnyElement, App, Context, Div, ElementId, Entity, FocusHandle, FontWeight, Hsla, Image,
    ImageFormat, PathPromptOptions, SharedString, Stateful, Subscription, Task, Window, div,
    prelude::*, px,
};
use lucerna_core::{ItemId, MediaRef};
use lucerna_media::{AudioDevice, MIXES, Meter, SourceKind};
use lucerna_storage::settings::StripSetting;

use crate::{
    CloseFile, NewFile, OpenFile, SaveFile, SaveFileAs,
    document::Document,
    file_actions,
    live::Live,
    media::Media,
    media_library::MediaLibrary,
    outputs::{Outputs, Role, Status, describe},
    settings::AppSettings,
    text_edit::TextEditor,
    theme,
};

/// The operator's screens, one per tab in the top bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// Running the service.
    Present,
    /// Building the service order and songs.
    Prepare,
    /// Videos and web pages.
    Media,
    /// The mixer.
    Sound,
    /// Displays and outputs.
    Outputs,
}

impl Screen {
    /// Every screen, in tab order.
    pub const ALL: [Screen; 5] = [
        Screen::Present,
        Screen::Prepare,
        Screen::Media,
        Screen::Sound,
        Screen::Outputs,
    ];

    /// The tab's name.
    pub fn label(self) -> &'static str {
        match self {
            Screen::Present => "Present",
            Screen::Prepare => "Prepare",
            Screen::Media => "Media",
            Screen::Sound => "Sound",
            Screen::Outputs => "Outputs",
        }
    }
}

/// Root view of the operator window.
pub struct OperatorWindow {
    pub(crate) live: Entity<Live>,
    pub(crate) outputs: Entity<Outputs>,
    pub(crate) media: Entity<Media>,
    pub(crate) document: Entity<Document>,
    pub(crate) settings: Entity<AppSettings>,
    pub(crate) logo: Arc<Image>,
    /// Focus for the window's root, so the file shortcuts (Ctrl+S and so
    /// on) reach this view. Main focuses it when the window opens.
    pub focus: FocusHandle,
    /// The screen on show.
    pub(crate) screen: Screen,
    /// Whether the presentation menu is open.
    pub(crate) menu_open: bool,
    /// The item whose slides Present shows and Prepare edits.
    pub(crate) selected_item: usize,
    /// The live item when last drawn, so the selection can follow the
    /// show into the next item.
    pub(crate) last_live_item: Option<usize>,
    /// Whether a click on a slide lines it up in Preview instead of
    /// showing it at once.
    pub(crate) click_cues: bool,
    /// Whether the "add a part" list under the arrangement is open.
    pub(crate) add_part_open: bool,
    /// Which monitor box's source list is open (`monitors::ADD` for the
    /// add-a-box list).
    pub(crate) box_menu: Option<usize>,
    /// Whether the lines-per-slide list in Prepare is open.
    pub(crate) lines_menu_open: bool,
    /// Prepare's box for the selected item's name.
    pub(crate) name_editor: Entity<TextEditor>,
    /// Prepare's box for the selected item's words.
    pub(crate) words_editor: Entity<TextEditor>,
    /// Prepare's box for the selected item's tags.
    pub(crate) tags_editor: Entity<TextEditor>,
    /// The library's search box.
    pub(crate) search_editor: Entity<TextEditor>,
    /// Whether Prepare's left column shows the library instead of the run
    /// of show.
    pub(crate) show_library: bool,
    /// The library list shows only this kind ("Song", "Presentation"), or
    /// everything.
    pub(crate) library_kind: Option<&'static str>,
    /// The Media screen's folders, choice and stills.
    pub(crate) media_library: Entity<MediaLibrary>,
    /// The item the boxes hold.
    pub(crate) editing_item: Option<ItemId>,
    /// Typed words not yet sent to the show: words for a live item wait
    /// until the operator leaves the box, so half-typed lines never reach
    /// the audience.
    pub(crate) words_pending: bool,
    _observers: [Subscription; 10],
    _ticker: Task<()>,
    _clock: Task<()>,
}

/// How often the operator window redraws while video plays: enough for a
/// moving preview and live numbers without redrawing the whole window at
/// the display's full rate.
const PREVIEW_INTERVAL: Duration = Duration::from_millis(66);

impl OperatorWindow {
    /// Creates the view, redrawing when live state or outputs change.
    pub fn new(
        live: Entity<Live>,
        outputs: Entity<Outputs>,
        media: Entity<Media>,
        document: Entity<Document>,
        settings: Entity<AppSettings>,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let name_editor =
            cx.new(|cx| TextEditor::single_line("", "Name", cx).return_focus_to(focus.clone()));
        let words_editor = cx.new(|cx| {
            TextEditor::multiline("", "Type or paste the words here", cx)
                .return_focus_to(focus.clone())
        });
        let tags_editor = cx.new(|cx| {
            TextEditor::single_line("", "Tags, separated by commas", cx)
                .return_focus_to(focus.clone())
        });
        let search_editor = cx.new(|cx| {
            TextEditor::single_line("", "Search names, words and tags", cx)
                .return_focus_to(focus.clone())
        });
        let media_library = cx.new(|_| MediaLibrary::new());
        let observers = [
            cx.observe(&live, |_, _, cx| cx.notify()),
            cx.observe(&outputs, |_, _, cx| cx.notify()),
            cx.observe(&media, |_, _, cx| cx.notify()),
            cx.observe(&document, |_, _, cx| cx.notify()),
            cx.observe(&settings, |_, _, cx| cx.notify()),
            cx.subscribe(&name_editor, |this, _, event, cx| {
                this.name_event(*event, cx)
            }),
            cx.subscribe(&words_editor, |this, _, event, cx| {
                this.words_event(*event, cx)
            }),
            cx.subscribe(&tags_editor, |this, _, event, cx| {
                this.tags_event(*event, cx)
            }),
            cx.subscribe(&search_editor, |_, _, _, cx| cx.notify()),
            cx.observe(&media_library, |_, _, cx| cx.notify()),
        ];
        let ticker = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PREVIEW_INTERVAL).await;
                let alive = this.update(cx, |this, cx| {
                    let media = this.media.read(cx);
                    if media.animating() || media.overlay() || media.sound_moving() {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        // The clock in the top bar shows minutes; redraw often enough that it
        // never lags by more than a few seconds.
        let clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self {
            live,
            outputs,
            media,
            document,
            settings,
            screen: Screen::Present,
            menu_open: false,
            selected_item: 0,
            last_live_item: None,
            click_cues: false,
            add_part_open: false,
            lines_menu_open: false,
            box_menu: None,
            name_editor,
            words_editor,
            tags_editor,
            search_editor,
            show_library: false,
            library_kind: None,
            media_library,
            editing_item: None,
            words_pending: false,
            _ticker: ticker,
            _clock: clock,
            logo: Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("../assets/lucerna-symbol.svg").to_vec(),
            )),
            focus,
            _observers: observers,
        }
    }

    /// The presentation's name, marked when it has unsaved changes.
    pub(crate) fn title(&self, cx: &Context<Self>) -> String {
        let document = self.document.read(cx);
        let name = document.display_name();
        if document.dirty() {
            format!("{name} \u{2022} unsaved changes")
        } else {
            name
        }
    }

    pub(crate) fn video(&self, cx: &mut Context<Self>) -> Div {
        let media = self.media.clone();
        let (playing, replacement, error, overlay) = {
            let m = media.read(cx);
            (
                m.playing().map(|p| p.path.clone()),
                m.replacement().is_some(),
                m.last_error(),
                m.overlay(),
            )
        };
        let mut buttons = div().flex().flex_wrap().gap_2().child(action_button(
            "open-video",
            "Open video…",
            false,
            {
                let media = media.clone();
                move |cx| open_video(media.clone(), cx)
            },
        ));
        #[cfg(all(feature = "web", not(target_os = "macos")))]
        {
            buttons = buttons.child(action_button(
                "web-from-clipboard",
                "Show copied web address",
                false,
                {
                    let media = media.clone();
                    move |cx| {
                        let text = cx
                            .read_from_clipboard()
                            .and_then(|item| item.text())
                            .unwrap_or_default();
                        media.update(cx, |m, cx| m.show_web_address(text.trim(), cx));
                    }
                },
            ));
        }
        let snapshot = self.live.read(cx).snapshot();
        let live_cursor = snapshot.cursor;
        let live_background = snapshot
            .current_slide()
            .and_then(|slide| slide.background.clone());
        if let (Some(cursor), Some(opened)) = (live_cursor, media.read(cx).replacement().cloned()) {
            let document = self.document.clone();
            let media = media.clone();
            buttons = buttons.child(action_button(
                "set-background",
                "Keep on this slide",
                false,
                move |cx| {
                    document.update(cx, |d, cx| d.set_background(cursor, opened.clone(), cx));
                    media.update(cx, |m, cx| m.use_slide_backgrounds(cx));
                },
            ));
        }
        if let (Some(cursor), Some(_), false) = (live_cursor, &live_background, replacement) {
            let document = self.document.clone();
            buttons = buttons.child(action_button(
                "remove-background",
                "Remove from this slide",
                false,
                move |cx| document.update(cx, |d, cx| d.remove_background(cursor, cx)),
            ));
        }
        if replacement {
            buttons = buttons.child(action_button(
                "slide-backgrounds",
                "Use slide backgrounds",
                false,
                {
                    let media = media.clone();
                    move |cx| media.update(cx, |m, cx| m.use_slide_backgrounds(cx))
                },
            ));
        }
        buttons = buttons
            .child(action_button("overlay", "Measurements (F9)", overlay, {
                let media = media.clone();
                move |cx| media.update(cx, |m, cx| m.toggle_overlay(cx))
            }))
            .child(action_button(
                "copy-measurements",
                "Copy measurements",
                false,
                {
                    let media = media.clone();
                    move |cx| {
                        let text = media.update(cx, |m, _| m.measurements().join("\n"));
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                    }
                },
            ));
        let status = match (&playing, replacement) {
            (Some(path), true) => format!("Behind every slide: {}", short(path)),
            (Some(path), false) => format!("Playing: {}", short(path)),
            (None, true) => "Your video plays once a slide is live".into(),
            (None, false) => "No video on the live slide".into(),
        };
        let current_backend = media.read(cx).backend();
        let engines = div().flex().flex_wrap().gap_2().children(
            lucerna_media::Backend::available()
                .into_iter()
                .map(|backend| {
                    let media = media.clone();
                    choice_button(
                        ElementId::Name(format!("backend-{}", backend.label()).into()),
                        backend.label().to_string(),
                        backend == current_backend,
                        move |cx| media.update(cx, |m, cx| m.set_backend(backend, cx)),
                    )
                }),
        );
        let mut col = section("Video")
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme::mist())
                            .child("Engine"),
                    )
                    .child(engines),
            )
            .child(buttons)
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::mist())
                    .child(status),
            );
        if let Some(error) = error {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::gold_light())
                    .child(error),
            );
        }
        if overlay {
            let lines = media.update(cx, |m, _| m.measurements());
            col = col.children(lines.into_iter().map(|line| {
                div()
                    .text_size(px(11.0))
                    .text_color(theme::mist())
                    .child(line)
            }));
        }
        col
    }

    /// Applies `change` to the app settings when clicked.
    pub(crate) fn on_settings(
        &self,
        change: impl Fn(&mut lucerna_storage::settings::Settings) + 'static,
    ) -> impl Fn(&mut App) + 'static {
        let settings = self.settings.clone();
        move |cx: &mut App| settings.update(cx, |s, cx| s.update(|s| change(s), cx))
    }

    /// The mixer: strips, mixes and sound timing. Saved as app settings.
    pub(crate) fn sound(&self, cx: &Context<Self>) -> Div {
        let settings = self.settings.read(cx).get().clone();
        let media = self.media.read(cx);
        let mixer = media.mixer().cloned();
        let listed = media.devices().map(<[AudioDevice]>::to_vec);
        let peak = |meter: Meter| mixer.as_ref().and_then(|m| m.peak(meter));
        let mut col = section("Sound");
        if mixer.is_none() {
            col = col.child(note(
                "The mixer didn't start, so sound plays straight to the Main device.",
            ));
        }

        // Strips: one per kind of source.
        col = col.child(sub_heading("Strips"));
        for kind in SourceKind::ALL {
            let key = strip_key(kind);
            let strip = match kind {
                SourceKind::Video => settings.strips.video.clone(),
                SourceKind::Web => settings.strips.web.clone(),
            };
            let level_row = level_row(
                key,
                kind.label(),
                peak(Meter::Strip(kind)),
                strip.volume,
                strip.muted,
                self.on_settings(move |s| {
                    let strip = strip_mut(s, kind);
                    strip.volume = step_volume(strip.volume, -1);
                }),
                self.on_settings(move |s| {
                    let strip = strip_mut(s, kind);
                    strip.volume = step_volume(strip.volume, 1);
                }),
                self.on_settings(move |s| {
                    let strip = strip_mut(s, kind);
                    strip.muted = !strip.muted;
                }),
            );
            let mut sends = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(small_label("Sends to"));
            for index in 0..MIXES {
                let on = strip.sends_to(index);
                sends = sends.child(choice_button(
                    ElementId::Name(format!("send-{key}-{index}").into()),
                    mix_name(index).into(),
                    on,
                    self.on_settings(move |s| {
                        let strip = strip_mut(s, kind);
                        strip.set_send(index, !on);
                    }),
                ));
            }
            col = col.child(level_row).child(sends);
        }

        // The live slide's video or page: its own trim, saved with the
        // presentation.
        let snapshot = self.live.read(cx).snapshot();
        let live_background = snapshot
            .current_slide()
            .and_then(|slide| slide.background.clone());
        col = col.child(sub_heading("This slide's sound"));
        match (
            snapshot.cursor,
            live_background,
            media.replacement().is_some(),
        ) {
            (Some(cursor), Some(background), false) => {
                let trim = background.trim_db;
                let set = |trim_db: i32| {
                    let document = self.document.clone();
                    move |cx: &mut App| {
                        document.update(cx, |d, cx| d.set_trim(cursor, trim_db, cx));
                    }
                };
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().w(px(76.0)).child("Trim"))
                        .child(action_button(
                            "trim-down",
                            "−",
                            false,
                            set((trim - 1).max(MediaRef::TRIM_MIN_DB)),
                        ))
                        .child(
                            div()
                                .w(px(48.0))
                                .text_center()
                                .text_size(px(12.0))
                                .child(trim_label(trim)),
                        )
                        .child(action_button(
                            "trim-up",
                            "+",
                            false,
                            set((trim + 1).min(MediaRef::TRIM_MAX_DB)),
                        ))
                        .child(action_button("trim-reset", "0 dB", trim == 0, set(0))),
                );
                col = col.child(note(
                    "Only this slide's video or page. Saved with the run of show.",
                ));
            }
            (_, _, true) => {
                col = col.child(note(
                    "An opened video has no trim. Keep it on a slide to give it one.",
                ));
            }
            _ => {
                col = col.child(note("The live slide has no video or page."));
            }
        }

        // Mixes: Main, then the extra ones.
        col = col.child(sub_heading("Mixes"));
        for index in 0..MIXES {
            let (enabled, device, device_name, volume, muted, pair) = if index == 0 {
                (
                    true,
                    settings.audio_device.clone(),
                    settings.audio_device_name.clone(),
                    settings.volume,
                    settings.muted,
                    settings.channel_pair,
                )
            } else {
                let mix = settings.mix(index - 1);
                (
                    mix.enabled,
                    mix.device,
                    mix.device_name,
                    mix.volume,
                    mix.muted,
                    mix.channel_pair,
                )
            };
            let key = format!("mix-{index}");
            let mut block = div().flex().flex_col().gap_1();
            if index > 0 {
                block = block.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().w(px(76.0)).child(mix_name(index)))
                        .child(choice_button(
                            ElementId::Name(format!("{key}-on").into()),
                            if enabled { "On" } else { "Off" }.into(),
                            enabled,
                            self.on_settings(move |s| {
                                let mix = s.mix_mut(index - 1);
                                mix.enabled = !mix.enabled;
                            }),
                        )),
                );
                if !enabled {
                    col = col.child(block);
                    continue;
                }
            }
            block = block.child(level_row(
                &key,
                if index == 0 { mix_name(0) } else { "" },
                peak(Meter::Mix(index)),
                volume,
                muted,
                self.on_settings(move |s| {
                    if index == 0 {
                        s.volume = step_volume(s.volume, -1);
                    } else {
                        let mix = s.mix_mut(index - 1);
                        mix.volume = step_volume(mix.volume, -1);
                    }
                }),
                self.on_settings(move |s| {
                    if index == 0 {
                        s.volume = step_volume(s.volume, 1);
                    } else {
                        let mix = s.mix_mut(index - 1);
                        mix.volume = step_volume(mix.volume, 1);
                    }
                }),
                self.on_settings(move |s| {
                    if index == 0 {
                        s.muted = !s.muted;
                    } else {
                        let mix = s.mix_mut(index - 1);
                        mix.muted = !mix.muted;
                    }
                }),
            ));
            let set_device = move |id: Option<String>, name: Option<String>| {
                move |s: &mut lucerna_storage::settings::Settings| {
                    // Another device starts on its first pair of channels.
                    if index == 0 {
                        if s.audio_device != id {
                            s.channel_pair = 0;
                        }
                        s.audio_device = id.clone();
                        s.audio_device_name = name.clone();
                    } else {
                        let mix = s.mix_mut(index - 1);
                        if mix.device != id {
                            mix.channel_pair = 0;
                        }
                        mix.device = id.clone();
                        mix.device_name = name.clone();
                    }
                }
            };
            let mut devices = div().flex().flex_wrap().gap_2().child(choice_button(
                ElementId::Name(format!("{key}-default").into()),
                "System default".into(),
                device.is_none(),
                self.on_settings(set_device(None, None)),
            ));
            for (number, candidate) in listed.iter().flatten().enumerate() {
                devices = devices.child(choice_button(
                    ElementId::Name(format!("{key}-device-{number}").into()),
                    candidate.name.clone(),
                    device.as_deref() == Some(candidate.id.as_str()),
                    self.on_settings(set_device(
                        Some(candidate.id.clone()),
                        Some(candidate.name.clone()),
                    )),
                ));
            }
            block = block.child(devices);
            // A device with more than two outputs: which pair this mix
            // plays on.
            let channels = listed
                .iter()
                .flatten()
                .find(|candidate| device.as_deref() == Some(candidate.id.as_str()))
                .map_or(2, |candidate| candidate.channels);
            if channels > 2 {
                let mut pairs = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(small_label("Channels"));
                for choice in 0..channels / 2 {
                    pairs = pairs.child(choice_button(
                        ElementId::Name(format!("{key}-pair-{choice}").into()),
                        pair_label(choice),
                        pair == choice,
                        self.on_settings(move |s| {
                            if index == 0 {
                                s.channel_pair = choice;
                            } else {
                                s.mix_mut(index - 1).channel_pair = choice;
                            }
                        }),
                    ));
                }
                block = block.child(pairs);
            }
            let missing = if index == 0 {
                media.device_missing()
            } else {
                media.mix_device_missing(index - 1)
            };
            if missing {
                let name = device_name.unwrap_or_else(|| "The chosen device".into());
                block = block.child(note(&format!(
                    "{name} isn't connected. {} plays on the system default until it is.",
                    mix_name(index)
                )));
            }
            col = col.child(block);
        }
        if listed.is_none() {
            col = col.child(note("Looking for audio devices…"));
        }
        col = col.child(action_button(
            "device-refresh",
            "Refresh device list",
            false,
            {
                let media = self.media.clone();
                move |cx| media.update(cx, |m, cx| m.refresh_devices(cx))
            },
        ));

        // Timing: lines sound up with the picture on this computer's screens.
        let delay = settings.sound_delay_ms;
        let timing = if delay == 0 {
            "Sound on time".to_string()
        } else if delay > 0 {
            format!("Sound {delay} ms later")
        } else {
            format!("Sound {} ms earlier", -delay)
        };
        col = col
            .child(sub_heading("Timing"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(action_button(
                        "delay-down",
                        "−",
                        false,
                        self.on_settings(|s| s.sound_delay_ms = (s.sound_delay_ms - 10).max(-500)),
                    ))
                    .child(div().w(px(150.0)).text_center().child(timing))
                    .child(action_button(
                        "delay-up",
                        "+",
                        false,
                        self.on_settings(|s| s.sound_delay_ms = (s.sound_delay_ms + 10).min(500)),
                    )),
            )
            .child(small_label(
                "Play a test video: if the beep comes before the flash, press +; after it, press −.",
            ));
        if media.backend() == lucerna_media::Backend::Mpv {
            col = col.child(note(
                "The libmpv engine plays straight to the Main device, past the mixer. Choose GStreamer to use the mixer.",
            ));
        }
        col
    }

    pub(crate) fn output_setup(&self, cx: &Context<Self>) -> Div {
        let outputs = self.outputs.read(cx);
        let mut col = section("Outputs");
        for role in Role::ALL {
            let target = outputs.target(role).map(str::to_string);
            let status = outputs.status(role).clone();
            let (status_text, status_color) = match status {
                Status::Off => ("Off", theme::slate()),
                Status::Opening => ("Opening…", theme::mist()),
                Status::Live(_) => ("Showing", theme::warm_gold()),
                Status::Lost => ("Display lost", theme::gold_light()),
            };
            let mut choices = div().flex().flex_wrap().gap_1();
            for display in outputs.displays() {
                let selected = target.as_deref() == Some(display.key.as_str());
                let key = display.key.clone();
                let handle = self.outputs.clone();
                choices = choices.child(choice_button(
                    ElementId::Name(format!("{}-{}", role.label(), display.key).into()),
                    display.name.clone(),
                    selected,
                    move |cx| handle.update(cx, |o, cx| o.set_target(role, key.clone(), cx)),
                ));
            }
            let handle = self.outputs.clone();
            let is_on = !matches!(outputs.status(role), Status::Off);
            col = col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .bg(theme::midnight_navy())
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(div().font_weight(FontWeight::MEDIUM).child(role.label()))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(status_color)
                                            .child(status_text),
                                    )
                                    .child(action_button(
                                        SharedString::from(format!("toggle-{}", role.label())),
                                        if is_on { "Turn off" } else { "Turn on" },
                                        false,
                                        move |cx| handle.update(cx, |o, cx| o.toggle(role, cx)),
                                    )),
                            ),
                    )
                    .child(choices),
            );
        }
        col
    }

    pub(crate) fn display_log(&self, cx: &Context<Self>) -> Div {
        let outputs = self.outputs.read(cx);
        let handle = self.outputs.clone();
        let mut col = section("Displays").child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme::slate())
                        .child("Sizes are in scaled pixels"),
                )
                .child(action_button(
                    "copy-log",
                    "Copy list and log",
                    false,
                    move |cx| {
                        let text = handle.read(cx).report();
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                    },
                )),
        );
        for display in outputs.displays() {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::mist())
                    .child(describe(display)),
            );
        }
        col = col.child(
            div()
                .mt_1()
                .text_size(px(11.0))
                .text_color(theme::slate())
                .child("Event log"),
        );
        for line in outputs.log() {
            col = col.child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme::mist())
                    .child(line.clone()),
            );
        }
        col
    }
}

impl Render for OperatorWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_window_title(&format!("{} \u{2014} Lucerna Presenter", self.title(cx)));
        self.follow_live(cx);
        let body = if self.document.read(cx).is_closed() {
            self.start_screen(cx).into_any_element()
        } else {
            match self.screen {
                Screen::Present => self.present(cx).into_any_element(),
                Screen::Prepare => self.prepare(cx).into_any_element(),
                Screen::Media => self.media_screen(cx).into_any_element(),
                Screen::Sound => panel_page("sound-page")
                    .child(self.sound(cx))
                    .into_any_element(),
                Screen::Outputs => panel_page("outputs-page")
                    .child(self.output_setup(cx))
                    .child(self.display_log(cx))
                    .into_any_element(),
            }
        };
        if self.screen == Screen::Prepare {
            self.sync_editors(window, cx);
        }
        div()
            .track_focus(&self.focus)
            // A click anywhere but a text box gives the keyboard back to the
            // show keys. Text boxes stop the click before it gets here.
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.focus.is_focused(window) {
                        window.focus(&this.focus, cx);
                    }
                }),
            )
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|this, _: &NewFile, window, cx| {
                this.menu_open = false;
                file_actions::new_presentation(this.document.clone(), window, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenFile, window, cx| {
                this.menu_open = false;
                file_actions::open_presentation(this.document.clone(), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SaveFile, _, cx| {
                this.menu_open = false;
                file_actions::save(this.document.clone(), cx)
            }))
            .on_action(cx.listener(|this, _: &SaveFileAs, _, cx| {
                this.menu_open = false;
                file_actions::save_as(this.document.clone(), cx, None)
            }))
            .on_action(cx.listener(|this, _: &CloseFile, window, cx| {
                this.menu_open = false;
                file_actions::close_presentation(this.document.clone(), window, cx)
            }))
            .bg(theme::midnight_navy())
            .font_family(theme::FONT)
            .text_size(px(14.0))
            .text_color(theme::soft_white())
            .child(self.top_bar(cx))
            .child(div().flex_1().min_h_0().flex().flex_col().child(body))
            .children(self.menu_open.then(|| self.presentation_menu(cx)))
    }
}

impl OperatorWindow {
    /// Selects the live item when the show moves into another item, so
    /// Present follows the service.
    fn follow_live(&mut self, cx: &Context<Self>) {
        let live_item = self.live.read(cx).snapshot().cursor.map(|c| c.item);
        if live_item != self.last_live_item {
            if let Some(item) = live_item {
                self.selected_item = item;
                self.add_part_open = false;
            }
            self.last_live_item = live_item;
        }
        let count = self.document.read(cx).presentation().items.len();
        if self.selected_item >= count {
            self.selected_item = count.saturating_sub(1);
        }
    }
}

/// A scrolling page for the panels carried over from the test panel.
fn panel_page(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .overflow_y_scroll()
        .p_6()
        .flex()
        .flex_col()
        .gap_6()
        .max_w(px(760.0))
}

/// A path or address short enough to read; built-in pages are `data:`
/// addresses thousands of characters long.
pub(crate) fn short(path: &str) -> String {
    if path.starts_with("data:") {
        "built-in web page".into()
    } else if path.chars().count() > 120 {
        format!("{}…", path.chars().take(120).collect::<String>())
    } else {
        path.to_string()
    }
}

/// Asks for a video file and plays it behind every slide.
fn open_video(media: Entity<Media>, cx: &mut gpui::App) {
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Play behind slides".into()),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = paths.await
            && let Some(path) = paths.into_iter().next()
        {
            media.update(cx, |m, cx| m.replace_with(path, cx));
        }
    })
    .detach();
}

/// One row of the mixer: name, level meter, fader buttons and mute.
#[allow(clippy::too_many_arguments)]
fn level_row(
    key: &str,
    name: &str,
    peak: Option<f64>,
    volume: f64,
    muted: bool,
    down: impl Fn(&mut App) + 'static,
    up: impl Fn(&mut App) + 'static,
    mute: impl Fn(&mut App) + 'static,
) -> Div {
    let percent = (volume * 100.0).round() as i32;
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(div().w(px(76.0)).child(name.to_string()))
        .child(meter(peak))
        .child(action_button(format!("{key}-down"), "−", false, down))
        .child(
            div()
                .w(px(40.0))
                .text_center()
                .text_size(px(12.0))
                .child(format!("{percent}%")),
        )
        .child(action_button(format!("{key}-up"), "+", false, up))
        .child(action_button(
            format!("{key}-mute"),
            if muted { "Muted" } else { "Mute" },
            muted,
            mute,
        ))
}

/// A level meter: how loud the newest sound was, from −60 dB (empty) to
/// 0 dB (full). Gold from −18 dB, red from −6 dB.
pub(crate) fn meter(peak: Option<f64>) -> Div {
    const WIDTH: f32 = 56.0;
    let peak = peak.unwrap_or(f64::NEG_INFINITY);
    let fill = ((peak + 60.0) / 60.0).clamp(0.0, 1.0) as f32;
    let color = if peak > -6.0 {
        gpui::hsla(0.0, 0.75, 0.55, 1.0)
    } else if peak > -18.0 {
        theme::warm_gold()
    } else {
        theme::meter_green()
    };
    div()
        .w(px(WIDTH))
        .h(px(8.0))
        .rounded_sm()
        .bg(theme::midnight_navy())
        .child(div().h_full().w(px(WIDTH * fill)).rounded_sm().bg(color))
}

fn mix_name(index: usize) -> &'static str {
    match index {
        0 => "Main",
        1 => "Mix 2",
        2 => "Mix 3",
        _ => "Mix",
    }
}

/// A trim for the operator: "0 dB", "+3 dB", "−6 dB".
fn trim_label(trim_db: i32) -> String {
    match trim_db {
        0 => "0 dB".into(),
        db if db > 0 => format!("+{db} dB"),
        db => format!("−{} dB", -db),
    }
}

/// A pair of device channels for the operator: pair 0 is "1–2".
fn pair_label(pair: u32) -> String {
    format!("{}–{}", pair * 2 + 1, pair * 2 + 2)
}

fn strip_mut(s: &mut lucerna_storage::settings::Settings, kind: SourceKind) -> &mut StripSetting {
    match kind {
        SourceKind::Video => &mut s.strips.video,
        SourceKind::Web => &mut s.strips.web,
    }
}

fn strip_key(kind: SourceKind) -> &'static str {
    match kind {
        SourceKind::Video => "strip-video",
        SourceKind::Web => "strip-web",
    }
}

fn sub_heading(text: &'static str) -> Div {
    div()
        .mt_1()
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::soft_white())
        .child(text)
}

pub(crate) fn small_label(text: &'static str) -> Div {
    div()
        .text_size(px(12.0))
        .text_color(theme::mist())
        .child(text)
}

pub(crate) fn note(text: &str) -> Div {
    div()
        .text_size(px(12.0))
        .text_color(theme::gold_light())
        .child(text.to_string())
}

/// Moves the volume one 10% step up or down.
fn step_volume(volume: f64, direction: i32) -> f64 {
    ((volume * 10.0).round() + f64::from(direction)).clamp(0.0, 10.0) / 10.0
}

/// Marks a thumbnail whose slide has a background video.
pub(crate) fn video_tag() -> Div {
    div()
        .absolute()
        .bottom(px(4.0))
        .right(px(4.0))
        .px_1()
        .rounded_sm()
        .bg(theme::warm_gold())
        .text_color(theme::ink())
        .text_size(px(10.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child("VIDEO")
}

pub(crate) fn section(title: &'static str) -> Div {
    div().flex().flex_col().gap_2().child(
        div()
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme::mist())
            .child(title.to_uppercase()),
    )
}

pub(crate) fn action_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    highlighted: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> AnyElement {
    button(
        ElementId::Name(id.into()),
        label.into(),
        highlighted,
        move |_, cx| on_click(cx),
    )
}

pub(crate) fn choice_button(
    id: ElementId,
    label: String,
    selected: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> AnyElement {
    button(id, label.into(), selected, move |_, cx| on_click(cx))
}

pub(crate) fn button(
    id: ElementId,
    label: SharedString,
    highlighted: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let (bg, fg, border): (Hsla, Hsla, Hsla) = if highlighted {
        (theme::warm_gold(), theme::ink(), theme::warm_gold())
    } else {
        (theme::deep_navy(), theme::soft_white(), theme::slate())
    };
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(move |style| style.border_color(theme::gold_light()))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(label)
        .into_any_element()
}
