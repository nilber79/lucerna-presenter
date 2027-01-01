//! The operator window: a top bar with the presentation menu and the
//! screens (Present, Prepare, Media, Sound, Outputs). Present and Prepare
//! live in their own modules; the panels for media, sound and outputs are
//! here, carried over from the test panel until they get their own design.

use crate::language::{t, tf};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, Context, Div, ElementId, Entity, FocusHandle, FontWeight, Hsla, Image,
    ImageFormat, PathPromptOptions, SharedString, Subscription, Task, Window, div, prelude::*, px,
};
use lucerna_core::ItemId;
use lucerna_media::Meter;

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
    ui::UiState,
};

/// The operator's screens, one per tab in the top bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// Running the service.
    Present,
    /// Building the service order and songs.
    Prepare,
    /// What is shown: runs of show, presentations, Bibles and media.
    Library,
    /// What is set up once and used in every show: templates, stage
    /// layouts, overlays, timers, actions and more.
    Setup,
    /// The mixer.
    Sound,
    /// Displays and outputs.
    Outputs,
}

impl Screen {
    /// Every screen, in tab order.
    pub const ALL: [Screen; 6] = [
        Screen::Present,
        Screen::Prepare,
        Screen::Library,
        Screen::Setup,
        Screen::Sound,
        Screen::Outputs,
    ];

    /// The tab's name.
    pub fn label(self) -> &'static str {
        match self {
            Screen::Present => t("Present"),
            Screen::Prepare => t("Prepare"),
            Screen::Library => t("Library"),
            Screen::Setup => t("Setup"),
            Screen::Sound => t("Sound"),
            Screen::Outputs => t("Outputs"),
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
    /// Commands, TVs and projectors.
    pub(crate) equipment: Entity<crate::equipment::Equipment>,
    /// The sequences.
    pub(crate) sequences: Entity<crate::sequences::Sequences>,
    pub(crate) midi: crate::midi_part::Midi,
    /// The music layer.
    pub(crate) music: Entity<crate::music::Music>,
    opened: Instant,
    /// The click for the musicians.
    pub(crate) metronome: Entity<crate::metronome::Metronome>,
    /// The recorded times of slides.
    pub(crate) timing: Entity<crate::slide_timing::SlideTiming>,
    pub(crate) timecode: Entity<crate::timecode::TimecodeClock>,
    pub(crate) lights: Entity<crate::lights::Lights>,
    pub(crate) audience: Entity<crate::audience::Audience>,
    pub(crate) captions: Entity<crate::captions::LiveCaptions>,
    /// What was shown when.
    pub(crate) usage: Entity<crate::usage::Usage>,
    pub(crate) updates: Entity<crate::updates::Updates>,
    /// Where one thing of the library is edited on its own, and whether
    /// Prepare shows that instead of the run of show.
    pub(crate) bench: Entity<Document>,
    pub(crate) benching: bool,
    /// Whether Prepare shows the words instead of the design.
    pub(crate) words_mode: bool,
    /// What the interface remembers that isn't the show.
    pub(crate) ui: UiState,
    /// The display this window is on.
    home: Option<gpui::DisplayId>,
    mouse_guard: crate::pointer_guard::Guard,
    /// The search box of the switcher, the Library and the + menu.
    pub(crate) show_search: Entity<TextEditor>,
    /// What to look for in the box for finding a song.
    pub(crate) song_search: Entity<TextEditor>,
    /// What is looked for in Find media.
    pub(crate) online_search: Entity<TextEditor>,
    /// SongSelect, while it is open.
    pub(crate) sign_in: Option<crate::sign_in::SignIn>,
    /// The search box over the Bible in Present.
    pub(crate) passage_search: Entity<TextEditor>,
    /// The box for whatever name or value is being typed.
    pub(crate) field_editor: Entity<TextEditor>,
    /// Where the seek lines were last drawn.
    pub(crate) seek_lines: std::rc::Rc<
        std::cell::RefCell<std::collections::HashMap<&'static str, gpui::Bounds<gpui::Pixels>>>,
    >,
    /// The slide editor, while a slide is being designed.
    pub(crate) design: Option<crate::slide_editor::Design>,
    /// The box for typing a text box's words on the slide editor's canvas.
    pub(crate) design_words: Entity<TextEditor>,
    /// Slide elements copied in the slide editor.
    pub(crate) copied: crate::clipboard::Copied,
    /// The fonts this computer has, once the font list was opened.
    pub(crate) font_names: Vec<String>,
    /// The window's size when last drawn, for sizing the slide editor.
    pub(crate) viewport: gpui::Size<gpui::Pixels>,
    /// The dock edge being dragged, and its width so far.
    pub(crate) dock_drag: Option<crate::docks::DockDrag>,
    pub(crate) media: Entity<Media>,
    pub(crate) document: Entity<Document>,
    pub(crate) settings: Entity<AppSettings>,
    /// The symbol, for the dark theme and for the light one.
    pub(crate) logo: [Arc<Image>; 2],
    /// Focus for the window's root, so the file shortcuts (Ctrl+S and so
    /// on) reach this view. Main focuses it when the window opens.
    pub focus: FocusHandle,
    /// The screen on show.
    pub(crate) screen: Screen,
    /// The item whose slides Present shows and Prepare edits.
    pub(crate) selected_item: usize,
    /// The live item when last drawn, so the selection can follow the
    /// show into the next item.
    pub(crate) last_live_item: Option<usize>,
    /// How far the pictures of the outputs in Present have come in, and
    /// whether any of them moves now.
    pub(crate) previews: std::cell::RefCell<
        std::collections::HashMap<crate::outputs::OutputId, crate::output_window::Follower>,
    >,
    pub(crate) previews_moving: std::cell::Cell<bool>,
    /// Which monitor box's source list is open (`monitors::ADD` for the
    /// add-a-box list).
    pub(crate) box_menu: Option<usize>,
    /// Which list on the Sound screen is open.
    pub(crate) sound_menu: Option<crate::sound_screen::SoundMenu>,
    /// The Sound screen's right side.
    pub(crate) effects: crate::effects_panel::EffectsPanel,
    /// The Sound screen fader being dragged, by strip number.
    pub(crate) fader_drag: std::rc::Rc<std::cell::Cell<Option<crate::sound_screen::Grab>>>,
    /// Prepare's box for the selected item's words.
    pub(crate) words_editor: Entity<TextEditor>,
    /// What Prepare's left side shows.
    pub(crate) left_tab: crate::prepare::LeftTab,
    /// Prepare's box for a slide's stage notes, and the slide it holds.
    pub(crate) notes_editor: Entity<TextEditor>,
    pub(crate) notes_of: Option<(lucerna_core::Cursor, ItemId)>,
    /// Whether things don't snap while dragged on a slide.
    pub(crate) no_snapping: bool,
    /// The library list shows only presentations with this tag.
    pub(crate) library_tag: Option<String>,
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
    _observers: [Subscription; 32],
    _ticker: Task<()>,
    _clock: Task<()>,
}

/// How often the previews and meters move while something plays. The rest of
/// the window is only drawn again when it reads differently: drawing all of
/// it takes time that the outputs need.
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
    /// The music layer.
    pub music: Entity<crate::music::Music>,
    /// The click for the musicians.
    pub metronome: Entity<crate::metronome::Metronome>,
    /// The recorded times of slides.
    pub timing: Entity<crate::slide_timing::SlideTiming>,
    pub timecode: Entity<crate::timecode::TimecodeClock>,
    pub lights: Entity<crate::lights::Lights>,
    pub audience: Entity<crate::audience::Audience>,
    pub captions: Entity<crate::captions::LiveCaptions>,
    /// Commands, TVs and projectors.
    pub equipment: Entity<crate::equipment::Equipment>,
    /// The usage log.
    pub usage: Entity<crate::usage::Usage>,
    /// Newer versions.
    pub updates: Entity<crate::updates::Updates>,
}

impl OperatorWindow {
    /// Whether the Prepare screen is showing.
    pub(crate) fn screen_is_prepare(&self) -> bool {
        matches!(self.screen, Screen::Prepare)
    }

    /// Creates the view, redrawing when live state or outputs change.
    pub fn new(parts: Parts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Parts {
            live,
            outputs,
            media,
            document,
            settings,
            remote,
            timers,
            sequences,
            equipment,
            music,
            metronome,
            timing,
            timecode,
            lights,
            audience,
            captions,
            usage,
            updates,
        } = parts;
        let focus = cx.focus_handle();
        let words_editor = cx.new(|cx| {
            TextEditor::multiline("", "Type or paste the words here", cx)
                .spelled()
                .return_focus_to(focus.clone())
        });
        let notes_editor = cx.new(|cx| {
            TextEditor::multiline("", "Only the stage sees these", cx)
                .spelled()
                .return_focus_to(focus.clone())
        });
        let media_library = cx.new(|_| MediaLibrary::new());
        let design_words = cx.new(|cx| {
            TextEditor::multiline("", "Words", cx)
                .spelled()
                .return_focus_to(focus.clone())
        });
        let show_search = cx.new(|cx| {
            TextEditor::single_line("", "Search", cx)
                .return_focus_to(focus.clone())
                .over_a_list()
        });
        let song_search = cx.new(|cx| {
            TextEditor::single_line("", "A title, or some of the words", cx)
                .return_focus_to(focus.clone())
                .staying()
                .over_a_list()
        });
        let online_search = cx.new(|cx| {
            TextEditor::single_line("", "Search", cx)
                .return_focus_to(focus.clone())
                .staying()
        });
        let passage_search = cx.new(|cx| {
            TextEditor::single_line("", "John 3 16, or words from a verse", cx)
                .return_focus_to(focus.clone())
                .over_a_list()
                .staying()
        });
        let field_editor =
            cx.new(|cx| TextEditor::single_line("", "", cx).return_focus_to(focus.clone()));
        let bench = cx.new(|cx| Document::for_bench(settings.clone(), cx));
        let observers = [
            // "Same as the computer" follows it.
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            cx.observe(&live, |_, _, cx| cx.notify()),
            cx.observe(&outputs, |this, _, cx| {
                this.guard_mouse(cx);
                cx.notify()
            }),
            cx.observe(&media, |_, _, cx| cx.notify()),
            cx.observe(&document, |_, _, cx| cx.notify()),
            cx.observe(&settings, |this, _, cx| {
                this.follow_midi(cx);
                this.guard_mouse(cx);
                cx.notify()
            }),
            cx.subscribe(&words_editor, |this, _, event, cx| {
                this.words_event(*event, cx)
            }),
            cx.observe(&media_library, |this, _, cx| {
                // More files may have been found since the list was opened.
                if matches!(
                    this.ui.popover,
                    Some(crate::ui::Popover::Search | crate::ui::Popover::AddRow)
                ) {
                    this.read_media_names(cx);
                }
                cx.notify();
            }),
            cx.observe(&remote, |_, _, cx| cx.notify()),
            cx.observe(&timers, |_, _, cx| cx.notify()),
            cx.observe(&sequences, |_, _, cx| cx.notify()),
            cx.subscribe(&notes_editor, |this, _, event, cx| {
                if *event != crate::text_edit::EditorEvent::Changed {
                    this.commit_notes(cx);
                }
            }),
            cx.subscribe(&design_words, |this, editor, event, cx| {
                this.spelling_event(&editor, *event, cx)
            }),
            cx.subscribe(&words_editor, |this, editor, event, cx| {
                this.spelling_event(&editor, *event, cx)
            }),
            cx.subscribe(&notes_editor, |this, editor, event, cx| {
                this.spelling_event(&editor, *event, cx)
            }),
            cx.subscribe(&design_words, |this, _, event, cx| {
                this.design_words_event(*event, cx)
            }),
            cx.subscribe_in(
                &field_editor,
                window,
                |this, _, event, window, cx| match *event {
                    crate::text_edit::EditorEvent::Tab(forward) => {
                        this.tab_field(forward, window, cx)
                    }
                    event => this.field_event(event, cx),
                },
            ),
            cx.subscribe(&show_search, |this, _, event, cx| {
                this.search_event(*event, cx)
            }),
            cx.subscribe(&song_search, |this, _, event, cx| {
                this.find_song_event(*event, cx)
            }),
            cx.subscribe(&online_search, |this, _, event, cx| {
                this.find_media_event(*event, cx)
            }),
            cx.subscribe(&passage_search, |this, _, event, cx| {
                this.scripture_event(*event, cx)
            }),
            cx.observe(&bench, |_, _, cx| cx.notify()),
            cx.observe(&music, |_, _, cx| cx.notify()),
            cx.observe(&metronome, |_, _, cx| cx.notify()),
            cx.observe(&timing, |_, _, cx| cx.notify()),
            cx.observe(&timecode, |_, _, cx| cx.notify()),
            cx.observe(&lights, |_, _, cx| cx.notify()),
            cx.observe(&audience, |_, _, cx| cx.notify()),
            cx.observe(&captions, |_, _, cx| cx.notify()),
            cx.observe(&equipment, |this, _, cx| {
                this.take_companion_values(cx);
                cx.notify()
            }),
            cx.observe(&usage, |_, _, cx| cx.notify()),
            cx.observe(&updates, |_, _, cx| cx.notify()),
        ];
        let ticker = cx.spawn_in(window, async move |this, cx| {
            let mut shown = None;
            let mut timed = Instant::now();
            loop {
                cx.background_executor().timer(PREVIEW_INTERVAL).await;
                let alive = this.update_in(cx, |this, window, cx| {
                    if timed.elapsed() >= Duration::from_secs(1) {
                        timed = Instant::now();
                        let took = window.take_timings();
                        this.media
                            .update(cx, |m, _| m.window_took(t("Operator window"), took));
                    }
                    let playing = this.playing(cx);
                    if shown.as_ref() != Some(&playing) {
                        shown = Some(playing);
                        cx.notify();
                        return;
                    }
                    if this.media.read(cx).animating()
                        && let Some(frame) = this.media.update(cx, |media, _| media.frame())
                    {
                        window.swap_frame(&frame);
                    }
                    if this.media.read(cx).sound_moving() {
                        window.repaint_live(cx);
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
        let me = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = me.update(cx, |this, cx| this.follow_midi(cx));
        });
        Self {
            opened: Instant::now(),
            live,
            outputs,
            remote,
            timers,
            sequences,
            midi: Default::default(),
            equipment,
            music,
            metronome,
            timing,
            timecode,
            lights,
            audience,
            captions,
            usage,
            updates,
            bench,
            benching: false,
            words_mode: false,
            ui: UiState::default(),
            home: None,
            mouse_guard: Default::default(),
            show_search,
            song_search,
            online_search,
            passage_search,
            sign_in: None,
            field_editor,
            seek_lines: std::rc::Rc::default(),
            design: None,
            design_words,
            font_names: Vec::new(),
            copied: Default::default(),
            dock_drag: None,
            viewport: gpui::size(gpui::px(1280.0), gpui::px(800.0)),
            media,
            document,
            settings,
            screen: Screen::Present,
            selected_item: 0,
            last_live_item: None,
            previews: Default::default(),
            previews_moving: Default::default(),
            box_menu: None,
            sound_menu: None,
            effects: Default::default(),
            fader_drag: std::rc::Rc::default(),
            words_editor,
            library_kind: None,
            library_tag: None,
            left_tab: crate::prepare::LeftTab::default(),
            notes_editor,
            notes_of: None,
            no_snapping: false,
            media_library,
            editing_item: None,
            words_pending: false,
            _ticker: ticker,
            _clock: clock,
            logo: [
                include_bytes!("../assets/lucerna-symbol.svg").to_vec(),
                include_bytes!("../assets/lucerna-symbol-light.svg").to_vec(),
            ]
            .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Svg, bytes))),
            focus,
            _observers: observers,
        }
    }

    /// Keeps the mouse off the displays with an output that is on, if the
    /// operator wants that.
    fn guard_mouse(&mut self, cx: &mut Context<Self>) {
        let rules = self
            .home
            .filter(|_| self.settings.read(cx).get().keep_mouse_off)
            .and_then(|home| self.outputs.read(cx).mouse_rules(home));
        self.mouse_guard.follow(rules);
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
            t("Open video…"),
            false,
            {
                let media = media.clone();
                move |cx| open_video(media.clone(), cx)
            },
        ));
        #[cfg(feature = "web")]
        {
            buttons = buttons.child(action_button(
                "web-from-clipboard",
                t("Show copied web address"),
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
        let live_cursor = snapshot.shown_cursor();
        let live_background = snapshot
            .current_slide()
            .and_then(|slide| slide.background.clone());
        if let (Some(cursor), Some(opened)) = (live_cursor, media.read(cx).replacement(cx)) {
            let document = self.document.clone();
            buttons = buttons.child(action_button(
                "set-background",
                t("Keep on this slide"),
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
                t("Remove from this slide"),
                false,
                move |cx| document.update(cx, |d, cx| d.remove_background(cursor, cx)),
            ));
        }
        buttons = buttons
            .child(action_button("overlay", t("Measurements (F9)"), overlay, {
                let media = media.clone();
                move |cx| media.update(cx, |m, cx| m.toggle_overlay(cx))
            }))
            .child(action_button(
                "copy-measurements",
                t("Copy measurements"),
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
            (Some(path), true) => tf("Behind every slide: {}", &[&short(path)]),
            (Some(path), false) => tf("Playing: {}", &[&short(path)]),
            (None, true) => t("Loading…").into(),
            (None, false) => t("No video on the live slide").into(),
        };
        let mut col = section(t("Video")).child(buttons).child(
            div()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .child(status),
        );
        if let Some(error) = error {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::soft_gold())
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

    /// How videos play now, over this window while F9 is on: the outputs
    /// may keep the mouse away.
    fn numbers_layer(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.media.read(cx).overlay() {
            return None;
        }
        let lines = self.media.update(cx, |m, _| m.measurements());
        let text = lines.join("\n");
        let close = self.media.clone();
        Some(
            crate::ui::float()
                .bottom(px(44.0))
                .right(px(12.0))
                .w(px(430.0))
                .p_3()
                .flex()
                .flex_col()
                .gap_1()
                .occlude()
                .child(crate::ui::heading(t("How the video plays (F9)")))
                .children(
                    lines
                        .into_iter()
                        .map(|line| div().text_size(px(12.0)).child(line)),
                )
                .child(
                    div()
                        .pt_2()
                        .flex()
                        .gap_2()
                        .child(
                            crate::ui::push_button("numbers-copy", Some("copy"), t("Copy"), true)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        text.clone(),
                                    ));
                                    this.document.update(cx, |d, cx| {
                                        d.tell(t("Copied. Paste it where you need it.").into(), cx)
                                    });
                                })),
                        )
                        .child(
                            crate::ui::push_button("numbers-close", None, t("Close"), false)
                                .on_click(move |_, _, cx| {
                                    close.update(cx, |m, cx| m.toggle_overlay(cx))
                                }),
                        ),
                ),
        )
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
        let mut col = section(t("Displays")).child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme::slate())
                        .child(t("Sizes are in scaled pixels")),
                )
                .child(action_button(
                    "copy-log",
                    t("Copy list and log"),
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
                .child(t("Event log")),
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
        window.set_window_title(&tf(
            "{} \u{2014} Lucerna Presenter",
            &[&self.document.read(cx).display_name()],
        ));
        self.viewport = window.viewport_size();
        self.follow_theme(window, cx);
        self.keep_to_rights(cx);
        self.keep_grid(cx);
        self.follow_live(cx);
        self.previews_moving.set(false);
        self.ui.fields.borrow_mut().clear();
        self.ui.numbers.borrow_mut().clear();
        crate::scrollbar::begin();
        let home = window.display(cx).map(|d| d.id());
        if home != self.home {
            self.home = home;
            self.guard_mouse(cx);
        }
        self.ui.scripture = self.ui.scripture.filter(|on| *on == self.screen);
        if self.screen != Screen::Present {
            // Coming back to Present shows what is up, not how it came.
            self.previews.borrow_mut().clear();
        }
        if self.screen == Screen::Prepare {
            self.sync_editors(window, cx);
        }
        let body = if self.screen == Screen::Present && self.document.read(cx).is_closed() {
            self.start_screen(cx).into_any_element()
        } else {
            match self.screen {
                Screen::Present => self.present(cx).into_any_element(),
                Screen::Prepare => self.prepare(cx).into_any_element(),
                Screen::Library | Screen::Setup | Screen::Outputs => {
                    self.library_screen(window, cx).into_any_element()
                }
                Screen::Sound => self.sound_screen(cx).into_any_element(),
            }
        };
        if self.previews_moving.get() {
            window.request_animation_frame();
        }
        let root = div().track_focus(&self.focus);
        self.design_actions(root, cx)
            // A click anywhere but a text box gives the keyboard back to the
            // show keys. Text boxes stop the click before it gets here.
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.stop_listening(cx);
                    if !window.default_prevented() && !this.focus.is_focused(window) {
                        window.focus(&this.focus, cx);
                    }
                }),
            )
            // While a shortcut is being set, its keys come here.
            .capture_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                if this.take_keys(&e.keystroke, cx) {
                    cx.stop_propagation();
                }
            }))
            // Escape closes what is open, wherever the keyboard is.
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape"
                    && (this.ui.context.take().is_some()
                        || this.ui.slide_menu.take().is_some()
                        || this.ui.popover.take().is_some()
                        || this.ui.scripture.take().is_some())
                {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .on_action(
                cx.listener(|this, _: &crate::shortcuts::QuickSearch, window, cx| {
                    this.open_search(window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::shortcuts::FindPassage, window, cx| {
                    this.open_scripture(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &NewFile, window, cx| this.new_show(window, cx)))
            .on_action(cx.listener(|this, _: &OpenFile, window, cx| this.open_switcher(window, cx)))
            .on_action(cx.listener(|this, _: &SaveFile, _, cx| {
                this.finish_typing(cx);
                this.work().clone().update(cx, |d, cx| d.flush(cx));
            }))
            .on_action(cx.listener(|this, _: &SaveFileAs, _, cx| {
                file_actions::save_as(this.document.clone(), cx)
            }))
            .on_action(cx.listener(|this, _: &CloseFile, _, cx| {
                this.finish_typing(cx);
                this.document.update(cx, |d, cx| d.close(cx));
            }))
            .bg(theme::midnight_navy())
            .font_family(theme::FONT)
            .text_size(px(14.0))
            .text_color(theme::soft_white())
            .child(self.top_bar(cx))
            .child(div().flex_1().min_h_0().flex().flex_col().child(body))
            .child(crate::scrollbar::bars())
            .children(self.ui.scripture.map(|_| self.scripture_popover(cx)))
            .children(self.popover_layer(cx))
            .children(self.numbers_layer(cx))
            .children(self.context_layer(cx))
            .children(self.slide_menu_layer(cx))
            .children(self.sign_in_layer(cx))
    }
}

/// What the operator window says about what plays.
#[derive(PartialEq)]
struct Playing {
    background: Option<crate::media::BackgroundStatus>,
    music: Option<crate::music::MusicStatus>,
    state: Option<lucerna_media::PlayerState>,
    /// The size of its picture, once there is one.
    picture: Option<gpui::Size<gpui::DevicePixels>>,
    error: Option<String>,
    /// How much an effect turns the sound down, while its settings are open.
    turned_down: Option<i32>,
    /// Counts up twice a second while the F9 numbers are shown.
    numbers: Option<u128>,
}

impl OperatorWindow {
    /// What the window says about what plays, times in whole seconds.
    fn playing(&self, cx: &mut Context<Self>) -> Playing {
        fn whole(time: &mut Duration) {
            *time = Duration::from_secs(time.as_secs());
        }
        let picture = self.media.update(cx, |media, _| media.frame());
        let media = self.media.read(cx);
        let mut background = media.background_status(cx);
        if let Some(at) = background.as_mut().and_then(|b| b.at.as_mut()) {
            whole(at);
        }
        let mut music = self.music.read(cx).status();
        if let Some(music) = &mut music {
            whole(&mut music.at);
        }
        Playing {
            background,
            music,
            state: media.state(),
            picture: picture.map(|frame| frame.size()),
            error: media.last_error(),
            turned_down: self
                .effects
                .channel
                .filter(|_| self.screen == Screen::Sound)
                .zip(media.mixer())
                .map(|(channel, mixer)| (mixer.turned_down(channel.meter()) * 10.0) as i32),
            numbers: media
                .overlay()
                .then(|| self.opened.elapsed().as_millis() / 500),
        }
    }

    /// Selects the live item when the show moves into another item, so
    /// Present follows the service.
    fn follow_live(&mut self, cx: &Context<Self>) {
        let live_item = self.live.read(cx).snapshot().shown_cursor().map(|c| c.item);
        if live_item != self.last_live_item {
            if let Some(item) = live_item {
                self.selected_item = item;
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
        t("built-in web page").into()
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
        prompt: Some(t("Play behind slides").into()),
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

/// How high a level meter's bar is, from −60 dB (0) to 0 dB (1), and its
/// color: gold from −18 dB, red from −6 dB.
fn level(peak: Option<f64>) -> (f32, gpui::Hsla) {
    let peak = peak.unwrap_or(f64::NEG_INFINITY);
    let color = if peak > -6.0 {
        gpui::hsla(0.0, 0.75, 0.55, 1.0)
    } else if peak > -18.0 {
        theme::warm_gold()
    } else {
        theme::meter_green()
    };
    (((peak + 60.0) / 60.0).clamp(0.0, 1.0) as f32, color)
}

/// A level meter: how loud the newest sound was. It moves without the
/// window being drawn again.
pub(crate) fn meter(media: &Entity<Media>, of: Meter, width: f32, height: f32) -> Div {
    let media = media.clone();
    let bar = gpui::canvas(
        |_, _, _| {},
        move |whole, (), window, _| {
            window.paint_live_box(whole, gpui::Corners::all(px(3.0)), move |cx| {
                let peak = media.read(cx).mixer().and_then(|mixer| mixer.peak(of));
                let (fill, color) = level(peak);
                let mut bar = whole;
                if whole.size.height > whole.size.width {
                    bar.size.height *= fill;
                    bar.origin.y += whole.size.height - bar.size.height;
                } else {
                    bar.size.width *= fill;
                }
                (bar, color)
            });
        },
    );
    div()
        .w(px(width))
        .h(px(height))
        .rounded_sm()
        .bg(theme::midnight_navy())
        .child(bar.size_full())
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
        .text_color(theme::soft_gold())
        .child(text.to_string())
}

/// A tag in the corner of a slide's picture.
pub(crate) fn media_tag() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.0))
        .px_1()
        .rounded_sm()
        .bg(theme::warm_gold())
        .text_color(theme::ink())
        .text_size(px(10.0))
        .font_weight(FontWeight::SEMIBOLD)
}

/// Says what is behind a slide: VIDEO, IMAGE or WEB.
pub(crate) fn video_tag(path: &str) -> gpui::Stateful<Div> {
    let label = if crate::media::is_image(path) {
        t("IMAGE")
    } else if path.starts_with(lucerna_media::CAMERA) {
        t("CAMERA")
    } else if path.starts_with(crate::media::SCREEN) {
        t("SCREEN")
    } else if path.contains("://") || path.starts_with("data:") {
        crate::web_pages::tag(path)
    } else {
        t("VIDEO")
    };
    let name = crate::background_bar::media_name(path);
    media_tag()
        .id("background-tag")
        .tooltip(move |_, cx| crate::present::tooltip_view(name.clone(), cx))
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

pub(crate) fn button(
    id: ElementId,
    label: SharedString,
    highlighted: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let (bg, fg, border): (Hsla, Hsla, Hsla) = if highlighted {
        (theme::warm_gold(), theme::ink(), theme::warm_gold())
    } else {
        (theme::raised(), theme::soft_white(), theme::line_strong())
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
        .hover(move |style| {
            style.border_color(if highlighted {
                theme::soft_gold()
            } else {
                theme::mist()
            })
        })
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(label)
        .into_any_element()
}
