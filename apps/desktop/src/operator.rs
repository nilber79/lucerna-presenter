//! The operator window: the presentation's slides, the live preview,
//! transport controls, output setup and the display event log.

use std::{sync::Arc, time::Duration};

use gpui::{
    AnyElement, App, Context, Div, ElementId, Entity, FocusHandle, FontWeight, Hsla, Image,
    ImageFormat, PathPromptOptions, SharedString, Stateful, Subscription, Task, Window, div, img,
    prelude::*, px, size,
};
use lucerna_core::{AudienceView, Cursor, Element, MediaRef};
use lucerna_media::{AudioDevice, MIXES, Meter, SourceKind};
use lucerna_storage::settings::StripSetting;

use crate::{
    NewFile, OpenFile, SaveFile, SaveFileAs,
    document::Document,
    file_actions,
    live::Live,
    media::Media,
    outputs::{Outputs, Role, Status, describe},
    settings::AppSettings,
    slide, theme,
};

const THUMB_WIDTH: f32 = 208.0;
const SIDE_WIDTH: f32 = 380.0;

/// Root view of the operator window.
pub struct OperatorWindow {
    live: Entity<Live>,
    outputs: Entity<Outputs>,
    media: Entity<Media>,
    document: Entity<Document>,
    settings: Entity<AppSettings>,
    logo: Arc<Image>,
    /// Focus for the window's root, so the file shortcuts (Ctrl+S and so
    /// on) reach this view. Main focuses it when the window opens.
    pub focus: FocusHandle,
    _observers: [Subscription; 5],
    _ticker: Task<()>,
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
        let observers = [
            cx.observe(&live, |_, _, cx| cx.notify()),
            cx.observe(&outputs, |_, _, cx| cx.notify()),
            cx.observe(&media, |_, _, cx| cx.notify()),
            cx.observe(&document, |_, _, cx| cx.notify()),
            cx.observe(&settings, |_, _, cx| cx.notify()),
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
        Self {
            live,
            outputs,
            media,
            document,
            settings,
            _ticker: ticker,
            logo: Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("../assets/lucerna-symbol.svg").to_vec(),
            )),
            focus: cx.focus_handle(),
            _observers: observers,
        }
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let snapshot = self.live.read(cx).snapshot();
        let (state, color) = if !snapshot.is_live() {
            ("Not live", theme::slate())
        } else if snapshot.blanked {
            ("Live · Blank", theme::gold_light())
        } else if snapshot.slide_cleared {
            ("Live · Cleared", theme::gold_light())
        } else {
            ("Live", theme::warm_gold())
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .py_2()
            .bg(theme::deep_navy())
            .border_b_1()
            .border_color(theme::midnight_navy())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(img(self.logo.clone()).size(px(28.0)))
                    .child(
                        div()
                            .text_size(px(20.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Lucerna"),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::mist())
                            .child("PRESENTER"),
                    )
                    .child(div().ml_4().text_color(theme::mist()).child(self.title(cx))),
            )
            .child(
                div()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(color)
                    .text_color(color)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(state),
            )
    }

    /// The presentation's name, marked when it has unsaved changes.
    fn title(&self, cx: &Context<Self>) -> String {
        let document = self.document.read(cx);
        let name = document.display_name();
        if document.dirty() {
            format!("{name} \u{2022} unsaved changes")
        } else {
            name
        }
    }

    fn file(&self, cx: &Context<Self>) -> Div {
        let document = self.document.read(cx);
        let status = match (document.path(), document.dirty()) {
            (Some(path), false) => format!("Saved: {}", path.display()),
            (Some(path), true) => format!("Unsaved changes \u{00b7} {}", path.display()),
            (None, _) => "Not saved yet".into(),
        };
        let message = document.message().map(str::to_string);
        let doc = &self.document;
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(window_button("file-new", "New", {
                let doc = doc.clone();
                move |window, cx| file_actions::new_presentation(doc.clone(), window, cx)
            }))
            .child(window_button("file-open", "Open\u{2026}", {
                let doc = doc.clone();
                move |window, cx| file_actions::open_presentation(doc.clone(), window, cx)
            }))
            .child(action_button("file-save", "Save", false, {
                let doc = doc.clone();
                move |cx| file_actions::save(doc.clone(), cx)
            }))
            .child(action_button("file-save-as", "Save as\u{2026}", false, {
                let doc = doc.clone();
                move |cx| file_actions::save_as(doc.clone(), cx, None)
            }));
        let mut col = section("Presentation file").child(buttons).child(
            div()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .child(status),
        );
        if let Some(message) = message {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::gold_light())
                    .child(message),
            );
        }
        let recent: Vec<_> = self
            .settings
            .read(cx)
            .get()
            .recent
            .iter()
            .take(5)
            .cloned()
            .collect();
        if !recent.is_empty() {
            col = col.child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme::slate())
                    .child("Recent"),
            );
            let mut list = div().flex().flex_wrap().gap_1();
            for (index, path) in recent.into_iter().enumerate() {
                let label = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let doc = doc.clone();
                list = list.child(window_button(
                    SharedString::from(format!("recent-{index}")),
                    label,
                    move |window, cx| {
                        file_actions::open_recent(doc.clone(), path.clone(), window, cx)
                    },
                ));
            }
            col = col.child(list);
        }
        col
    }

    fn slides(&self, cx: &Context<Self>) -> Stateful<Div> {
        let snapshot = self.live.read(cx).snapshot();
        let mut list = div()
            .id("slides")
            .flex_1()
            .flex()
            .flex_col()
            .gap_4()
            .p_4()
            .overflow_y_scroll();
        let Some(presentation) = snapshot.presentation.clone() else {
            return list.child("No presentation loaded");
        };
        list = list.child(
            div()
                .text_size(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(self.document.read(cx).display_name()),
        );
        let thumb = size(px(THUMB_WIDTH), px(THUMB_WIDTH / slide::ASPECT));
        for (item_index, item) in presentation.items.iter().enumerate() {
            let mut row = div().flex().flex_wrap().gap_3();
            for (slide_index, s) in item.slides.iter().enumerate() {
                let cursor = Cursor::new(item_index, slide_index);
                let is_live = snapshot.is_live() && snapshot.cursor == Some(cursor);
                let live = self.live.clone();
                row = row.child(
                    div()
                        .id(ElementId::Name(
                            format!("slide-{item_index}-{slide_index}").into(),
                        ))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_1()
                        .rounded_md()
                        .border_2()
                        .border_color(if is_live {
                            theme::warm_gold()
                        } else {
                            theme::deep_navy()
                        })
                        .hover(|style| style.border_color(theme::slate()))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            live.update(cx, |live, cx| live.show(cursor, cx));
                        })
                        .child(
                            slide::canvas(&s.elements, thumb)
                                .children(s.background.as_ref().map(|_| video_tag())),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(if is_live {
                                    theme::warm_gold()
                                } else {
                                    theme::mist()
                                })
                                .child(format!("{}", slide_index + 1)),
                        ),
                );
            }
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::mist())
                            .child(item.name.clone()),
                    )
                    .child(row),
            );
        }
        list
    }

    fn preview(&self, cx: &mut Context<Self>) -> Div {
        let snapshot = self.live.read(cx).snapshot();
        let view = AudienceView::from_snapshot(&snapshot);
        let canvas = size(
            px(SIDE_WIDTH - 32.0),
            px((SIDE_WIDTH - 32.0) / slide::ASPECT),
        );
        let elements: &[Element] = if view.blanked { &[] } else { &view.elements };
        let frame = if view.blanked {
            None
        } else {
            self.media.update(cx, |media, cx| media.frame(cx))
        };
        section("Audience sees").child(slide::canvas_with_video(elements, frame, canvas))
    }

    fn video(&self, cx: &mut Context<Self>) -> Div {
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
    fn on_settings(
        &self,
        change: impl Fn(&mut lucerna_storage::settings::Settings) + 'static,
    ) -> impl Fn(&mut App) + 'static {
        let settings = self.settings.clone();
        move |cx: &mut App| settings.update(cx, |s, cx| s.update(|s| change(s), cx))
    }

    /// The mixer: strips, mixes and sound timing. Saved as app settings.
    fn sound(&self, cx: &Context<Self>) -> Div {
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
                    "Only this slide's video or page. Saved with the presentation.",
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

    fn controls(&self, cx: &Context<Self>) -> Div {
        let snapshot = self.live.read(cx).snapshot();
        let error = self.live.read(cx).last_error().map(str::to_string);
        let live = &self.live;
        let go_label = if snapshot.is_live() {
            "End show"
        } else {
            "Go live"
        };
        let mut col = section("Controls").child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(action_button("go", go_label, !snapshot.is_live(), {
                    let live = live.clone();
                    move |cx| live.update(cx, |l, cx| l.toggle_live(cx))
                }))
                .child(action_button("prev", "◀ Previous", false, {
                    let live = live.clone();
                    move |cx| live.update(cx, |l, cx| l.apply(lucerna_core::Command::Previous, cx))
                }))
                .child(action_button("next", "Next ▶", false, {
                    let live = live.clone();
                    move |cx| live.update(cx, |l, cx| l.apply(lucerna_core::Command::Next, cx))
                }))
                .child(action_button("clear", "Clear", snapshot.slide_cleared, {
                    let live = live.clone();
                    move |cx| {
                        live.update(cx, |l, cx| l.apply(lucerna_core::Command::ClearSlide, cx))
                    }
                }))
                .child(action_button("blank", "Blank", snapshot.blanked, {
                    let live = live.clone();
                    move |cx| live.update(cx, |l, cx| l.toggle_blank(cx))
                })),
        );
        col = col.child(
            div()
                .text_size(px(12.0))
                .text_color(theme::slate())
                .child("Keys: Enter go live · → / Space next · ← previous · C clear · B blank"),
        );
        if let Some(error) = error {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::gold_light())
                    .child(error),
            );
        }
        col
    }

    fn output_setup(&self, cx: &Context<Self>) -> Div {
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

    fn display_log(&self, cx: &Context<Self>) -> Div {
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
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .on_action(cx.listener(|this, _: &NewFile, window, cx| {
                file_actions::new_presentation(this.document.clone(), window, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenFile, window, cx| {
                file_actions::open_presentation(this.document.clone(), window, cx)
            }))
            .on_action(cx.listener(|this, _: &SaveFile, _, cx| {
                file_actions::save(this.document.clone(), cx)
            }))
            .on_action(cx.listener(|this, _: &SaveFileAs, _, cx| {
                file_actions::save_as(this.document.clone(), cx, None)
            }))
            .bg(theme::midnight_navy())
            .font_family(theme::FONT)
            .text_size(px(14.0))
            .text_color(theme::soft_white())
            .child(self.header(cx))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .min_h_0()
                    .child(self.slides(cx))
                    .child(
                        div()
                            .id("side")
                            .w(px(SIDE_WIDTH))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .p_4()
                            .bg(theme::deep_navy())
                            .overflow_y_scroll()
                            .child(self.preview(cx))
                            .child(self.controls(cx))
                            .child(self.file(cx))
                            .child(self.video(cx))
                            .child(self.sound(cx))
                            .child(self.output_setup(cx))
                            .child(self.display_log(cx)),
                    ),
            )
    }
}

/// A path or address short enough to read; built-in pages are `data:`
/// addresses thousands of characters long.
fn short(path: &str) -> String {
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
fn meter(peak: Option<f64>) -> Div {
    const WIDTH: f32 = 56.0;
    let peak = peak.unwrap_or(f64::NEG_INFINITY);
    let fill = ((peak + 60.0) / 60.0).clamp(0.0, 1.0) as f32;
    let color = if peak > -6.0 {
        gpui::hsla(0.0, 0.75, 0.55, 1.0)
    } else if peak > -18.0 {
        theme::warm_gold()
    } else {
        gpui::hsla(0.36, 0.55, 0.45, 1.0)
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

fn small_label(text: &'static str) -> Div {
    div()
        .text_size(px(12.0))
        .text_color(theme::mist())
        .child(text)
}

fn note(text: &str) -> Div {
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
fn video_tag() -> Div {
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

fn section(title: &'static str) -> Div {
    div().flex().flex_col().gap_2().child(
        div()
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme::mist())
            .child(title.to_uppercase()),
    )
}

fn action_button(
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

/// A button whose action needs the window, for example to ask a question.
fn window_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    button(ElementId::Name(id.into()), label.into(), false, on_click)
}

fn choice_button(
    id: ElementId,
    label: String,
    selected: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> AnyElement {
    button(id, label.into(), selected, move |_, cx| on_click(cx))
}

fn button(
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
