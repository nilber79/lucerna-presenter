//! Lucerna Presenter desktop app.
//!
//! Opens the operator window, lets the operator put an audience output and a
//! stage output on chosen displays, and drives them from the core engine.
//! Closing the operator window quits the app and closes every output.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod actions_screen;
mod background_bar;
mod demo;
mod design_pages;
mod designer;
mod docks;
mod document;
mod file_actions;
mod folders;
mod fonts;
mod icons;
mod imports;
mod layout_view;
mod layouts;
mod library_lists;
mod library_screen;
mod live;
mod media;
mod media_library;
mod messages;
mod monitors;
mod music;
mod operator;
mod output_window;
mod outputs;
mod outputs_screen;
mod picture_watch;
mod pictures;
#[cfg(windows)]
mod platform_windows;
mod prepare;
mod present;
mod remote;
mod run_list;
mod sequences;
mod settings;
mod shell;
mod slide;
mod slide_editor;
mod sound_screen;
mod text_edit;
mod theme;
mod timers;
mod ui;
mod variables;

use gpui::{
    App, Bounds, KeyBinding, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, actions,
    prelude::*, px, size,
};
use lucerna_core::Command;

use crate::{
    document::Document, live::Live, media::Media, operator::OperatorWindow, outputs::Outputs,
    settings::AppSettings,
};

actions!(
    lucerna,
    [
        /// Show the next slide.
        Next,
        /// Show the previous slide.
        Previous,
        /// Take the slide off the audience output.
        ClearSlide,
        /// Turn the audience output black, or back on.
        ToggleBlank,
        /// Show the slide in Preview (going live if needed).
        GoLive,
        /// Show or hide the measurement overlay.
        ToggleMeasurements,
        /// Start a new presentation.
        NewFile,
        /// Open a presentation file.
        OpenFile,
        /// Save the presentation.
        SaveFile,
        /// Save the presentation to a new file.
        SaveFileAs,
        /// Close the presentation.
        CloseFile,
    ]
);

fn main() {
    // Chromium starts its helper processes by running this program again;
    // they must do their work and exit before any of the app starts.
    #[cfg(all(feature = "web", not(target_os = "macos")))]
    if let Some(code) = lucerna_media::web::run_helper_process() {
        std::process::exit(code);
    }
    gpui_platform::application()
        .with_assets(icons::Assets)
        .run(|cx: &mut App| {
            if let Err(error) = fonts::load(cx) {
                eprintln!("Could not load the bundled fonts, using the system font: {error}");
            }
            cx.set_quit_mode(QuitMode::Explicit);

            layouts::load(cx);
            let settings = cx.new(|_| AppSettings::load());
            let presentation = demo::presentation();
            let live = cx.new(|_| Live::new(presentation.clone()));
            let document =
                cx.new(|cx| Document::new(live.clone(), settings.clone(), presentation, cx));
            let media = cx.new(|cx| Media::new(live.clone(), settings.clone(), cx));
            picture_watch::start(document.clone(), live.clone(), cx);
            variables::load(&live, &settings, cx);
            let timers = cx.new(|cx| timers::Timers::new(settings.clone(), cx));
            let outputs = cx.new(|cx| {
                Outputs::new(
                    live.clone(),
                    media.clone(),
                    settings.clone(),
                    timers.clone(),
                    cx,
                )
            });
            let music = cx.new(|cx| music::Music::new(media.clone(), settings.clone(), cx));
            let sequences = cx.new(|cx| {
                sequences::Sequences::new(
                    sequences::Doers {
                        live: live.clone(),
                        media: media.clone(),
                        timers: timers.clone(),
                        settings: settings.clone(),
                        music: music.clone(),
                        outputs: outputs.clone(),
                        document: document.clone(),
                    },
                    cx,
                )
            });
            let remote = cx.new(|cx| {
                remote::Remote::new(
                    live.clone(),
                    media.clone(),
                    settings.clone(),
                    timers.clone(),
                    cx,
                )
            });
            bind_keys(cx, &live, &media);

            let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Lucerna Presenter".into()),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(960.0), px(600.0))),
                app_id: Some("lucerna-presenter".into()),
                ..Default::default()
            };
            let operator_live = live.clone();
            let operator_outputs = outputs.clone();
            let operator_media = media.clone();
            cx.open_window(options, move |window, cx| {
                let closing = document.clone();
                window.on_window_should_close(cx, move |window, cx| {
                    closing.update(cx, |d, cx| d.flush(cx));
                    if closing.read(cx).dirty() {
                        file_actions::save_then(closing.clone(), window, cx, |cx| cx.quit());
                        false
                    } else {
                        cx.quit();
                        true
                    }
                });
                let recovering = document.clone();
                window.defer(cx, move |window, cx| {
                    file_actions::offer_recovery(recovering, window, cx)
                });
                let view = cx.new(|cx| {
                    OperatorWindow::new(
                        operator::Parts {
                            live: operator_live,
                            outputs: operator_outputs,
                            media: operator_media,
                            document,
                            settings,
                            remote,
                            timers,
                            sequences,
                            music,
                        },
                        cx,
                    )
                });
                let focus = view.read(cx).focus.clone();
                window.focus(&focus, cx);
                view
            })
            .detach();
            cx.activate(true);
        });
}

/// The modifier for file shortcuts: Command on macOS, Ctrl elsewhere.
/// New, Open, Save, Save as and Close: Cmd on macOS, Ctrl elsewhere.
#[cfg(target_os = "macos")]
const FILE_KEYS: [&str; 5] = ["cmd-n", "cmd-o", "cmd-s", "cmd-shift-s", "cmd-w"];
#[cfg(not(target_os = "macos"))]
const FILE_KEYS: [&str; 5] = ["ctrl-n", "ctrl-o", "ctrl-s", "ctrl-shift-s", "ctrl-w"];

/// Keys work in every window, so a click on an output can't take the
/// controls away from the operator.
fn bind_keys(cx: &mut App, live: &gpui::Entity<Live>, media: &gpui::Entity<Media>) {
    cx.bind_keys([
        KeyBinding::new("right", Next, None),
        KeyBinding::new("down", Next, None),
        KeyBinding::new("space", Next, None),
        KeyBinding::new("pagedown", Next, None),
        KeyBinding::new("left", Previous, None),
        KeyBinding::new("up", Previous, None),
        KeyBinding::new("pageup", Previous, None),
        KeyBinding::new("c", ClearSlide, None),
        KeyBinding::new("b", ToggleBlank, None),
        KeyBinding::new("enter", GoLive, None),
        KeyBinding::new("f9", ToggleMeasurements, None),
        KeyBinding::new(FILE_KEYS[0], NewFile, None),
        KeyBinding::new(FILE_KEYS[1], OpenFile, None),
        KeyBinding::new(FILE_KEYS[2], SaveFile, None),
        KeyBinding::new(FILE_KEYS[3], SaveFileAs, None),
        KeyBinding::new(FILE_KEYS[4], CloseFile, None),
    ]);
    // After the show keys: a binding without a context counts as deep as
    // the focused element, so on a tie the later binding wins, and inside a
    // text box the box's keys must.
    text_edit::bind_keys(cx);
    slide_editor::bind_keys(cx);
    let m = media.clone();
    cx.on_action(move |_: &ToggleMeasurements, cx| m.update(cx, |m, cx| m.toggle_overlay(cx)));
    let l = live.clone();
    cx.on_action(move |_: &Next, cx| l.update(cx, |l, cx| l.apply(Command::Next, cx)));
    let l = live.clone();
    cx.on_action(move |_: &Previous, cx| l.update(cx, |l, cx| l.apply(Command::Previous, cx)));
    let l = live.clone();
    cx.on_action(move |_: &ClearSlide, cx| l.update(cx, |l, cx| l.apply(Command::ClearSlide, cx)));
    let l = live.clone();
    cx.on_action(move |_: &ToggleBlank, cx| l.update(cx, |l, cx| l.toggle_blank(cx)));
    let l = live.clone();
    cx.on_action(move |_: &GoLive, cx| l.update(cx, |l, cx| l.take(cx)));
}
