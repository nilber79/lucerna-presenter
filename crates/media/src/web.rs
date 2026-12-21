//! Web pages through Chromium (CEF) offscreen rendering (M3 step 3).
//!
//! CEF draws the page into memory and hands us BGRA frames in `on_paint`,
//! which become [`VideoFrame`]s like any video, so a page shows wherever a
//! video can. CEF runs its own UI thread (`multi_threaded_message_loop`),
//! so nothing here depends on the app's event loop. That mode doesn't exist
//! on macOS, which is why this module is left out there for now.
//!
//! CEF starts helper processes (renderer, GPU, network) by running this
//! same program again with a `--type` switch. The app's `main` must call
//! [`run_helper_process`] before anything else and exit with its code.

#![allow(unsafe_code)]

use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use cef::{args::Args, *};
use lucerna_core::MediaRef;

use crate::{
    AudioOutput, AudioRoute, OpenError, Player, PlayerState, PlayerStats, VideoFrame,
    audio::PacketPlayer,
    mixer::{MixerInput, SourceKind, Trim},
};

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

/// Starts CEF once, on the first page. Must run on the app's main thread.
fn start() -> Result<(), OpenError> {
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
    STARTED
        .get_or_init(|| {
            let args = Args::new();
            let cache = std::env::temp_dir().join("lucerna-web-cache");
            let runtime = runtime_dir();
            let settings = Settings {
                resources_dir_path: runtime.to_string_lossy().as_ref().into(),
                locales_dir_path: runtime.join("locales").to_string_lossy().as_ref().into(),
                windowless_rendering_enabled: 1,
                multi_threaded_message_loop: 1,
                no_sandbox: 1,
                root_cache_path: cache.to_string_lossy().as_ref().into(),
                log_severity: LogSeverity::ERROR,
                ..Default::default()
            };
            let mut app = AppBuilder::build();
            let ok = initialize(
                Some(args.as_main_args()),
                Some(&settings),
                Some(&mut app),
                std::ptr::null_mut(),
            );
            if ok == 1 {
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
}

/// CEF objects are reference counted with thread-safe counts, and the
/// browser-host calls made through this (`close_browser`) may be made on any
/// thread.
struct SendBrowser(Browser);
// SAFETY: see above; the browser is only used to close it.
unsafe impl Send for SendBrowser {}

/// A web page drawn offscreen.
pub struct WebPage {
    shared: Arc<Shared>,
}

impl WebPage {
    /// Starts CEF if needed and opens the page.
    pub fn open(media: &MediaRef, route: &AudioRoute) -> Result<Self, OpenError> {
        start()?;
        let shared = Arc::new(Shared {
            route: Mutex::new(Some(route.clone())),
            trim: Trim::new(media.trim_db),
            ..Shared::default()
        });
        let url = page_url(&media.path)?;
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
            Some(&url.as_str().into()),
            Some(&settings),
            None,
            None,
        );
        if created != 1 {
            return Err(OpenError(format!("Chromium could not open {}", media.path)));
        }
        Ok(Self { shared })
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
    fn play(&self) {}

    fn pause(&self) {}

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
        if self.shared.frames.load(Ordering::Relaxed) == 0 {
            PlayerState::Loading
        } else {
            PlayerState::Playing
        }
    }

    fn latest_frame(&self) -> Option<Arc<VideoFrame>> {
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
        self.shared.closed.store(true, Ordering::SeqCst);
        let browser = self
            .shared
            .browser
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(host) = browser.and_then(|b| b.0.host()) {
            host.close_browser(1);
        }
        self.shared
            .sound
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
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
            command_line.append_switch(Some(&"noerrdialogs".into()));
            command_line.append_switch(Some(&"hide-crash-restore-bubble".into()));
        }
    }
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
                rect.x = 0;
                rect.y = 0;
                rect.width = PAGE_SIZE.0 as _;
                rect.height = PAGE_SIZE.1 as _;
            }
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
            // Offscreen pages can leave alpha at 0; outputs are opaque.
            for pixel in bgra.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
            let sequence = shared.frames.fetch_add(1, Ordering::Relaxed) + 1;
            let frame = Arc::new(VideoFrame {
                width: width as u32,
                height: height as u32,
                bgra,
                sequence,
                ready_at: Instant::now(),
            });
            let old = shared
                .latest
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .replace(frame);
            if let Some(old) = old.and_then(|old| Arc::try_unwrap(old).ok()) {
                *shared.spare.lock().unwrap_or_else(|e| e.into_inner()) = old.bgra;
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
    }

    impl Client {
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
        )
    }
}
