//! Lucerna Presenter desktop app.
//!
//! Opens the operator window, lets the operator put an audience output and a
//! stage output on chosen displays, and drives them from the core engine.
//! Closing the operator window quits the app and closes every output.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod actions_screen;
mod appearance;
mod arrange;
mod audience;
mod audience_page;
mod background_bar;
mod bar_plan;
mod calendar;
mod calendar_page;
mod captions;
mod chord_view;
mod chords_part;
mod clipboard;
mod commands_page;
mod companion_part;
mod crash;
mod data_page;
mod decklink;
mod demo;
mod design_pages;
mod designer;
mod docks;
mod document;
mod draw_page;
mod editor_menu;
mod effects_panel;
mod equipment;
mod export;
mod feed;
mod fetch;
mod file_actions;
mod files_page;
mod find_lessons;
mod find_media;
mod find_song;
mod folders;
mod fonts;
mod guides;
mod icons;
mod imports;
mod language;
mod layout_view;
mod layouts;
mod library_lists;
mod library_screen;
mod lights;
mod live;
mod looks_page;
mod marks;
mod matte;
mod media;
mod media_folders;
mod media_library;
mod messages;
mod metronome;
mod midi_part;
mod monitors;
mod music;
mod ndi;
mod new_font;
mod omt;
mod operator;
mod output_window;
mod outputs;
mod outputs_screen;
mod overlay_pages;
mod overlays;
mod paper;
mod pdf;
mod picture_watch;
mod pictures;
mod planning;
mod planning_box;
#[cfg(windows)]
mod platform_windows;
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
mod pointer_guard;
mod prepare;
mod present;
mod profiles;
mod remote;
mod replace_page;
mod ribbon;
mod run_list;
mod scripture;
mod scripture_page;
mod scrollbar;
mod search;
mod sequences;
mod session;
mod settings;
mod sheets;
mod shell;
mod shortcuts;
mod sign_in;
mod slices;
mod slices_page;
mod slices_view;
mod slide;
mod slide_editor;
mod slide_menu;
mod slide_timing;
mod slide_views;
mod song_details;
mod sound_pads;
mod sound_screen;
mod speaker;
mod spelling;
mod table_edit;
mod text_edit;
mod theme;
mod timecode;
mod timers;
mod timing_strip;
mod toolbar;
mod turned;
mod tvs_part;
mod ui;
mod updates;
mod usage;
mod variable_list;
mod variables;
mod video;
mod visual_effects;
mod watchdog;
mod weather;
mod web_check;
mod web_pages;

use crate::language::tf;
use gpui::{
    App, Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, actions, prelude::*, px,
    size,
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

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    platform_windows::mark_running();
    // Chromium starts its helper processes by running this program again;
    // they must do their work and exit before any of the app starts.
    #[cfg(feature = "web")]
    if let Some(code) = lucerna_media::web::run_helper_process() {
        std::process::exit(code);
    }
    if watchdog::is_watcher()
        && let Some(code) = watchdog::watch()
    {
        return code;
    }
    watchdog::begin();
    crash::keep_reports();
    #[cfg(feature = "web")]
    lucerna_media::web::set_profile_folder(folders::web_profile());
    gpui_platform::application()
        .with_assets(icons::Assets)
        .run(|cx: &mut App| {
            if let Err(error) = fonts::load(cx) {
                eprintln!("Could not load the bundled fonts, using the system font: {error}");
            }
            turned::get_ready(cx);
            cx.set_quit_mode(QuitMode::Explicit);

            let settings = cx.new(|_| AppSettings::load());
            language::choose(settings.read(cx).get().language.as_deref());
            folders::keep_in(settings.read(cx).get().files_folder.clone());
            spelling::turn(!settings.read(cx).get().no_spell_check);
            layouts::load(cx);
            chords_part::follow(&settings, cx);
            overlays::load(&settings, cx);
            scripture::start(&settings, cx);
            let presentation = demo::presentation();
            let live = cx.new(|_| Live::new(presentation.clone()));
            let document =
                cx.new(|cx| Document::new(live.clone(), settings.clone(), presentation, cx));
            let media = cx.new(|cx| Media::new(live.clone(), settings.clone(), cx));
            picture_watch::start(document.clone(), live.clone(), cx);
            variables::load(&live, &settings, cx);
            sheets::start(cx);
            weather::follow(&live, &settings, cx);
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
            let metronome = cx.new(|cx| {
                metronome::Metronome::new(media.clone(), live.clone(), settings.clone(), cx)
            });
            variables::follow_music(&music, &live, &settings, cx);
            variables::follow_times(&media, &music, &live, cx);
            let equipment = cx.new(|cx| {
                equipment::Equipment::new(live.clone(), settings.clone(), document.clone(), cx)
            });
            let timecode = cx.new(|cx| timecode::TimecodeClock::new(settings.clone(), cx));
            let lights = cx.new(|cx| lights::Lights::new(settings.clone(), cx));
            let audience =
                cx.new(|cx| audience::Audience::new(live.clone(), settings.clone(), cx));
            let captions =
                cx.new(|cx| captions::LiveCaptions::new(live.clone(), settings.clone(), cx));
            let sequences = cx.new(|cx| {
                sequences::Sequences::new(
                    sequences::Doers {
                        live: live.clone(),
                        media: media.clone(),
                        timers: timers.clone(),
                        settings: settings.clone(),
                        music: music.clone(),
                        metronome: metronome.clone(),
                        outputs: outputs.clone(),
                        document: document.clone(),
                        equipment: equipment.clone(),
                        timecode: timecode.clone(),
                        lights: lights.clone(),
                        audience: audience.clone(),
                        captions: captions.clone(),
                    },
                    cx,
                )
            });
            let timing = cx.new(|cx| {
                slide_timing::SlideTiming::new(
                    live.clone(),
                    media.clone(),
                    music.clone(),
                    document.clone(),
                    timecode.clone(),
                    cx,
                )
            });
            let remote = cx.new(|cx| {
                remote::Remote::new(
                    live.clone(),
                    media.clone(),
                    settings.clone(),
                    timers.clone(),
                    sequences.clone(),
                    outputs.clone(),
                    cx,
                )
            });
            let usage =
                cx.new(|cx| usage::Usage::new(live.clone(), outputs.clone(), document.clone(), cx));
            let updates = cx.new(|cx| updates::Updates::new(settings.clone(), cx));
            let own = settings.read(cx).get().clone();
            shortcuts::bind_all(&own, cx);
            on_keys(cx, &live, &media, &sequences);
            watchdog::report(cx);
            let parts = session::Parts {
                live: live.clone(),
                media: media.clone(),
                outputs: outputs.clone(),
                timers: timers.clone(),
                document: document.clone(),
            };
            let back = watchdog::started_again() && session::put_back(&parts, cx);
            if back {
                sequences.update(cx, |s, cx| s.carry_on(cx));
                document.update(cx, |d, cx| {
                    let report = crash::newest().map_or(String::new(), |r| {
                        tf(" What went wrong is in {}.", &[&r.display()])
                    });
                    d.tell(
                        tf("Lucerna stopped working and started again. Everything is back as it was.{report}", &[&report]),
                        cx,
                    )
                });
            }
            session::keep(parts, cx).detach();
            web_check::run_if_asked(cx);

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
                // Put back after a crash: the show is open already.
                if !back {
                    window.defer(cx, move |window, cx| {
                        file_actions::offer_recovery(recovering, window, cx)
                    });
                }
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
                        },
                        window,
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
    std::process::ExitCode::SUCCESS
}

/// What the show's keys do. They work in every window, so a click on an
/// output can't take the controls away from the operator.
fn on_keys(
    cx: &mut App,
    live: &gpui::Entity<Live>,
    media: &gpui::Entity<Media>,
    sequences: &gpui::Entity<sequences::Sequences>,
) {
    let s = sequences.clone();
    cx.on_action(move |run: &shortcuts::RunShortcut, cx| s.update(cx, |s, cx| s.run(run.id, cx)));
    let s = sequences.clone();
    cx.on_action(move |_: &shortcuts::ClearEverything, cx| {
        s.update(cx, |s, cx| s.clear_everything(cx));
    });
    let s = sequences.clone();
    cx.on_action(move |_: &shortcuts::ClearBackground, cx| {
        s.update(cx, |s, cx| {
            s.carry_out(lucerna_core::Step::ClearBackground, cx)
        });
    });
    let m = media.clone();
    cx.on_action(move |_: &ToggleMeasurements, cx| m.update(cx, |m, cx| m.toggle_overlay(cx)));
    let s = sequences.clone();
    cx.on_action(move |_: &Next, cx| s.update(cx, |s, cx| s.next(cx)));
    let s = sequences.clone();
    cx.on_action(move |_: &Previous, cx| s.update(cx, |s, cx| s.previous(cx)));
    let l = live.clone();
    cx.on_action(move |_: &ClearSlide, cx| l.update(cx, |l, cx| l.apply(Command::ClearSlide, cx)));
    let l = live.clone();
    cx.on_action(move |_: &ToggleBlank, cx| l.update(cx, |l, cx| l.toggle_blank(cx)));
    let l = live.clone();
    cx.on_action(move |_: &GoLive, cx| l.update(cx, |l, cx| l.take(cx)));
}
