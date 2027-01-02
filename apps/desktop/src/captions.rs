//! Live captions, while that add-on is on: what is said at an audio input
//! becomes text on the screens. It is worked out on this computer; the
//! sound goes nowhere.

use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{Context, Div, Entity, Subscription, Task, div, prelude::*, px};
use lucerna_core::{
    Command, Overlay, OverlayKind,
    captions::{CaptionLook, Captions},
};
use lucerna_media::{
    AudioDevice, sound_inputs,
    speech::{LIBRARY, MODEL, Said, SpeechListener},
};
use lucerna_storage::settings::CaptionsSetting;

use crate::{
    commands_page::told,
    fetch::{self, Progress},
    folders,
    language::{t, tf, tr},
    library_screen::labeled,
    live::Live,
    metronome::add_on,
    monitors::side_row,
    operator::OperatorWindow,
    settings::AppSettings,
    theme,
    ui::{choice, detail, icon_button, push_button, switch},
};

/// Where they are on the screens.
const ON_SCREEN: (OverlayKind, u32) = (OverlayKind::Captions, 1);
/// How often it is looked whether the last words have stood long enough.
const TICK: Duration = Duration::from_millis(500);
/// How long the last words stay when nobody speaks, in milliseconds.
const REST: u64 = 7000;
/// How long it is said that the computer can't keep up.
const BEHIND: Duration = Duration::from_secs(30);

const FROM: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/";

/// What is downloaded: where in there, what it has to be, and its size.
type File = (&'static str, &'static str, u64);

const SPEECH_MODEL: File = (
    "asr-models/sherpa-onnx-nemotron-3.5-asr-streaming-0.6b-560ms-int8-2026-06-11.tar.bz2",
    "c6bf5e0df765f9d5b43bc9e0536d4b4b3e7d40bdf5ecf13e45f134c51c05ae3a",
    475_271_763,
);
#[cfg(windows)]
const PROGRAM: File = (
    "v2.0.4/sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-no-tts-lib.tar.bz2",
    "cb82aa455d4058ab68b64ba0db79f35aabc407c93b679608116555ea1b6a18ae",
    8_477_986,
);
#[cfg(target_os = "macos")]
const PROGRAM: File = (
    "v2.0.4/sherpa-onnx-v2.0.4-osx-arm64-shared-no-tts-lib.tar.bz2",
    "2862e2cbd00c5a94e1a939b48f56b9d15f3a7361535e63deb92937d1928539b5",
    9_360_453,
);
#[cfg(not(any(windows, target_os = "macos")))]
const PROGRAM: File = (
    "v2.0.4/sherpa-onnx-v2.0.4-linux-x64-shared-no-tts-lib.tar.bz2",
    "dcf27991f0c4becbc631087df6bb7459ebd9a87cbf7d92d5fbd4c77a7ba61293",
    10_496_079,
);

/// The languages to pick from: the ones the model's makers say it knows
/// best.
const LANGUAGES: [(&str, &str); 12] = [
    ("en", tr!("English")),
    ("es", tr!("Spanish")),
    ("pt", tr!("Portuguese")),
    ("fr", tr!("French")),
    ("de", tr!("German")),
    ("it", tr!("Italian")),
    ("nl", tr!("Dutch")),
    ("uk", tr!("Ukrainian")),
    ("ru", tr!("Russian")),
    ("ko", tr!("Korean")),
    ("vi", tr!("Vietnamese")),
    ("auto", tr!("Several: work it out")),
];

/// Whether everything that was downloaded is in `folder`.
fn is_there(folder: &Path) -> bool {
    let mut files = LIBRARY.iter().chain(&MODEL);
    files.all(|name| folder.join(name).is_file())
}

fn is_library(name: &str) -> bool {
    [".dll", ".dylib", ".so"]
        .iter()
        .any(|end| name.ends_with(end))
        || name.contains(".so.")
}

/// Downloads everything into `folder`, which is there only once it is whole.
/// `also` is one more file to take, if any.
fn get(from: &str, folder: &Path, progress: &Progress, also: &str) -> Result<(), String> {
    let part = folder.with_added_extension("part");
    let _ = std::fs::remove_dir_all(&part);
    let written = |e: std::io::Error| tf("Could not write the file: {e}", &[&e]);
    std::fs::create_dir_all(&part).map_err(written)?;
    let (file, sum, _) = PROGRAM;
    let address = format!("{from}{file}");
    let whole = fetch::unpack(&address, sum, &part, progress, is_library)
        .and_then(|()| {
            let (file, sum, _) = SPEECH_MODEL;
            let address = format!("{from}{file}");
            fetch::unpack(&address, sum, &part, progress, |name| {
                MODEL.contains(&name) || name == also
            })
        })
        .and_then(|()| {
            if !is_there(&part) {
                return Err(
                    t("The download isn\u{2019}t what it should be. Try again later.").into(),
                );
            }
            let _ = std::fs::remove_dir_all(folder);
            std::fs::rename(&part, folder).map_err(written)
        });
    if whole.is_err() {
        let _ = std::fs::remove_dir_all(&part);
    }
    whole
}

/// The captions of what is being said.
pub struct LiveCaptions {
    live: Entity<Live>,
    settings: Entity<AppSettings>,
    running: Option<Running>,
    /// Why they stopped by themselves.
    failed: Option<String>,
    download: Option<(Arc<Progress>, Task<()>)>,
    /// The audio inputs, once looked for.
    inputs: Option<Vec<AudioDevice>>,
    looks: Option<Task<()>>,
    /// Whether the files are there, as last looked.
    ready: bool,
    _observers: [Subscription; 3],
}

struct Running {
    listener: Option<SpeechListener>,
    /// What it was started with.
    input: String,
    language: String,
    /// On the screens, or only in the settings to try it.
    on_screens: bool,
    /// The model is loaded.
    ready: bool,
    said: Captions,
    since: Instant,
    /// What is on the screens.
    shown: Vec<String>,
    behind: Option<Instant>,
    problem: Option<String>,
    _hears: Task<()>,
    _tick: Task<()>,
}

impl Running {
    fn now(&self) -> u64 {
        self.since.elapsed().as_millis() as u64
    }

    fn end(&mut self) {
        if let Some(listener) = self.listener.take() {
            listener.finish();
        }
    }
}

fn look(setting: &CaptionsSetting) -> CaptionLook {
    CaptionLook {
        size: setting.size.clamp(2.0, 15.0) / 100.0,
        top: setting.top,
    }
}

/// The language that is spoken, as the model calls it.
fn language(settings: &lucerna_storage::settings::Settings) -> String {
    settings.captions.language.clone().unwrap_or_else(|| {
        let own = settings.language.clone();
        own.or_else(crate::language::of_computer)
            .filter(|own| LANGUAGES.iter().any(|(code, _)| code == own))
            .unwrap_or_else(|| "en".into())
    })
}

impl LiveCaptions {
    pub fn new(live: Entity<Live>, settings: Entity<AppSettings>, cx: &mut Context<Self>) -> Self {
        let observers = [
            cx.observe(&settings, |this, _, cx| this.follow_settings(cx)),
            cx.observe(&live, |this, _, cx| this.follow_screens(cx)),
            // The library must be at rest when the app ends.
            cx.on_app_quit(|this, _| {
                if let Some(running) = &mut this.running {
                    running.end();
                }
                async {}
            }),
        ];
        Self {
            live,
            settings,
            running: None,
            failed: None,
            download: None,
            inputs: None,
            looks: None,
            ready: is_there(&folders::speech()),
            _observers: observers,
        }
    }

    fn setting<'a>(&self, cx: &'a gpui::App) -> &'a CaptionsSetting {
        &self.settings.read(cx).get().captions
    }

    /// Whether they are on the screens.
    pub fn runs(&self) -> bool {
        self.running.as_ref().is_some_and(|r| r.on_screens)
    }

    fn tries(&self) -> bool {
        self.running.as_ref().is_some_and(|r| !r.on_screens)
    }

    fn follow_settings(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx).get();
        let (on, input) = (settings.captions.on, settings.captions.input.clone());
        let language = language(settings);
        let Some(running) = &self.running else { return };
        let on_screens = running.on_screens;
        if !on {
            self.stop(cx);
        } else if input.as_ref() != Some(&running.input) || language != running.language {
            self.stop(cx);
            self.start(on_screens, cx);
        } else {
            self.draw(true, cx);
        }
    }

    /// Clearing the screens stops them.
    fn follow_screens(&mut self, cx: &mut Context<Self>) {
        if self.runs() && !crate::messages::is_shown(&self.live, ON_SCREEN.0, ON_SCREEN.1, cx) {
            self.stop(cx);
        }
    }

    /// Starts to listen, for the screens or only to try it. Returns why, if
    /// it can't.
    pub fn start(&mut self, on_screens: bool, cx: &mut Context<Self>) -> Option<String> {
        if let Some(running) = &self.running
            && running.on_screens == on_screens
        {
            return None;
        }
        let settings = self.settings.read(cx).get();
        let language = language(settings);
        let setting = settings.captions.clone();
        self.ready = is_there(&folders::speech());
        let input = match setting.input {
            _ if !setting.on => Err(t("Live captions are off: Setup, Add-ons")),
            _ if !self.ready => Err(t(
                "The speech recognition isn\u{2019}t downloaded yet: Setup, Add-ons, Live captions",
            )),
            None => Err(t(
                "Pick the audio input to listen to: Setup, Add-ons, Live captions",
            )),
            Some(input) => Ok(input),
        };
        let input = match input {
            Ok(input) => input,
            Err(why) => {
                self.failed = Some(why.into());
                cx.notify();
                return Some(why.into());
            }
        };
        self.failed = None;
        // From trying it to the screens: it goes on listening.
        if let Some(running) = &mut self.running {
            running.on_screens = on_screens;
            if on_screens {
                self.draw(true, cx);
            } else {
                crate::messages::hide(&self.live, ON_SCREEN.0, ON_SCREEN.1, cx);
            }
            cx.notify();
            return None;
        }
        let (tell, told) = async_channel::unbounded();
        let listener =
            SpeechListener::start(folders::speech(), input.clone(), &language, move |said| {
                let _ = tell.try_send(said);
            });
        let hears = cx.spawn(async move |this, cx| {
            while let Ok(said) = told.recv().await {
                if this.update(cx, |this, cx| this.hear(said, cx)).is_err() {
                    break;
                }
            }
        });
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |this, cx| this.draw(false, cx)).is_err() {
                    break;
                }
            }
        });
        self.running = Some(Running {
            listener: Some(listener),
            input,
            language,
            on_screens,
            ready: false,
            said: Captions::default(),
            since: Instant::now(),
            shown: Vec::new(),
            behind: None,
            problem: None,
            _hears: hears,
            _tick: tick,
        });
        self.draw(true, cx);
        cx.notify();
        None
    }

    /// Stops listening and takes them off the screens.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        let Some(running) = self.running.take() else {
            return;
        };
        if running.on_screens {
            crate::messages::hide(&self.live, ON_SCREEN.0, ON_SCREEN.1, cx);
        }
        cx.notify();
    }

    fn hear(&mut self, said: Said, cx: &mut Context<Self>) {
        let width = look(self.setting(cx)).width();
        let Some(running) = &mut self.running else {
            return;
        };
        let now = running.now();
        match said {
            Said::Ready => running.ready = true,
            Said::Words(words) => running.said.hear(&words, width, now),
            Said::Pause => running.said.end(),
            Said::Behind => running.behind = Some(Instant::now()),
            Said::Input(problem) => running.problem = problem,
            Said::Failed(why) => {
                eprintln!("Live captions: {why}");
                self.stop(cx);
                self.failed = Some(tf("Live captions can\u{2019}t start: {why}", &[&why]));
            }
        }
        self.draw(false, cx);
        cx.notify();
    }

    /// Puts the lines as they are now on the screens, if they changed.
    fn draw(&mut self, anew: bool, cx: &mut Context<Self>) {
        let setting = self.setting(cx).clone();
        let Some(running) = &mut self.running else {
            return;
        };
        let count = usize::from(setting.lines.clamp(1, 4));
        let lines = running.said.lines(count, REST, running.now());
        if running.shown == lines && !anew {
            return;
        }
        let slide = look(&setting).slide(&lines);
        running.shown = lines.into_iter().map(str::to_string).collect();
        if running.on_screens {
            // It stays while nobody speaks, only without anything on it:
            // when it is gone, someone cleared it.
            let shown = Overlay {
                kind: ON_SCREEN.0,
                id: ON_SCREEN.1,
                name: t("Live captions").into(),
                place: crate::messages::place(&setting.place),
                slide,
            };
            self.live
                .update(cx, |l, cx| l.apply(Command::ShowOverlay(shown), cx));
        }
        cx.notify();
    }

    /// What it is doing, in words, and whether that is a problem.
    fn state(&self) -> (String, bool) {
        let Some(running) = &self.running else {
            return match &self.failed {
                Some(why) => (why.clone(), true),
                None => (t("Off").into(), false),
            };
        };
        if let Some(problem) = &running.problem {
            return (problem.clone(), true);
        }
        if !running.ready {
            return (t("Getting ready\u{2026}").into(), false);
        }
        if running.behind.is_some_and(|at| at.elapsed() < BEHIND) {
            return (
                t("This computer can\u{2019}t keep up; some words are left out").into(),
                true,
            );
        }
        match running.shown.last() {
            Some(line) => (line.clone(), false),
            None => (t("Listening").into(), false),
        }
    }

    fn download(&mut self, cx: &mut Context<Self>) {
        if self.download.is_some() {
            return;
        }
        self.failed = None;
        let progress = Arc::new(Progress::default());
        progress.all.store(
            PROGRAM.2 + SPEECH_MODEL.2,
            std::sync::atomic::Ordering::Relaxed,
        );
        let going = progress.clone();
        let get = cx
            .background_executor()
            .spawn(async move { get(FROM, &folders::speech(), &going, "") });
        let task = cx.spawn(async move |this, cx| {
            let done = get.await;
            let _ = this.update(cx, |this, cx| {
                let stopped = this.download.take().is_some_and(|(p, _)| p.is_stopped());
                this.ready = done.is_ok();
                this.failed = done.err().filter(|_| !stopped);
                cx.notify();
            });
        });
        self.download = Some((progress, task));
        // So its progress is seen.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let going = this.update(cx, |this, cx| {
                    cx.notify();
                    this.download.is_some()
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Deletes what was downloaded.
    fn forget(&mut self, cx: &mut Context<Self>) {
        self.stop(cx);
        if let Err(error) = std::fs::remove_dir_all(folders::speech()) {
            // Windows keeps a library that was used until the app ends.
            eprintln!("The speech recognition isn't deleted: {error}");
            self.failed = Some(t("Close Lucerna and open it again to delete the download.").into());
        }
        self.ready = is_there(&folders::speech());
        cx.notify();
    }

    fn look_for_inputs(&mut self, cx: &mut Context<Self>) {
        let look = cx.background_executor().spawn(async { sound_inputs() });
        self.looks = Some(cx.spawn(async move |this, cx| {
            let found = look.await;
            let _ = this.update(cx, |this, cx| {
                this.inputs = Some(found.unwrap_or_default());
                this.looks = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl OperatorWindow {
    fn change_captions(
        &mut self,
        change: impl FnOnce(&mut CaptionsSetting),
        cx: &mut Context<Self>,
    ) {
        self.settings
            .update(cx, |s, cx| s.update(|s| change(&mut s.captions), cx));
        // What was wrong before may be right now.
        self.captions.update(cx, |c, _| c.failed = None);
        cx.notify();
    }

    /// Among the messages in Present: starts and stops them.
    pub(crate) fn captions_row(&self, cx: &mut Context<Self>) -> Option<Div> {
        let captions = self.captions.read(cx);
        if !captions.setting(cx).on {
            return None;
        }
        let runs = captions.runs();
        let (state, problem) = match captions.tries() {
            true => (t("Being tried in Setup").into(), false),
            false => captions.state(),
        };
        let turn = icon_button(
            "captions-run",
            if runs { "square" } else { "play" },
            if runs {
                t("Stop the live captions")
            } else {
                t("Start live captions of what is being said")
            },
            false,
            true,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.captions.update(cx, |c, cx| {
                if runs {
                    c.stop(cx);
                } else {
                    c.start(true, cx);
                }
            })
        }));
        Some(
            side_row(t("Live captions").to_string(), state, runs, problem)
                .pl(px(18.0))
                .child(turn),
        )
    }

    /// The card of the captions in the add-ons.
    pub(crate) fn captions_card(&self, cx: &mut Context<Self>) -> Div {
        let setting = self.settings.read(cx).get().captions.clone();
        let on = setting.on;
        let turn = switch("add-on-captions", if on { t("On") } else { t("Off") }, on).on_click(
            cx.listener(move |this, _, _, cx| {
                if this.may_set_up(cx) {
                    this.change_captions(|s| s.on = !on, cx);
                }
            }),
        );
        let card = add_on(
            "captions",
            t("Live captions"),
            t(
                "Shows what is being said as text on the screens. The computer works it out \
                 itself: the sound is not sent anywhere. It adds a line to Messages in Present.",
            ),
            turn,
        );
        if !on {
            return card;
        }
        let captions = self.captions.read(cx);
        let failed = |why: String| detail(why).text_color(theme::alert());
        if let Some((progress, _)) = &captions.download {
            let going = progress.clone();
            return card.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        push_button("captions-download-stop", None, t("Stop"), false)
                            .on_click(cx.listener(move |_, _, _, _| going.stop())),
                    )
                    .child(tf("Downloading: {}", &[&progress.words()])),
            );
        }
        if !captions.ready {
            return card
                .child(detail(t(
                    "It needs speech recognition, which is too large to come with Lucerna: a \
                     download of about 490 MB from GitHub, once. Afterwards it takes 730 MB on \
                     this computer and works without the internet.",
                )))
                .child(
                    div().flex().child(
                        push_button("captions-download", Some("download"), t("Download"), true)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.may_set_up(cx) {
                                    this.captions.update(cx, |c, cx| c.download(cx))
                                }
                            })),
                    ),
                )
                .children(captions.failed.clone().map(failed));
        }
        let looked = captions.inputs.is_some() || captions.looks.is_some();
        let inputs = captions.inputs.clone().unwrap_or_default();
        let (runs, tries) = (captions.runs(), captions.tries());
        let (state, problem) = captions.state();
        let lines = match &captions.running {
            Some(running) if !problem && !running.shown.is_empty() => running.shown.join("\n"),
            None if !problem => t("Click Try it here and speak.").into(),
            _ => state,
        };
        if !looked {
            self.captions.update(cx, |c, cx| c.look_for_inputs(cx));
        }
        let shown = match &setting.input {
            None => t("(choose)").to_string(),
            Some(id) => inputs
                .iter()
                .find(|d| d.id == *id)
                .map(|d| d.name.clone())
                .or(setting.input_name.clone())
                .unwrap_or_else(|| id.clone()),
        };
        let picks = inputs
            .into_iter()
            .map(|device| {
                choice(device.name.clone(), move |this: &mut Self, _, cx| {
                    let device = device.clone();
                    this.change_captions(
                        |s| (s.input, s.input_name) = (Some(device.id), Some(device.name)),
                        cx,
                    )
                })
            })
            .collect();
        let input = div()
            .flex()
            .items_center()
            .gap_2()
            .child(self.dropdown("captions-input", shown, 300.0, picks, cx))
            .child(
                icon_button(
                    "captions-inputs",
                    "refresh-cw",
                    t("Look for audio inputs again"),
                    false,
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.captions.update(cx, |c, cx| c.look_for_inputs(cx))
                })),
            );
        let spoken = language(self.settings.read(cx).get());
        let languages = LANGUAGES
            .iter()
            .map(|(code, name)| {
                choice(t(name), move |this: &mut Self, _, cx| {
                    this.change_captions(|s| s.language = Some(code.to_string()), cx)
                })
            })
            .collect();
        let named = LANGUAGES.iter().find(|(code, _)| *code == spoken);
        let named = named.map_or(spoken.as_str(), |(_, name)| t(name));
        let edge = |top: bool| if top { t("Top") } else { t("Bottom") };
        let edges = [false, true]
            .map(|top| {
                choice(edge(top), move |this: &mut Self, _, cx| {
                    this.change_captions(|s| s.top = top, cx)
                })
            })
            .into();
        card.child(labeled(
            t("Listen to"),
            told(
                input,
                "captions-input-info",
                t(
                    "Best is a feed from the sound desk with only the people who speak. A \
                     microphone in the room hears the echo and the music too, and gets more \
                     words wrong.",
                ),
            ),
        ))
        .child(labeled(
            t("Language"),
            told(
                self.dropdown("captions-language", named, 220.0, languages, cx),
                "captions-language-info",
                t(
                    "What is spoken. Captions are in the same language: they are not a \
                     translation.",
                ),
            ),
        ))
        .child(labeled(
            t("Where"),
            div()
                .flex()
                .gap_2()
                .child(self.place_choice(OverlayKind::Captions, 1, &setting.place, 220.0, cx))
                .child(self.dropdown("captions-edge", edge(setting.top), 110.0, edges, cx)),
        ))
        .child(labeled(
            t("Lines"),
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(self.stepper(
                    "captions-lines",
                    (f32::from(setting.lines), 1.0),
                    setting.lines.to_string(),
                    cx,
                    |this, to, cx| {
                        this.change_captions(|s| s.lines = to.round().clamp(1.0, 4.0) as u8, cx)
                    },
                ))
                .child(detail(t("Text size")))
                .child(self.stepper(
                    "captions-size",
                    (setting.size, 0.5),
                    format!("{} %", setting.size),
                    cx,
                    |this, to, cx| {
                        this.change_captions(
                            |s| s.size = ((to * 10.0).round() / 10.0).clamp(2.0, 15.0),
                            cx,
                        )
                    },
                )),
        ))
        .child(
            div()
                .flex()
                .items_start()
                .gap_3()
                .child(
                    push_button(
                        "captions-try",
                        Some(if tries { "square" } else { "mic" }),
                        if tries { t("Stop") } else { t("Try it here") },
                        false,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.captions.update(cx, |c, cx| {
                            if tries {
                                c.stop(cx);
                            } else if !c.runs() {
                                c.start(false, cx);
                            }
                        })
                    })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .py_1()
                        .text_size(px(13.0))
                        .text_color(match (problem, runs || tries) {
                            (true, _) => theme::alert(),
                            (_, true) => theme::warm_gold(),
                            _ => theme::mist(),
                        })
                        .child(lines),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w_0().child(detail(t(
                    "Some words will be wrong, names most of all. Speech recognition: \
                     sherpa-onnx with NVIDIA\u{2019}s model Nemotron 3.5 ASR.",
                ))))
                .child(self.delete_button(
                    "captions-forget",
                    t("Delete the downloaded speech recognition"),
                    cx,
                    |this, cx| this.captions.update(cx, |c, cx| c.forget(cx)),
                )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_libraries_are_taken() {
        for name in LIBRARY {
            assert!(is_library(name), "{name}");
        }
        assert!(is_library("libonnxruntime.1.24.dylib"));
        assert!(!is_library("sherpa-onnx-c-api.lib"));
        assert!(!is_library("tokens.txt"));
    }

    /// Downloads the real files and lets them recognize a sentence. GitHub
    /// runs it on every system before a version is published.
    /// `LUCERNA_SPEECH_FROM` can be another place that has them.
    #[test]
    #[ignore = "downloads 490 MB"]
    fn the_real_files_work_here() {
        let folder = tempfile::tempdir().unwrap();
        let speech = folder.path().join("speech");
        let progress = Progress::default();
        let from = std::env::var("LUCERNA_SPEECH_FROM").unwrap_or(FROM.into());
        get(&from, &speech, &progress, "es.wav").expect("downloaded");
        assert!(is_there(&speech));
        assert!(!speech.with_added_extension("part").exists());
        println!("{}", progress.words());
        // One of the recordings that come with the model.
        let wav = std::fs::read(speech.join("es.wav")).unwrap();
        let rate = i32::from_le_bytes(wav[24..28].try_into().unwrap());
        let sound: Vec<f32> = wav[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|s| f32::from(i16::from_le_bytes(*s)) / 32768.0)
            .collect();
        let words = lucerna_media::speech::words_in(&speech, (&sound, rate), "es").unwrap();
        println!("{words}");
        assert!(words.contains("por tu pa\u{ed}s"), "{words}");
    }
}
