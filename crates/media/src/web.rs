//! Web pages through Chromium (CEF) offscreen rendering (M3 step 3).
//!
//! CEF draws the page into memory and hands us BGRA frames in `on_paint`,
//! which become [`VideoFrame`]s like any video, so a page shows wherever a
//! video can. CEF runs its own UI thread (`multi_threaded_message_loop`),
//! so nothing here depends on the app's event loop. That mode doesn't exist
//! on macOS, where CEF works on the main thread between the app's own
//! events (the `mac` module).
//!
//! CEF starts helper processes (renderer, GPU, network) by running this
//! same program again with a `--type` switch. The app's `main` must call
//! [`run_helper_process`] before anything else and exit with its code. The
//! macOS app has a program of its own for them (`apps/web-helper`).

#![allow(unsafe_code)]

use std::{
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use cef::{args::Args, *};
use lucerna_core::MediaRef;

use crate::{
    AudioOutput, AudioRoute, FramePixels, OpenError, Player, PlayerState, PlayerStats, VideoFrame,
    audio::PacketPlayer,
    link::{self, Linked},
    lyric::{self, Account, Check, Driver, Goal, Page, Press},
    mixer::{MixerInput, SourceKind, Trim},
};

pub(crate) mod browse;
#[cfg(target_os = "macos")]
mod mac;

/// The size pages are laid out and drawn at, in pixels.
pub const PAGE_SIZE: (u32, u32) = (1920, 1080);

/// Whether `media` is a web page rather than a video file.
pub fn is_web(media: &MediaRef) -> bool {
    let path = media.path.to_ascii_lowercase();
    path.starts_with("http://")
        || path.starts_with("https://")
        || path.starts_with("data:text/html")
        || ((path.starts_with("file:") || !path.contains("://"))
            && (path.ends_with(".html") || path.ends_with(".htm")))
}

/// Runs a CEF helper process if this process is one, returning its exit
/// code. Returns `None` in the app's own process.
pub fn run_helper_process() -> Option<i32> {
    #[cfg(target_os = "macos")]
    if !std::env::args().any(|arg| arg.starts_with("--type=")) || !mac::load() {
        return None;
    }
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = Args::new();
    let switch = CefString::from("type");
    let is_helper = args
        .as_cmd_line()
        .is_some_and(|cmd| cmd.has_switch(Some(&switch)) == 1);
    if !is_helper {
        return None;
    }
    let mut app = AppBuilder::build();
    Some(execute_process(
        Some(args.as_main_args()),
        Some(&mut app),
        std::ptr::null_mut(),
    ))
}

/// Where cookies and sign-ins are kept, so signing in once is enough.
static PROFILE: OnceLock<std::path::PathBuf> = OnceLock::new();

/// Sets the folder for cookies and sign-ins. Call it before the first page;
/// without it they are forgotten when the app closes.
pub fn set_profile_folder(folder: std::path::PathBuf) {
    PROFILE.set(folder).ok();
}

/// Lets the pages go on for this long, in a program without an event loop
/// (the test). Call it on the main thread.
pub fn wait(time: Duration) {
    #[cfg(target_os = "macos")]
    mac::run_loop(time);
    #[cfg(not(target_os = "macos"))]
    std::thread::sleep(time);
}

/// Starts CEF once, on the first page. Must run on the app's main thread.
fn start() -> Result<(), OpenError> {
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
    STARTED
        .get_or_init(|| {
            #[cfg(target_os = "macos")]
            {
                if !mac::load() {
                    return Err("Chromium (CEF) could not be loaded".into());
                }
                mac::get_application_ready();
            }
            let args = Args::new();
            let profile = PROFILE.get();
            let cache = profile
                .cloned()
                .unwrap_or_else(|| std::env::temp_dir().join("lucerna-web-cache"));
            #[cfg(target_os = "macos")]
            let places = {
                let framework = mac::framework().unwrap_or_default();
                let helper = mac::helper(&framework);
                Settings {
                    framework_dir_path: framework.to_string_lossy().as_ref().into(),
                    browser_subprocess_path: helper.to_string_lossy().as_ref().into(),
                    external_message_pump: 1,
                    ..Default::default()
                }
            };
            #[cfg(not(target_os = "macos"))]
            let places = {
                let runtime = runtime_dir();
                let locales = runtime.join("locales");
                Settings {
                    resources_dir_path: runtime.to_string_lossy().as_ref().into(),
                    locales_dir_path: locales.to_string_lossy().as_ref().into(),
                    multi_threaded_message_loop: 1,
                    ..Default::default()
                }
            };
            let settings = Settings {
                windowless_rendering_enabled: 1,
                no_sandbox: 1,
                root_cache_path: cache.to_string_lossy().as_ref().into(),
                cache_path: profile
                    .map(|p| p.to_string_lossy())
                    .unwrap_or_default()
                    .as_ref()
                    .into(),
                persist_session_cookies: profile.is_some().into(),
                log_severity: LogSeverity::ERROR,
                ..places
            };
            let mut app = AppBuilder::build();
            let ok = initialize(
                Some(args.as_main_args()),
                Some(&settings),
                Some(&mut app),
                std::ptr::null_mut(),
            );
            if ok == 1 {
                #[cfg(target_os = "macos")]
                mac::start_turns();
                Ok(())
            } else {
                Err("Chromium (CEF) failed to start".into())
            }
        })
        .clone()
        .map_err(OpenError)
}

/// The folder with Chromium's runtime files (`icudtl.dat`, `.pak` files,
/// `locales`): the app's own folder, or its parent for test programs, which
/// Cargo puts one folder down.
#[cfg(not(target_os = "macos"))]
fn runtime_dir() -> std::path::PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_default();
    // Cargo puts some test programs several folders below `target/debug`,
    // where the CEF build copies its runtime files, so look upwards.
    exe_dir
        .ancestors()
        .take(6)
        .find(|dir| dir.join("icudtl.dat").is_file())
        .map(std::path::Path::to_path_buf)
        .unwrap_or(exe_dir)
}

/// What the render handler and the player share.
#[derive(Default)]
struct Shared {
    latest: Mutex<Option<Arc<VideoFrame>>>,
    /// The buffer of a frame nobody holds any more, reused for the next one
    /// so each paint doesn't allocate (and fault in) 8 MB afresh.
    spare: Mutex<Vec<u8>>,
    frames: AtomicU64,
    last_cost_micros: AtomicU64,
    browser: Mutex<Option<SendBrowser>>,
    /// Set when the player is dropped, so a browser CEF creates after that
    /// closes at once.
    closed: AtomicBool,
    /// Where the page's sound goes. Chromium hands the sound to us instead
    /// of playing it itself, so it follows the operator's device choice.
    route: Mutex<Option<AudioRoute>>,
    /// The page's sound while a stream is running.
    sound: Mutex<Option<PageSoundOut>>,
    /// The page's own sound level in the mixer.
    trim: Trim,
    /// Why the page's sound couldn't play, for the operator.
    sound_error: Mutex<Option<String>>,
    /// For a SongSelect lyric video: its address and what it is doing.
    lyric: Option<Lyric>,
    /// For a site's own video player.
    video: Option<LinkedVideo>,
    /// For the page the operator uses inside Lucerna: its size, and how
    /// many pixels the screen has to a unit.
    used: Option<((u32, u32), f32)>,
}

impl Shared {
    fn new(route: &AudioRoute, trim_db: i32, lyric: Option<Lyric>) -> Arc<Self> {
        Arc::new(Self {
            route: Mutex::new(Some(route.clone())),
            trim: Trim::new(trim_db),
            lyric,
            ..Self::default()
        })
    }

    fn browser(&self) -> Option<Browser> {
        locked(&self.browser).as_ref().map(|b| b.0.clone())
    }

    /// What keeps the page's answers coming, for a page that is asked.
    fn watching(&self) -> Option<&Mutex<Option<SendRegistration>>> {
        let video = self.video.as_ref().map(|v| &v.watching);
        video.or(self.lyric.as_ref().map(|l| &l.watching))
    }

    fn run(&self, script: &str) {
        if let Some(frame) = self.browser().and_then(|b| b.main_frame()) {
            frame.execute_java_script(Some(&script.into()), None, 0);
        }
    }

    /// Closes the browser, now or as soon as it exists.
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let browser = locked(&self.browser).take();
        let watching = self.watching().and_then(|w| locked(w).take());
        if let Some(browser) = browser {
            // Never from inside the caller: its answers use our locks.
            let browser = Mutex::new(Some(browser));
            on_ui(move || {
                let browser = locked(&browser).take();
                if let Some(host) = browser.and_then(|b| b.0.host()) {
                    host.close_browser(1);
                }
            });
        }
        if let Some(watching) = watching {
            let watching = Mutex::new(Some(watching));
            on_ui(move || drop(locked(&watching).take()));
        }
        locked(&self.sound).take();
    }
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// CEF objects are reference counted with thread-safe counts. The calls
/// made through this are from tasks on CEF's own UI thread (see [`on_ui`]).
struct SendBrowser(Browser);
// SAFETY: see above.
unsafe impl Send for SendBrowser {}

/// Keeps the page's answers coming; let go of on CEF's UI thread.
struct SendRegistration(#[expect(dead_code, reason = "held, not used")] Registration);
// SAFETY: only moved between threads, used and dropped on CEF's UI thread.
unsafe impl Send for SendRegistration {}

/// The video in a site's own player.
#[derive(Default)]
struct LinkedVideo {
    /// Whether it starts over at its end.
    looping: AtomicBool,
    now: Mutex<VideoNow>,
    watching: Mutex<Option<SendRegistration>>,
}

/// Where such a video is, as its page last said.
#[derive(Debug, Clone, Copy, Default, serde::Deserialize)]
#[serde(default)]
struct VideoNow {
    at: Option<f64>,
    length: Option<f64>,
    ended: bool,
}

/// A web page drawn offscreen.
pub struct WebPage {
    shared: Arc<Shared>,
    /// What the page is, if it is a site's own player.
    linked: Option<Linked>,
    /// Whether the operator paused its video.
    paused: AtomicBool,
}

/// Who asks, for players that want to know which app they are in. YouTube
/// requires it: an app's id, written as an address.
const REFERER: &str = "https://io.github.nilber79.lucerna-presenter";

fn create(url: &str, shared: &Arc<Shared>) -> Result<(), OpenError> {
    let window_info = WindowInfo {
        windowless_rendering_enabled: 1,
        ..Default::default()
    };
    let settings = BrowserSettings {
        windowless_frame_rate: 60,
        ..Default::default()
    };
    let mut client = ClientBuilder::build(shared.clone());
    let created = browser_host_create_browser(
        Some(&window_info),
        Some(&mut client),
        Some(&url.into()),
        Some(&settings),
        None,
        None,
    );
    if created == 1 {
        Ok(())
    } else {
        Err(OpenError(format!("Chromium could not open {url}")))
    }
}

impl WebPage {
    /// Starts CEF if needed and opens the page.
    pub fn open(media: &MediaRef, route: &AudioRoute) -> Result<Self, OpenError> {
        if lyric::is_lyric_video(&media.path) {
            return Self::open_lyric_video(media.path.trim(), media.trim_db, route);
        }
        match link::player(&media.path) {
            Some((what, player)) => Self::open_player(what, &player, media, route),
            None => Self::open_page(None, &page_url(&media.path)?, media, route),
        }
    }

    /// Opens a site's own player at `url`. `media` says how it plays.
    pub fn open_player(
        what: Linked,
        url: &str,
        media: &MediaRef,
        route: &AudioRoute,
    ) -> Result<Self, OpenError> {
        Self::open_page(Some(what), url, media, route)
    }

    fn open_page(
        linked: Option<Linked>,
        url: &str,
        media: &MediaRef,
        route: &AudioRoute,
    ) -> Result<Self, OpenError> {
        start()?;
        let video = (linked == Some(Linked::Video)).then(|| LinkedVideo {
            looping: AtomicBool::new(media.looping),
            ..LinkedVideo::default()
        });
        let shared = Arc::new(Shared {
            route: Mutex::new(Some(route.clone())),
            trim: Trim::new(media.trim_db),
            video,
            ..Shared::default()
        });
        create(url, &shared)?;
        if shared.video.is_some() {
            locked(&VIDEOS).push(Arc::downgrade(&shared));
            keep_looking();
        }
        Ok(Self {
            shared,
            linked,
            paused: AtomicBool::new(false),
        })
    }

    /// Opens a page that works like CCLI's player and plays it, taking
    /// over the one kept ready for it if there is one.
    pub fn open_lyric_video(
        url: &str,
        trim_db: i32,
        route: &AudioRoute,
    ) -> Result<Self, OpenError> {
        let shared = lyric_page(url, route)?;
        shared.trim.set_db(trim_db);
        shared.want(Goal::Live);
        Ok(Self {
            shared,
            linked: None,
            paused: AtomicBool::new(false),
        })
    }

    /// Plays or pauses the video of a site's own player.
    fn video(&self, play: bool) {
        if self.linked != Some(Linked::Video) {
            return;
        }
        self.paused.store(!play, Ordering::Relaxed);
        self.shared.run(if play {
            link::PLAY
        } else {
            "document.querySelector('video')?.pause()"
        });
    }
}

fn page_url(path: &str) -> Result<String, OpenError> {
    if path.contains("://") || path.starts_with("data:") {
        return Ok(path.to_string());
    }
    let absolute =
        std::path::absolute(path).map_err(|error| OpenError(format!("{path}: {error}")))?;
    let text = absolute.to_string_lossy().replace('\\', "/");
    let text = text.trim_start_matches('/');
    Ok(format!("file:///{}", text.replace(' ', "%20")))
}

impl Player for WebPage {
    fn play(&self) {
        self.shared.want(Goal::Live);
        self.video(true);
    }

    fn pause(&self) {
        self.shared.want(Goal::Paused);
        self.video(false);
    }

    fn turn_page(&self, forward: bool) {
        if self.linked != Some(Linked::Pages) {
            return;
        }
        let shared = self.shared.clone();
        on_ui(move || {
            let Some(host) = shared.browser().and_then(|b| b.host()) else {
                return;
            };
            host.set_focus(1);
            let key = if forward { RIGHT } else { LEFT };
            for type_ in [KeyEventType::RAWKEYDOWN, KeyEventType::KEYUP] {
                host.send_key_event(Some(&key_event(type_, key, 0)));
            }
        });
    }

    fn position(&self) -> Option<Duration> {
        self.shared.seconds(|page| page.at, |video| video.at)
    }

    fn duration(&self) -> Option<Duration> {
        self.shared
            .seconds(|page| page.length, |video| video.length)
    }

    fn seek(&self, position: Duration) {
        if let Some(video) = &self.shared.video {
            let seconds = position.as_secs_f64();
            self.shared.run(&link::seek_to(seconds));
            // Until the page says so itself.
            let mut now = locked(&video.now);
            (now.at, now.ended) = (Some(seconds), false);
        }
    }

    fn set_looping(&self, looping: bool) -> bool {
        let Some(video) = &self.shared.video else {
            return false;
        };
        video.looping.store(looping, Ordering::Relaxed);
        true
    }

    fn needs_sign_in(&self) -> bool {
        self.shared
            .lyric
            .as_ref()
            .is_some_and(|l| locked(&l.doing).1.signed_out)
    }

    fn stored_offline(&self) -> bool {
        self.shared
            .lyric
            .as_ref()
            .is_some_and(|l| locked(&l.doing).1.offline)
    }

    fn set_audio(&self, output: &AudioOutput) {
        {
            let mut route = self.shared.route.lock().unwrap_or_else(|e| e.into_inner());
            match route.as_mut() {
                Some(AudioRoute::Device(current)) => *current = output.clone(),
                // The mixer has its own device, fader and mute.
                _ => return,
            }
        }
        let sound = self.shared.sound.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(Err(error)) = sound.as_ref().map(|sound| match sound {
            PageSoundOut::Direct(player) => player.set_output(output),
            PageSoundOut::Mixed(_) => Ok(()),
        }) {
            *self
                .shared
                .sound_error
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(error.to_string());
        }
    }

    fn set_trim(&self, trim_db: i32) {
        self.shared.trim.set_db(trim_db);
    }

    fn state(&self) -> PlayerState {
        if let Some(error) = self
            .shared
            .sound_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return PlayerState::Failed(format!("page sound: {error}"));
        }
        if let Some(lyric) = &self.shared.lyric {
            return lyric.state();
        }
        let video = self.shared.video.as_ref();
        if self.paused.load(Ordering::Relaxed) {
            PlayerState::Paused
        } else if video.is_some_and(|v| locked(&v.now).ended) {
            PlayerState::Ended
        } else if self.shared.frames.load(Ordering::Relaxed) == 0 {
            PlayerState::Loading
        } else {
            PlayerState::Playing
        }
    }

    fn latest_frame(&self) -> Option<Arc<VideoFrame>> {
        // The screens wait until the page shows only the video.
        if let Some(lyric) = &self.shared.lyric
            && !locked(&lyric.doing).1.present
        {
            return None;
        }
        self.shared
            .latest
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn stats(&self) -> PlayerStats {
        PlayerStats {
            backend: "Chromium (CEF)",
            frames: self.shared.frames.load(Ordering::Relaxed),
            file_fps: Some(60.0),
            decoder_drops: None,
            on_card: false,
            output_drops: None,
            last_frame_cost: Duration::from_micros(
                self.shared.last_cost_micros.load(Ordering::Relaxed),
            ),
            video_size: Some(PAGE_SIZE),
            hardware_decoding: Some("offscreen, software frames".into()),
        }
    }
}

impl Drop for WebPage {
    fn drop(&mut self) {
        if self.shared.lyric.is_some() {
            // Paused and put back at its start, and kept with what it has
            // stored; `keep_ready` closes it when the show has moved on.
            self.shared.want(Goal::Stopped);
        } else {
            self.shared.close();
        }
    }
}

// --- SongSelect lyric videos ---------------------------------------------

/// A lyric video's page and what it is doing.
struct Lyric {
    url: String,
    doing: Mutex<(Driver, Page)>,
    watching: Mutex<Option<SendRegistration>>,
    /// For the page that only finds out whether someone is signed in.
    check: Mutex<Option<Check>>,
}

impl Lyric {
    fn state(&self) -> PlayerState {
        let doing = locked(&self.doing);
        let (driver, page) = &*doing;
        if page.signed_out {
            PlayerState::Failed("Sign in to SongSelect to play this lyric video".into())
        } else if page.broken {
            PlayerState::Failed(
                "This lyric video is in a format Lucerna\u{2019}s web player can\u{2019}t play"
                    .into(),
            )
        } else if !page.present {
            PlayerState::Loading
        } else if page.playing == Some(true) {
            PlayerState::Playing
        } else if driver.goal() == Goal::Paused {
            PlayerState::Paused
        } else if driver.played && page.ended {
            PlayerState::Ended
        } else if driver.played {
            PlayerState::Paused
        } else {
            PlayerState::Loading
        }
    }
}

impl Shared {
    fn want(&self, goal: Goal) {
        if let Some(lyric) = &self.lyric {
            locked(&lyric.doing).0.set(goal, Instant::now());
        }
    }

    fn seconds(
        &self,
        of_lyric: impl Fn(&Page) -> Option<f64>,
        of_video: impl Fn(&VideoNow) -> Option<f64>,
    ) -> Option<Duration> {
        let seconds = match (&self.video, &self.lyric) {
            (Some(video), _) => of_video(&locked(&video.now)),
            (None, Some(lyric)) => of_lyric(&locked(&lyric.doing).1),
            (None, None) => None,
        }?;
        Duration::try_from_secs_f64(seconds).ok()
    }
}

static ACCOUNT: Mutex<Account> = Mutex::new(Account::Unknown);
/// The lyric videos' own names by address.
static TITLES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

pub(crate) fn account() -> Account {
    *locked(&ACCOUNT)
}

pub(crate) fn lyric_video_name(address: &str) -> Option<String> {
    let titles = locked(&TITLES);
    let (_, title) = titles.iter().find(|(url, _)| url == address.trim())?;
    Some(title.clone())
}

/// Opens SongSelect's first page unseen, to see whether someone is signed
/// in. It closes again once it has shown that.
pub(crate) fn check_account() {
    let used = locked(&LYRICS).iter().any(|p| p.used.is_some());
    if used || account() == Account::Checking || start().is_err() {
        return;
    }
    let lyric = Lyric {
        url: lyric::SONGSELECT.to_string(),
        doing: Mutex::new((Driver::new(Goal::Ready, Instant::now()), Page::default())),
        watching: Mutex::default(),
        check: Mutex::new(Some(Check::new(Instant::now()))),
    };
    let shared = Arc::new(Shared {
        lyric: Some(lyric),
        ..Shared::default()
    });
    match create(lyric::SONGSELECT, &shared) {
        Ok(()) => {
            *locked(&ACCOUNT) = Account::Checking;
            locked(&LYRICS).push(shared);
            keep_looking();
        }
        Err(error) => eprintln!("{error}"),
    }
}

/// The sites' own video players that are open.
static VIDEOS: Mutex<Vec<Weak<Shared>>> = Mutex::new(Vec::new());

/// Lyric video pages that are open: on the screens, or ready for later.
static LYRICS: Mutex<Vec<Arc<Shared>>> = Mutex::new(Vec::new());

/// The open page for `url`, or a new one.
fn lyric_page(url: &str, route: &AudioRoute) -> Result<Arc<Shared>, OpenError> {
    start()?;
    let mut pages = locked(&LYRICS);
    let open = |shared: &&Arc<Shared>| shared.lyric.as_ref().is_some_and(|l| l.url == url);
    if let Some(shared) = pages.iter().find(open) {
        return Ok(shared.clone());
    }
    let lyric = Lyric {
        url: url.to_string(),
        doing: Mutex::new((Driver::new(Goal::Ready, Instant::now()), Page::default())),
        watching: Mutex::default(),
        check: Mutex::default(),
    };
    let shared = Shared::new(route, 0, Some(lyric));
    create(url, &shared)?;
    pages.push(shared.clone());
    drop(pages);
    keep_looking();
    Ok(shared)
}

/// Looks at the open pages a few times a second from now on.
fn keep_looking() {
    static LOOKING: OnceLock<()> = OnceLock::new();
    LOOKING.get_or_init(|| {
        std::thread::Builder::new()
            .name("lucerna-web-videos".into())
            .spawn(|| {
                loop {
                    std::thread::sleep(Duration::from_millis(250));
                    let mut open = locked(&LYRICS).clone();
                    locked(&VIDEOS).retain(|shared| {
                        open.extend(shared.upgrade());
                        shared.strong_count() > 0
                    });
                    for shared in open {
                        on_ui(move || look(&shared));
                    }
                }
            })
            .ok();
    });
}

/// Loads the lyric videos in `coming`, so they start at once when their
/// slides go live, and closes others that aren't on the screens.
pub(crate) fn keep_ready(coming: &[MediaRef], route: &AudioRoute) {
    let coming: Vec<&str> = coming
        .iter()
        .map(|m| m.path.trim())
        .filter(|path| lyric::is_lyric_video(path))
        .collect();
    let mut pages = locked(&LYRICS);
    if coming.is_empty() && pages.is_empty() {
        return;
    }
    pages.retain(|shared| {
        let keep = shared.lyric.as_ref().is_none_or(|l| {
            coming.contains(&l.url.as_str())
                || locked(&l.check).is_some()
                || locked(&l.doing).0.goal() != Goal::Ready
        });
        if !keep {
            shared.close();
        }
        keep
    });
    drop(pages);
    for url in coming {
        if let Err(error) = lyric_page(url, route) {
            eprintln!("{error}");
        }
    }
}

/// Opens SongSelect in a window of its own, for what doesn't work in the
/// page inside Lucerna ([`browse`]). Lyric
/// videos that were waiting for it load again when it closes.
pub(crate) fn sign_in() -> Result<(), OpenError> {
    start()?;
    #[cfg(target_os = "windows")]
    let window = WindowInfo {
        // Only the page, without Chromium's own bars.
        runtime_style: RuntimeStyle::ALLOY,
        ..WindowInfo::default().set_as_popup(Default::default(), "SongSelect Lyric Videos")
    };
    #[cfg(not(target_os = "windows"))]
    let window = WindowInfo {
        bounds: Rect {
            x: 80,
            y: 80,
            width: 1100,
            height: 800,
        },
        ..Default::default()
    };
    let mut client = SignInClient::new(SignInLife::new(()));
    let created = browser_host_create_browser(
        Some(&window),
        Some(&mut client),
        Some(&lyric::SONGSELECT.into()),
        Some(&BrowserSettings::default()),
        None,
        None,
    );
    if created == 1 {
        Ok(())
    } else {
        Err(OpenError(
            "Chromium could not open the sign-in window".into(),
        ))
    }
}

wrap_life_span_handler! {
    struct SignInLife {
        nothing: (),
    }

    impl LifeSpanHandler {
        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            after_sign_in();
        }
    }
}

/// Looks whether someone is signed in now, and loads the lyric videos that
/// were waiting for that again.
fn after_sign_in() {
    check_account();
    for shared in locked(&LYRICS).iter() {
        let Some(lyric) = &shared.lyric else { continue };
        if locked(&lyric.doing).1.signed_out {
            load(shared, &lyric.url);
        }
    }
}

wrap_client! {
    struct SignInClient {
        life: LifeSpanHandler,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<cef::LifeSpanHandler> {
            Some(self.life.clone())
        }
    }
}

fn load(shared: &Shared, url: &str) {
    if let Some(frame) = shared.browser().and_then(|b| b.main_frame()) {
        frame.load_url(Some(&url.into()));
    }
}

wrap_task! {
    struct UiTask {
        run: Arc<dyn Fn() + Send + Sync>,
    }

    impl Task {
        fn execute(&self) {
            (self.run)();
        }
    }
}

/// Runs something on CEF's UI thread, where most browser calls belong.
fn on_ui(run: impl Fn() + Send + Sync + 'static) {
    post_task(ThreadId::UI, Some(&mut UiTask::new(Arc::new(run))));
}

/// Asks the page how it is. The answer comes to [`PageAnswers`].
fn look(shared: &Arc<Shared>) {
    let Some(host) = shared.browser().and_then(|b| b.host()) else {
        return;
    };
    let Some(mut params) = dictionary_value_create() else {
        return;
    };
    let expression = match &shared.video {
        Some(video) => {
            let looping = video.looping.load(Ordering::Relaxed);
            link::LOOK.replace("LOOP", &looping.to_string())
        }
        None => lyric::LOOK.to_string(),
    };
    params.set_string(
        Some(&"expression".into()),
        Some(&expression.as_str().into()),
    );
    host.execute_dev_tools_method(0, Some(&"Runtime.evaluate".into()), Some(&mut params));
}

wrap_dev_tools_message_observer! {
    struct PageAnswers {
        shared: Arc<Shared>,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            browser: Option<&mut Browser>,
            _message_id: ::std::os::raw::c_int,
            _success: ::std::os::raw::c_int,
            result: Option<&[u8]>,
        ) {
            let answer = result
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok());
            let said = answer.as_ref().and_then(|a| a["result"]["value"].as_str());
            if let Some(video) = &self.shared.video {
                if let Some(now) = said.and_then(|s| serde_json::from_str(s).ok()) {
                    *locked(&video.now) = now;
                }
                return;
            }
            let page = said.and_then(Page::read);
            let (Some(page), Some(lyric), Some(browser)) = (page, &self.shared.lyric, browser)
            else {
                return;
            };
            let checking = locked(&lyric.check)
                .as_mut()
                .map(|check| check.step(&page, Instant::now()));
            if self.shared.used.is_some() {
                // The page the operator uses stays open, and its answer
                // changes as they sign in or out.
                match checking.flatten() {
                    Some(Account::Unknown) | None => {}
                    Some(answer) => *locked(&ACCOUNT) = answer,
                }
                if page.signed_out || page.asks {
                    *locked(&lyric.check) = Some(Check::new(Instant::now()));
                }
                return;
            }
            if let Some(answer) = checking {
                if let Some(answer) = answer {
                    *locked(&ACCOUNT) = answer;
                    let mut pages = locked(&LYRICS);
                    pages.retain(|p| !Arc::ptr_eq(p, &self.shared));
                    drop(pages);
                    self.shared.close();
                }
                return;
            }
            if page.signed_out {
                *locked(&ACCOUNT) = Account::SignedOut;
            } else if page.controls {
                // A page that was open before someone signed out keeps
                // playing, so it doesn't overrule what a check found.
                let mut account = locked(&ACCOUNT);
                if *account == Account::Unknown {
                    *account = Account::SignedIn;
                }
                drop(account);
                if let Some(name) = lyric::setlist_name(&page.title) {
                    let mut titles = locked(&TITLES);
                    titles.retain(|(url, _)| *url != lyric.url);
                    titles.push((lyric.url.clone(), name));
                }
            }
            let press = {
                let mut doing = locked(&lyric.doing);
                let press = doing.0.step(&page, Instant::now());
                doing.1 = page;
                press
            };
            match press {
                Some(Press::Key(key)) => press_key(browser, key),
                Some(Press::Reload) => load(&self.shared, &lyric.url),
                None => {}
            }
        }
    }
}

/// The arrow keys' codes on Windows, which Chromium uses everywhere.
const LEFT: u16 = 0x25;
const RIGHT: u16 = 0x27;

fn press_key(browser: &Browser, key: char) {
    let Some(host) = browser.host() else {
        return;
    };
    host.set_focus(1);
    let code = key.to_ascii_uppercase() as u16;
    for (type_, code) in [
        (KeyEventType::RAWKEYDOWN, code),
        (KeyEventType::CHAR, key as u16),
        (KeyEventType::KEYUP, code),
    ] {
        host.send_key_event(Some(&key_event(type_, code, key as u16)));
    }
}

/// A key by its Windows key code (for a character: the character), with the
/// character it types.
fn key_event(type_: KeyEventType, code: u16, typed: u16) -> KeyEvent {
    // macOS makes its own event of it, from its own code for the key.
    #[cfg(target_os = "macos")]
    let (native_key_code, typed) = match mac::key(code) {
        Some((native, own)) if type_ != KeyEventType::CHAR => (native, own),
        _ => (0, typed),
    };
    #[cfg(not(target_os = "macos"))]
    let native_key_code = 0;
    KeyEvent {
        type_,
        windows_key_code: code.into(),
        native_key_code,
        character: typed,
        unmodified_character: typed,
        ..Default::default()
    }
}

// --- CEF handlers -------------------------------------------------------

#[derive(Clone)]
struct LucernaApp;

wrap_app! {
    struct AppBuilder {
        app: LucernaApp,
    }

    impl App {
        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            turns()
        }

        fn on_before_command_line_processing(
            &self,
            _process_type: Option<&CefStringUtf16>,
            command_line: Option<&mut CommandLine>,
        ) {
            let Some(command_line) = command_line else {
                return;
            };
            // Pages on an output play their media without a click.
            command_line.append_switch_with_value(
                Some(&"autoplay-policy".into()),
                Some(&"no-user-gesture-required".into()),
            );
            // Or macOS asks for the password of the keychain, and again
            // after every update. The profile folder is the user's own.
            #[cfg(target_os = "macos")]
            command_line.append_switch(Some(&"use-mock-keychain".into()));
            command_line.append_switch(Some(&"noerrdialogs".into()));
            command_line.append_switch(Some(&"hide-crash-restore-bubble".into()));
        }
    }
}

/// Tells when Chromium wants a turn on the app's event loop, where it
/// doesn't have its own.
fn turns() -> Option<BrowserProcessHandler> {
    #[cfg(target_os = "macos")]
    return Some(mac::Turns::new(()));
    #[cfg(not(target_os = "macos"))]
    None
}

impl AppBuilder {
    fn build() -> cef::App {
        Self::new(LucernaApp)
    }
}

#[derive(Clone)]
struct PageRenderer {
    shared: Arc<Shared>,
}

wrap_render_handler! {
    struct RenderHandlerBuilder {
        handler: PageRenderer,
    }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                let used = self.handler.shared.used;
                let (width, height) = used.map_or(PAGE_SIZE, |(size, _)| size);
                rect.x = 0;
                rect.y = 0;
                rect.width = width as _;
                rect.height = height as _;
            }
        }

        fn screen_info(
            &self,
            _browser: Option<&mut Browser>,
            screen_info: Option<&mut ScreenInfo>,
        ) -> ::std::os::raw::c_int {
            let (Some((_, scale)), Some(info)) = (self.handler.shared.used, screen_info) else {
                return 0;
            };
            info.device_scale_factor = scale;
            1
        }

        fn on_paint(
            &self,
            _browser: Option<&mut Browser>,
            type_: PaintElementType,
            _dirty_rects: Option<&[Rect]>,
            buffer: *const u8,
            width: ::std::os::raw::c_int,
            height: ::std::os::raw::c_int,
        ) {
            if type_ != PaintElementType::default() || buffer.is_null() || width <= 0 || height <= 0 {
                return;
            }
            let started = Instant::now();
            let len = width as usize * height as usize * 4;
            // SAFETY: CEF passes a BGRA buffer of width × height pixels,
            // valid for the duration of this call.
            let pixels = unsafe { std::slice::from_raw_parts(buffer, len) };
            let shared = &self.handler.shared;
            let mut bgra = std::mem::take(&mut *shared.spare.lock().unwrap_or_else(|e| e.into_inner()));
            bgra.clear();
            bgra.extend_from_slice(pixels);
            let sequence = shared.frames.fetch_add(1, Ordering::Relaxed) + 1;
            let frame = Arc::new(VideoFrame {
                width: width as u32,
                height: height as u32,
                pixels: FramePixels::Bgra(bgra),
                sequence,
                ready_at: Instant::now(),
            });
            let old = shared
                .latest
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .replace(frame);
            if let Some(old) = old.and_then(|old| Arc::try_unwrap(old).ok())
                && let FramePixels::Bgra(old) = old.pixels
            {
                *shared.spare.lock().unwrap_or_else(|e| e.into_inner()) = old;
            }
            shared
                .last_cost_micros
                .store(started.elapsed().as_micros() as u64, Ordering::Relaxed);
        }
    }
}

#[derive(Clone)]
struct PageLifeSpan {
    shared: Arc<Shared>,
}

wrap_life_span_handler! {
    struct LifeSpanHandlerBuilder {
        handler: PageLifeSpan,
    }

    impl LifeSpanHandler {
        // A link that opens a window goes on in the same page when the
        // operator uses it inside Lucerna.
        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: ::std::os::raw::c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            if self.handler.shared.used.is_none() {
                return 0;
            }
            if let Some(frame) = browser.and_then(|b| b.main_frame()) {
                frame.load_url(target_url);
            }
            1
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else {
                return;
            };
            let shared = &self.handler.shared;
            let mut slot = shared.browser.lock().unwrap_or_else(|e| e.into_inner());
            if shared.closed.load(Ordering::SeqCst) {
                if let Some(host) = browser.host() {
                    host.close_browser(1);
                }
            } else {
                *slot = Some(SendBrowser(browser.clone()));
                if let (Some(watching), Some(host)) = (shared.watching(), browser.host()) {
                    let mut answers = PageAnswers::new(shared.clone());
                    *locked(watching) = host
                        .add_dev_tools_message_observer(Some(&mut answers))
                        .map(SendRegistration);
                }
            }
        }
    }
}

wrap_display_handler! {
    struct PageDisplay {
        nothing: (),
    }

    impl DisplayHandler {
        // An offscreen page waits for its new size, even an unchanged one,
        // before it is full screen.
        fn on_fullscreen_mode_change(
            &self,
            browser: Option<&mut Browser>,
            _fullscreen: ::std::os::raw::c_int,
        ) {
            if let Some(host) = browser.and_then(|b| b.host()) {
                host.was_resized();
            }
        }
    }
}

/// Where a running page sound stream goes.
enum PageSoundOut {
    /// Its own device output (no mixer).
    Direct(PacketPlayer),
    /// The mixer's Web pages strip.
    Mixed(MixerInput),
}

impl PageSoundOut {
    fn channels(&self) -> usize {
        match self {
            PageSoundOut::Direct(player) => player.channels(),
            PageSoundOut::Mixed(input) => input.channels(),
        }
    }

    fn push(&self, planes: &[&[f32]]) {
        match self {
            PageSoundOut::Direct(player) => player.push(planes),
            PageSoundOut::Mixed(input) => input.push_planar(planes),
        }
    }
}

#[derive(Clone)]
struct PageSound {
    shared: Arc<Shared>,
}

wrap_request_handler! {
    struct PageRequests {
        loads: ResourceRequestHandler,
    }

    impl RequestHandler {
        // Only the page itself: what it loads has the page to name.
        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            is_navigation: ::std::os::raw::c_int,
            _is_download: ::std::os::raw::c_int,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<cef::ResourceRequestHandler> {
            let url = CefString::from(&request?.url()).to_string();
            let player = PLAYERS.iter().any(|p| url.starts_with(p));
            (is_navigation == 1 && player).then(|| self.loads.clone())
        }
    }
}

/// The players that are told which app they are in.
const PLAYERS: [&str; 2] = [
    "https://www.youtube.com/embed/",
    "https://player.vimeo.com/video/",
];

wrap_resource_request_handler! {
    struct PageLoads {
        nothing: (),
    }

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            if let Some(request) = request {
                request.set_referrer(Some(&REFERER.into()), ReferrerPolicy::NEVER_CLEAR_REFERRER);
            }
            ReturnValue::CONTINUE
        }
    }
}

wrap_audio_handler! {
    struct AudioHandlerBuilder {
        handler: PageSound,
    }

    impl AudioHandler {
        // Returning 1 takes the page's sound instead of letting Chromium
        // play it on the system default device. CEF fills in the format.
        fn audio_parameters(
            &self,
            _browser: Option<&mut Browser>,
            _params: Option<&mut AudioParameters>,
        ) -> ::std::os::raw::c_int {
            1
        }

        fn on_audio_stream_started(
            &self,
            _browser: Option<&mut Browser>,
            params: Option<&AudioParameters>,
            channels: ::std::os::raw::c_int,
        ) {
            let shared = &self.handler.shared;
            let rate = params.map_or(0, |p| p.sample_rate.max(0) as u32);
            let route = shared.route.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let channels = channels.max(0) as usize;
            let started = match route {
                Some(AudioRoute::Mixer(mixer)) => mixer
                    .connect(SourceKind::Web, rate, channels, &shared.trim)
                    .map(PageSoundOut::Mixed),
                Some(AudioRoute::Device(output)) => {
                    PacketPlayer::start(rate, channels, &output).map(PageSoundOut::Direct)
                }
                None => return,
            };
            let mut sound = shared.sound.lock().unwrap_or_else(|e| e.into_inner());
            match started {
                Ok(player) => *sound = Some(player),
                Err(error) => {
                    *sound = None;
                    *shared.sound_error.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(error.to_string());
                }
            }
        }

        fn on_audio_stream_packet(
            &self,
            _browser: Option<&mut Browser>,
            data: *mut *const f32,
            frames: ::std::os::raw::c_int,
            _pts: i64,
        ) {
            let shared = &self.handler.shared;
            let sound = shared.sound.lock().unwrap_or_else(|e| e.into_inner());
            let Some(sound) = sound.as_ref() else {
                return;
            };
            if data.is_null() || frames <= 0 {
                return;
            }
            let channels = sound.channels();
            // SAFETY: CEF passes one pointer per channel (the count given in
            // on_audio_stream_started), each to `frames` samples, valid for
            // the duration of this call.
            let planes: Vec<&[f32]> = unsafe {
                std::slice::from_raw_parts(data, channels)
                    .iter()
                    .filter(|plane| !plane.is_null())
                    .map(|plane| std::slice::from_raw_parts(*plane, frames as usize))
                    .collect()
            };
            sound.push(&planes);
        }

        fn on_audio_stream_stopped(&self, _browser: Option<&mut Browser>) {
            self.handler
                .shared
                .sound
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
        }

        fn on_audio_stream_error(&self, _browser: Option<&mut Browser>, message: Option<&CefString>) {
            let shared = &self.handler.shared;
            shared.sound.lock().unwrap_or_else(|e| e.into_inner()).take();
            *shared.sound_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(
                message.map_or_else(|| "Chromium reported a sound error".into(), |m| m.to_string()),
            );
        }
    }
}

wrap_client! {
    struct ClientBuilder {
        render_handler: RenderHandler,
        life_span_handler: LifeSpanHandler,
        audio_handler: AudioHandler,
        display_handler: DisplayHandler,
        request_handler: RequestHandler,
    }

    impl Client {
        fn display_handler(&self) -> Option<cef::DisplayHandler> {
            Some(self.display_handler.clone())
        }

        fn request_handler(&self) -> Option<cef::RequestHandler> {
            Some(self.request_handler.clone())
        }

        fn audio_handler(&self) -> Option<cef::AudioHandler> {
            Some(self.audio_handler.clone())
        }

        fn render_handler(&self) -> Option<cef::RenderHandler> {
            Some(self.render_handler.clone())
        }

        fn life_span_handler(&self) -> Option<cef::LifeSpanHandler> {
            Some(self.life_span_handler.clone())
        }
    }
}

impl ClientBuilder {
    fn build(shared: Arc<Shared>) -> Client {
        Self::new(
            RenderHandlerBuilder::new(PageRenderer {
                shared: shared.clone(),
            }),
            LifeSpanHandlerBuilder::new(PageLifeSpan {
                shared: shared.clone(),
            }),
            AudioHandlerBuilder::new(PageSound { shared }),
            PageDisplay::new(()),
            PageRequests::new(PageLoads::new(())),
        )
    }
}
