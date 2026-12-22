//! The operator window: a top bar with the presentation menu and the
//! screens (Present, Prepare, Media, Sound, Outputs). Present and Prepare
//! live in their own modules; the panels for media, sound and outputs are
//! here, carried over from the test panel until they get their own design.

use std::{sync::Arc, time::Duration};

use gpui::{
    AnyElement, App, Context, Div, ElementId, Entity, FocusHandle, FontWeight, Hsla, Image,
    ImageFormat, PathPromptOptions, SharedString, Subscription, Task, Window, div, prelude::*, px,
};
use lucerna_core::ItemId;

use crate::{
    CloseFile, NewFile, OpenFile, SaveFile, SaveFileAs,
    document::Document,
    file_actions,
    live::Live,
    media::Media,
    media_library::MediaLibrary,
    outputs::{Outputs, describe},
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
    /// Browser access: phone remote, stage screen in a browser, API.
    pub(crate) remote: Entity<crate::remote::Remote>,
    /// The timers.
    pub(crate) timers: Entity<crate::timers::Timers>,
    /// The sequences.
    pub(crate) sequences: Entity<crate::sequences::Sequences>,
    /// The sequence whose steps are being edited, if any.
    pub(crate) editing_sequence: Option<u32>,
    /// The sequence being renamed, if any.
    pub(crate) renaming_sequence: Option<u32>,
    /// The box for a sequence's name.
    pub(crate) sequence_name_editor: Entity<TextEditor>,
    /// Whether the "+ Step" list is open.
    pub(crate) step_menu_open: bool,
    /// The box for a variable's name or value.
    pub(crate) variable_editor: Entity<TextEditor>,
    /// The slide editor, while a slide is being designed.
    pub(crate) design: Option<crate::slide_editor::Design>,
    /// The box for typing a text box's words on the slide editor's canvas.
    pub(crate) design_words: Entity<TextEditor>,
    /// The box for typing a color code in the slide editor.
    pub(crate) design_hex: Entity<TextEditor>,
    /// The box for a new template's name.
    pub(crate) design_template_name: Entity<TextEditor>,
    /// Slide elements copied in the slide editor.
    pub(crate) design_clipboard: Vec<lucerna_core::Element>,
    /// The fonts this computer has, once the font list was opened.
    pub(crate) font_names: Vec<String>,
    /// The window's size when last drawn, for sizing the slide editor.
    pub(crate) viewport: gpui::Size<gpui::Pixels>,
    /// The dock edge being dragged, and its width so far.
    pub(crate) dock_drag: Option<crate::docks::DockDrag>,
    /// Which variable's name or value is being typed, if any.
    pub(crate) editing_variable: Option<crate::variables_panel::VariableEdit>,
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
    /// Whether the "add a part" list under the arrangement is open.
    pub(crate) add_part_open: bool,
    /// Which monitor box's source list is open (`monitors::ADD` for the
    /// add-a-box list).
    pub(crate) box_menu: Option<usize>,
    /// Which list on the Sound screen is open.
    pub(crate) sound_menu: Option<crate::sound_screen::SoundMenu>,
    /// The Sound screen fader being dragged, by strip number.
    pub(crate) fader_drag: std::rc::Rc<std::cell::Cell<Option<crate::sound_screen::Grab>>>,
    /// Whether the lines-per-slide list in Prepare is open.
    pub(crate) lines_menu_open: bool,
    /// Whether the media loop's folder list is open.
    pub(crate) loop_menu_open: bool,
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
    /// Whether Prepare's left column shows the media picker.
    pub(crate) show_media: bool,
    /// The library list shows only this kind ("Song", "Presentation"), or
    /// everything.
    pub(crate) library_kind: Option<&'static str>,
    /// The Outputs screen's box for renaming an output.
    pub(crate) output_name_editor: Entity<TextEditor>,
    /// The output being renamed, if any.
    pub(crate) renaming_output: Option<crate::outputs::OutputId>,
    /// The Library list's box for a library presentation's tags.
    pub(crate) library_tags_editor: Entity<TextEditor>,
    /// The library file whose tags are being edited, if any.
    pub(crate) editing_library_tags: Option<std::path::PathBuf>,
    /// The Media screen's folders, choice and stills.
    pub(crate) media_library: Entity<MediaLibrary>,
    /// The item the boxes hold.
    pub(crate) editing_item: Option<ItemId>,
    /// Typed words not yet sent to the show: words for a live item wait
    /// until the operator leaves the box, so half-typed lines never reach
    /// the audience.
    pub(crate) words_pending: bool,
    _observers: [Subscription; 20],
    _ticker: Task<()>,
    _clock: Task<()>,
}

/// How often the operator window redraws while video plays: enough for a
/// moving preview and live numbers without redrawing the whole window at
/// the display's full rate.
const PREVIEW_INTERVAL: Duration = Duration::from_millis(66);

/// The app's shared parts the operator window works with.
pub struct Parts {
    /// The live show.
    pub live: Entity<Live>,
    /// The output windows.
    pub outputs: Entity<Outputs>,
    /// Background media.
    pub media: Entity<Media>,
    /// The open run of show.
    pub document: Entity<Document>,
    /// The app settings.
    pub settings: Entity<AppSettings>,
    /// Browser access.
    pub remote: Entity<crate::remote::Remote>,
    /// The timers.
    pub timers: Entity<crate::timers::Timers>,
    /// The sequences.
    pub sequences: Entity<crate::sequences::Sequences>,
}

impl OperatorWindow {
    /// Whether the Prepare screen is showing.
    pub(crate) fn screen_is_prepare(&self) -> bool {
        matches!(self.screen, Screen::Prepare)
    }

    /// Creates the view, redrawing when live state or outputs change.
    pub fn new(parts: Parts, cx: &mut Context<Self>) -> Self {
        let Parts {
            live,
            outputs,
            media,
            document,
            settings,
            remote,
            timers,
            sequences,
        } = parts;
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
        let output_name_editor = cx.new(|cx| {
            TextEditor::single_line("", "Output name", cx).return_focus_to(focus.clone())
        });
        let design_words =
            cx.new(|cx| TextEditor::multiline("", "Words", cx).return_focus_to(focus.clone()));
        let design_template_name = cx.new(|cx| {
            TextEditor::single_line("", "New template's name", cx).return_focus_to(focus.clone())
        });
        let design_hex =
            cx.new(|cx| TextEditor::single_line("", "#rrggbb", cx).return_focus_to(focus.clone()));
        let variable_editor =
            cx.new(|cx| TextEditor::single_line("", "Value", cx).return_focus_to(focus.clone()));
        let sequence_name_editor = cx.new(|cx| {
            TextEditor::single_line("", "Sequence name", cx).return_focus_to(focus.clone())
        });
        let library_tags_editor = cx.new(|cx| {
            TextEditor::single_line("", "Tags, separated by commas", cx)
                .return_focus_to(focus.clone())
        });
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
            cx.subscribe(
                &tags_editor,
                |this, _, _: &crate::text_edit::EditorEvent, cx| this.tags_event(cx),
            ),
            cx.subscribe(&search_editor, |_, _, _, cx| cx.notify()),
            cx.observe(&media_library, |_, _, cx| cx.notify()),
            cx.subscribe(&output_name_editor, |this, _, event, cx| {
                this.output_name_event(*event, cx)
            }),
            cx.observe(&remote, |_, _, cx| cx.notify()),
            cx.observe(&timers, |_, _, cx| cx.notify()),
            cx.observe(&sequences, |_, _, cx| cx.notify()),
            cx.subscribe(&design_template_name, |this, _, event, cx| {
                this.design_template_name_event(*event, cx)
            }),
            cx.subscribe(&design_hex, |this, _, event, cx| {
                this.design_hex_event(*event, cx)
            }),
            cx.subscribe(&design_words, |this, _, event, cx| {
                this.design_words_event(*event, cx)
            }),
            cx.subscribe(&variable_editor, |this, _, event, cx| {
                this.variable_event(*event, cx)
            }),
            cx.subscribe(&sequence_name_editor, |this, _, event, cx| {
                this.sequence_name_event(*event, cx)
            }),
            cx.subscribe(&library_tags_editor, |this, _, event, cx| {
                this.library_tags_event(*event, cx)
            }),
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
            remote,
            timers,
            sequences,
            editing_sequence: None,
            renaming_sequence: None,
            sequence_name_editor,
            step_menu_open: false,
            variable_editor,
            design: None,
            design_words,
            design_hex,
            font_names: Vec::new(),
            design_clipboard: Vec::new(),
            design_template_name,
            dock_drag: None,
            viewport: gpui::size(gpui::px(1280.0), gpui::px(800.0)),
            editing_variable: None,
            media,
            document,
            settings,
            screen: Screen::Present,
            menu_open: false,
            selected_item: 0,
            last_live_item: None,
            add_part_open: false,
            lines_menu_open: false,
            loop_menu_open: false,
            box_menu: None,
            sound_menu: None,
            fader_drag: std::rc::Rc::default(),
            name_editor,
            words_editor,
            tags_editor,
            search_editor,
            show_library: false,
            show_media: false,
            library_kind: None,
            media_library,
            output_name_editor,
            renaming_output: None,
            library_tags_editor,
            editing_library_tags: None,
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
                m.replacement(cx).is_some(),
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
        if let (Some(cursor), Some(opened)) = (live_cursor, media.read(cx).replacement(cx)) {
            let document = self.document.clone();
            buttons = buttons.child(action_button(
                "set-background",
                "Keep on this slide",
                false,
                move |cx| {
                    document.update(cx, |d, cx| d.set_background(cursor, opened.clone(), cx));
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
            (None, true) => "Loading…".into(),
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
        self.viewport = window.viewport_size();
        self.follow_live(cx);
        let body = if self.document.read(cx).is_closed() {
            self.start_screen(cx).into_any_element()
        } else {
            match self.screen {
                Screen::Present => self.present(cx).into_any_element(),
                Screen::Prepare => self.prepare(cx).into_any_element(),
                Screen::Media => self.media_screen(cx).into_any_element(),
                Screen::Sound => self.sound_screen(cx).into_any_element(),
                Screen::Outputs => self.outputs_screen(cx).into_any_element(),
            }
        };
        if self.screen == Screen::Prepare {
            self.sync_editors(window, cx);
        }
        let root = div().track_focus(&self.focus);
        self.design_actions(root, cx)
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

/// Marks a thumbnail whose slide has a background: VIDEO, IMAGE or WEB.
pub(crate) fn video_tag(path: &str) -> Div {
    let label = if crate::media::is_image(path) {
        "IMAGE"
    } else if path.contains("://") || path.starts_with("data:") {
        "WEB"
    } else {
        "VIDEO"
    };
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
        .child(label)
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
