//! Lucerna Presenter desktop app (milestone M3 spike).
//!
//! Opens the operator window, lets the operator put an audience output and a
//! stage output on chosen displays, and drives them from the core engine.
//! Closing the operator window quits the app and closes every output.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod audience;
mod demo;
mod fonts;
mod live;
mod media;
mod operator;
mod outputs;
#[cfg(windows)]
mod platform_windows;
mod slide;
mod stage;
mod theme;

use gpui::{
    App, Bounds, KeyBinding, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, actions,
    prelude::*, px, size,
};
use lucerna_core::Command;

use crate::{live::Live, media::Media, operator::OperatorWindow, outputs::Outputs};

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
        /// Go live from the first slide.
        GoLive,
        /// Show or hide the measurement overlay.
        ToggleMeasurements,
    ]
);

fn main() {
    // Chromium starts its helper processes by running this program again;
    // they must do their work and exit before any of the app starts.
    #[cfg(all(feature = "web", not(target_os = "macos")))]
    if let Some(code) = lucerna_media::web::run_helper_process() {
        std::process::exit(code);
    }
    gpui_platform::application().run(|cx: &mut App| {
        if let Err(error) = fonts::load(cx) {
            eprintln!("Could not load the bundled fonts, using the system font: {error}");
        }
        cx.set_quit_mode(QuitMode::Explicit);

        let live = cx.new(|_| Live::new(demo::presentation()));
        let media = cx.new(|cx| Media::new(live.clone(), cx));
        let outputs = cx.new(|cx| Outputs::new(live.clone(), media.clone(), cx));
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
            window.on_window_should_close(cx, |_, cx| {
                cx.quit();
                true
            });
            cx.new(|cx| OperatorWindow::new(operator_live, operator_outputs, operator_media, cx))
        })
        .detach();
        cx.activate(true);
    });
}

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
    ]);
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
    cx.on_action(move |_: &GoLive, cx| {
        l.update(cx, |l, cx| {
            if !l.snapshot().is_live() {
                l.apply(Command::GoLive(None), cx);
            }
        })
    });
}
