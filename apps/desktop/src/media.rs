//! Background video for the live slide.
//!
//! [`Media`] keeps one player for the live slide's background and turns its
//! newest frame into a GPUI image once, for every window that draws it. Old
//! images are freed as soon as a newer one exists, so long playback doesn't
//! fill GPU memory (M3 proposal, "frame layer").
//!
//! It also keeps the numbers for the F9 measurement overlay.

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{Context, Entity, RenderImage, Subscription, Task};
use image::{Frame, RgbaImage};
use lucerna_core::MediaRef;
use lucerna_media::{
    AudioDevice, AudioOutput, AudioRoute, Backend, MIXES, Meter, MixOutput, Mixer, Player,
    PlayerState, PlayerStats, SourceKind, StripLevel,
};
use lucerna_storage::settings::Settings;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::{live::Live, settings::AppSettings};

/// The media layer's audio settings from the app settings.
fn audio_output(settings: &AppSettings) -> AudioOutput {
    let settings = settings.get();
    AudioOutput {
        device: settings.audio_device.clone(),
        volume: settings.volume,
        muted: settings.muted,
    }
}

/// How far back the per-second numbers look.
const WINDOW: Duration = Duration::from_secs(1);

/// The live background player and the image made from its newest frame.
pub struct Media {
    live: Entity<Live>,
    backend: Backend,
    current: Option<Current>,
    last_error: Option<String>,
    overlay: bool,
    measure: Measure,
    /// Device, volume and mute from the app settings.
    output: AudioOutput,
    /// What players were last told: the chosen device while it is
    /// connected, the system default while it isn't.
    applied: AudioOutput,
    /// The app settings, for the mixer's strips, extra mixes and sound
    /// delay.
    setup: Settings,
    /// The mixer every player's sound goes through, or `None` if it
    /// couldn't start (then players play straight to the device).
    mixer: Option<Mixer>,
    /// The computer's audio outputs, once listed.
    devices: Option<Vec<AudioDevice>>,
    /// The device listing running now, if any.
    listing: Option<Task<()>>,
    _device_poll: Task<()>,
    /// The media loop playing on the background layer, if any.
    media_loop: Option<MediaLoop>,
    _observe: Subscription,
    _observe_settings: Subscription,
    _watch: Task<()>,
}

/// A folder of videos and images playing one after another on the
/// background layer.
struct MediaLoop {
    /// The folder's name, for the operator.
    folder: String,
    playlist: lucerna_core::Playlist,
    /// What the loop put on the background layer.
    item: MediaRef,
    /// When that item went up.
    since: Instant,
}

/// What the operator sees of a running media loop.
#[derive(Debug, Clone)]
pub struct LoopStatus {
    /// The folder's name.
    pub folder: String,
    /// The file playing, by name.
    pub file: String,
    /// Which file of the round, from 1.
    pub position: usize,
    /// How many files the folder has.
    pub count: usize,
}

/// How often Media looks for audio devices coming and going.
const DEVICE_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// How often Media checks whether the player started or stopped moving.
const WATCH_INTERVAL: Duration = Duration::from_millis(100);

struct Current {
    media: MediaRef,
    player: Box<dyn Player>,
    image: Option<Arc<RenderImage>>,
    sequence: Option<u64>,
}

impl Media {
    /// Starts following the live slide's background.
    pub fn new(live: Entity<Live>, settings: Entity<AppSettings>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&live, |media, _, cx| media.sync(cx));
        let observe_settings = cx.observe(&settings, |media, settings, cx| {
            let output = audio_output(settings.read(cx));
            media.setup = settings.read(cx).get().clone();
            media.follow_loop_shuffle();
            media.set_output(output, cx);
            media.apply_mixer_setup();
        });
        let output = audio_output(settings.read(cx));
        let setup = settings.read(cx).get().clone();
        // Outputs redraw every display frame only while video moves. Tell
        // them whenever that changes (a video starting, ending, pausing or
        // looping), or an output that stopped redrawing would freeze on its
        // last frame until something else made it redraw.
        let watch = cx.spawn(async move |this, cx| {
            let mut was_animating = false;
            loop {
                cx.background_executor().timer(WATCH_INTERVAL).await;
                let alive = this.update(cx, |media, cx| {
                    media.tick_loop(cx);
                    let animating = media.animating();
                    if animating != was_animating {
                        was_animating = animating;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        // Notice devices being unplugged or plugged back in.
        let device_poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(DEVICE_POLL_INTERVAL).await;
                let alive = this.update(cx, |media, cx| media.poll_devices(cx));
                if alive.is_err() {
                    break;
                }
            }
        });
        let mut media = Self {
            live,
            backend: Backend::available()
                .first()
                .copied()
                .unwrap_or(Backend::Gstreamer),
            current: None,
            last_error: None,
            overlay: false,
            measure: Measure::new(),
            mixer: match Mixer::start(&output) {
                Ok(mixer) => Some(mixer),
                Err(error) => {
                    eprintln!("Mixer didn't start, playing straight to the device: {error}");
                    None
                }
            },
            applied: output.clone(),
            setup,
            output,
            devices: None,
            listing: None,
            media_loop: None,
            _device_poll: device_poll,
            _observe: observe,
            _observe_settings: observe_settings,
            _watch: watch,
        };
        media.apply_mixer_setup();
        media.sync(cx);
        media.refresh_devices(cx);
        media
    }

    /// Lists the computer's audio outputs again, in the background (it
    /// can take a moment). Runs every second, so devices being unplugged or
    /// plugged back in are noticed; "Refresh list" runs it at once.
    pub fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        let listing = cx
            .background_executor()
            .spawn(async { lucerna_media::output_devices() });
        self.listing = Some(cx.spawn(async move |this, cx| {
            let listed = listing.await;
            let _ = this.update(cx, |media, cx| {
                media.listing = None;
                let devices = match listed {
                    Ok(devices) => devices,
                    // Keep the last good list rather than declaring every
                    // device gone because one listing failed.
                    Err(_) if media.devices.is_some() => return,
                    Err(error) => {
                        media.last_error = Some(error.to_string());
                        Vec::new()
                    }
                };
                if media.devices.as_ref() != Some(&devices) {
                    media.devices = Some(devices);
                    media.apply_output(cx);
                    media.apply_mixer_setup();
                    cx.notify();
                }
            });
        }));
    }

    fn poll_devices(&mut self, cx: &mut Context<Self>) {
        if self.listing.is_none() {
            self.refresh_devices(cx);
        }
    }

    /// Whether the chosen device is known to be disconnected.
    fn chosen_missing(&self) -> bool {
        match (&self.output.device, &self.devices) {
            (Some(id), Some(devices)) => !devices.iter().any(|d| &d.id == id),
            _ => false,
        }
    }

    /// The output players should use now: the chosen device, or the system
    /// default while the chosen one is disconnected.
    fn effective_output(&self) -> AudioOutput {
        let mut output = self.output.clone();
        if self.chosen_missing() {
            output.device = None;
        }
        output
    }

    fn apply_output(&mut self, _cx: &mut Context<Self>) {
        let output = self.effective_output();
        if output == self.applied {
            return;
        }
        self.applied = output;
        if let Some(mixer) = &self.mixer {
            if let Err(error) = mixer.set_main_output(&self.applied, self.setup.channel_pair) {
                self.last_error = Some(error.to_string());
            }
        } else if let Some(current) = &self.current {
            current.player.set_audio(&self.applied);
        }
    }

    /// Where new players send their sound.
    fn route(&self) -> AudioRoute {
        match &self.mixer {
            Some(mixer) => AudioRoute::Mixer(mixer.clone()),
            None => AudioRoute::Device(self.applied.clone()),
        }
    }

    /// The computer's audio outputs, or `None` while they are being listed.
    pub fn devices(&self) -> Option<&[AudioDevice]> {
        self.devices.as_deref()
    }

    /// Whether the playing media couldn't find the chosen device and plays
    /// on the system default instead.
    pub fn device_missing(&self) -> bool {
        self.chosen_missing()
            || self
                .mixer
                .as_ref()
                .is_some_and(|mixer| mixer.device_missing(0))
            || self
                .current
                .as_ref()
                .is_some_and(|c| c.player.audio_device_missing())
    }

    /// Whether a device is known to be disconnected.
    fn is_unplugged(&self, device: Option<&String>) -> bool {
        match (device, &self.devices) {
            (Some(id), Some(devices)) => !devices.iter().any(|d| &d.id == id),
            _ => false,
        }
    }

    /// Whether extra mix `index` (0 is Mix 2) is on but can't reach its
    /// chosen device, so it plays on the system default.
    pub fn mix_device_missing(&self, index: usize) -> bool {
        let mix = self.setup.mix(index);
        mix.enabled
            && (self.is_unplugged(mix.device.as_ref())
                || self
                    .mixer
                    .as_ref()
                    .is_some_and(|mixer| mixer.device_missing(index + 1)))
    }

    /// Applies the strips, extra mixes and sound delay from the settings.
    fn apply_mixer_setup(&mut self) {
        let Some(mixer) = &self.mixer else {
            return;
        };
        for (kind, strip) in [
            (SourceKind::Video, &self.setup.strips.video),
            (SourceKind::Web, &self.setup.strips.web),
        ] {
            mixer.set_strip(
                kind,
                StripLevel {
                    volume: strip.volume,
                    muted: strip.muted,
                },
            );
            for index in 0..MIXES {
                mixer.set_send(kind, index, strip.sends_to(index));
            }
        }
        for index in 0..MIXES - 1 {
            let mix = self.setup.mix(index);
            let device = if self.is_unplugged(mix.device.as_ref()) {
                None
            } else {
                mix.device.clone()
            };
            let output = MixOutput {
                enabled: mix.enabled,
                output: AudioOutput {
                    device,
                    volume: mix.volume,
                    muted: mix.muted,
                },
                pair: mix.channel_pair,
            };
            if let Err(error) = mixer.set_mix(index + 1, &output) {
                self.last_error = Some(error.to_string());
            }
        }
        if let Err(error) = mixer.set_main_output(&self.applied, self.setup.channel_pair) {
            self.last_error = Some(error.to_string());
        }
        mixer.set_sound_delay(self.setup.sound_delay_ms);
    }

    /// Whether any mixer meter shows sound, so the operator window keeps
    /// its meters moving.
    pub fn sound_moving(&self) -> bool {
        self.mixer.as_ref().is_some_and(|mixer| {
            SourceKind::ALL
                .iter()
                .map(|kind| Meter::Strip(*kind))
                .chain((0..MIXES).map(Meter::Mix))
                .any(|meter| mixer.peak(meter).is_some_and(|db| db > -70.0))
        })
    }

    /// The mixer, if it is running.
    pub fn mixer(&self) -> Option<&Mixer> {
        self.mixer.as_ref()
    }

    fn set_output(&mut self, output: AudioOutput, cx: &mut Context<Self>) {
        if output == self.output {
            return;
        }
        self.output = output;
        self.apply_output(cx);
        cx.notify();
    }

    /// What the background layer plays, whether or not the output is
    /// blanked: blank hides the video but keeps it playing, so it comes back
    /// in step. Images need no player: outputs draw them themselves.
    fn wanted(&self, cx: &Context<Self>) -> Option<MediaRef> {
        self.live
            .read(cx)
            .snapshot()
            .background
            .clone()
            .filter(|media| !is_image(&media.path))
    }

    /// Starts, keeps or stops the player to match the background layer. The
    /// same video on the next slide keeps playing without a restart.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let wanted = self.wanted(cx);
        if let (Some(current), Some(wanted)) = (self.current.as_mut(), wanted.as_ref())
            && current.media.same_source(wanted)
        {
            // Same video or page: only its trim may have changed, which
            // doesn't need it opened again.
            if current.media.trim_db != wanted.trim_db {
                current.player.set_trim(wanted.trim_db);
                current.media.trim_db = wanted.trim_db;
            }
            return;
        }
        if self.current.is_none() && wanted.is_none() {
            return;
        }
        if let Some(image) = self.current.take().and_then(|old| old.image) {
            cx.drop_image(image, None);
        }
        self.measure.reset();
        if let Some(media) = wanted {
            match lucerna_media::open(&media, self.backend, &self.route()) {
                Ok(player) => {
                    self.last_error = None;
                    self.current = Some(Current {
                        media,
                        player,
                        image: None,
                        sequence: None,
                    });
                }
                Err(error) => self.last_error = Some(format!("{}: {error}", media.path)),
            }
        }
        cx.notify();
    }

    /// Puts `path` on the background layer, behind every slide, until a
    /// slide asks for another background or the layer is cleared.
    pub fn replace_with(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.set_background(Some(MediaRef::looping(path.to_string_lossy())), cx);
    }

    /// Puts `media` on the background layer, or clears it with `None`.
    pub fn set_background(&mut self, media: Option<MediaRef>, cx: &mut Context<Self>) {
        self.live.update(cx, |live, cx| {
            live.apply(lucerna_core::Command::SetBackground(media), cx);
        });
        self.sync(cx);
    }

    /// The backend new videos play with.
    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// Switches backend, restarting the current video with it.
    pub fn set_backend(&mut self, backend: Backend, cx: &mut Context<Self>) {
        if backend == self.backend {
            return;
        }
        self.backend = backend;
        if let Some(image) = self.current.take().and_then(|old| old.image) {
            cx.drop_image(image, None);
        }
        self.sync(cx);
        cx.notify();
    }

    /// Shows a web address behind every slide, like an opened video. Text
    /// that isn't a web address is reported, not opened.
    #[cfg(all(feature = "web", not(target_os = "macos")))]
    pub fn show_web_address(&mut self, text: &str, cx: &mut Context<Self>) {
        let address = if text.contains("://") {
            text.to_string()
        } else {
            format!("https://{text}")
        };
        let media = MediaRef::looping(address);
        if text.is_empty()
            || text.contains(char::is_whitespace)
            || !lucerna_media::web::is_web(&media)
        {
            self.last_error = Some("Copy a web address first, then click again".into());
            cx.notify();
            return;
        }
        self.set_background(Some(media), cx);
    }

    /// Starts playing `files` from the folder named `folder` one after
    /// another on the background layer, starting over at the end.
    pub fn start_loop(&mut self, folder: String, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let files: Vec<String> = files
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        let playlist = lucerna_core::Playlist::new(files, self.setup.loop_shuffle, seed);
        let Some(first) = playlist.current().map(loop_item) else {
            self.last_error = Some(format!("{folder} has no videos or images to loop"));
            cx.notify();
            return;
        };
        self.media_loop = Some(MediaLoop {
            folder,
            playlist,
            item: first.clone(),
            since: Instant::now(),
        });
        self.set_background(Some(first), cx);
    }

    /// Stops the media loop and clears the background layer.
    pub fn stop_loop(&mut self, cx: &mut Context<Self>) {
        if self.media_loop.take().is_some() {
            self.set_background(None, cx);
        }
    }

    /// Moves the media loop to its next file now.
    pub fn skip_loop(&mut self, cx: &mut Context<Self>) {
        let Some(media_loop) = self.media_loop.as_mut() else {
            return;
        };
        let Some(next) = media_loop.playlist.advance().map(loop_item) else {
            return;
        };
        // The same video again (a folder of one) must start from the top.
        if self
            .current
            .as_ref()
            .is_some_and(|c| c.media.same_source(&next))
            && let Some(image) = self.current.take().and_then(|old| old.image)
        {
            cx.drop_image(image, None);
        }
        media_loop.item = next.clone();
        media_loop.since = Instant::now();
        self.set_background(Some(next), cx);
    }

    /// Turns the running loop's shuffle on or off (the setting is the
    /// app's; this follows it).
    fn follow_loop_shuffle(&mut self) {
        let shuffle = self.setup.loop_shuffle;
        if let Some(media_loop) = self.media_loop.as_mut() {
            media_loop.playlist.set_shuffle(shuffle);
        }
    }

    /// Runs ten times a second: ends the loop if something else took the
    /// background layer, and moves on when a video ends or an image's
    /// time is up.
    fn tick_loop(&mut self, cx: &mut Context<Self>) {
        let Some(media_loop) = self.media_loop.as_ref() else {
            return;
        };
        let background = self.live.read(cx).snapshot().background.clone();
        if background.as_ref() != Some(&media_loop.item) {
            // Cleared, or a slide brought its own background: the loop is
            // done.
            self.media_loop = None;
            cx.notify();
            return;
        }
        let done = if is_image(&media_loop.item.path) {
            media_loop.since.elapsed()
                >= Duration::from_secs(u64::from(self.setup.loop_image_seconds.max(1)))
        } else {
            self.current.as_ref().is_some_and(|c| {
                c.media.same_source(&media_loop.item)
                    && matches!(
                        c.player.state(),
                        PlayerState::Ended | PlayerState::Failed(_)
                    )
            }) || (self.current.is_none() && media_loop.since.elapsed() > Duration::from_secs(2))
        };
        if done {
            self.skip_loop(cx);
        }
    }

    /// The media loop playing now, if any.
    pub fn loop_status(&self) -> Option<LoopStatus> {
        let media_loop = self.media_loop.as_ref()?;
        Some(LoopStatus {
            folder: media_loop.folder.clone(),
            file: std::path::Path::new(&media_loop.item.path)
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            position: media_loop.playlist.position() + 1,
            count: media_loop.playlist.len(),
        })
    }

    /// Clears the background layer.
    pub fn clear_background(&mut self, cx: &mut Context<Self>) {
        self.set_background(None, cx);
    }

    /// What the background layer holds when it isn't the live slide's own
    /// background: something the operator put there with Play now.
    pub fn replacement(&self, cx: &gpui::App) -> Option<MediaRef> {
        let snapshot = self.live.read(cx).snapshot();
        let background = snapshot.background.clone()?;
        let own = snapshot
            .current_slide()
            .and_then(|slide| slide.background.as_ref());
        (own != Some(&background)).then_some(background)
    }

    /// The video playing now, if any.
    pub fn playing(&self) -> Option<&MediaRef> {
        self.current.as_ref().map(|c| &c.media)
    }

    /// Whether windows showing video should redraw every display frame.
    pub fn animating(&self) -> bool {
        self.current.as_ref().is_some_and(|c| {
            matches!(
                c.player.state(),
                PlayerState::Playing | PlayerState::Loading
            )
        })
    }

    /// The newest frame as an image. Converts each frame once, however many
    /// windows ask, and frees the image it replaces.
    /// What the background layer shows now: a still image, or the
    /// player's newest frame.
    pub fn backdrop(&mut self, cx: &mut Context<Self>) -> Option<crate::slide::Backdrop> {
        let background = self.live.read(cx).snapshot().background.clone()?;
        if is_image(&background.path) {
            return Some(crate::slide::Backdrop::Image(background.path.into()));
        }
        self.frame(cx).map(crate::slide::Backdrop::Frame)
    }

    pub fn frame(&mut self, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let current = self.current.as_mut()?;
        let Some(frame) = current.player.latest_frame() else {
            return current.image.clone();
        };
        if current.sequence == Some(frame.sequence) {
            return current.image.clone();
        }
        let started = Instant::now();
        let Some(buffer) = RgbaImage::from_raw(frame.width, frame.height, frame.bgra.clone())
        else {
            return current.image.clone();
        };
        let image = Arc::new(RenderImage::new([Frame::new(buffer)]));
        let skipped = current
            .sequence
            .map_or(0, |last| frame.sequence.saturating_sub(last + 1));
        self.measure
            .new_frame(skipped, started.elapsed(), frame.ready_at.elapsed());
        current.sequence = Some(frame.sequence);
        if let Some(old) = current.image.replace(image.clone()) {
            cx.drop_image(old, None);
        }
        Some(image)
    }

    /// Called by the audience output each time it draws, to measure how
    /// often outputs redraw.
    pub fn audience_drew(&mut self) {
        self.measure.audience_drew();
    }

    /// Error from the last video that failed to open or play.
    pub fn last_error(&self) -> Option<String> {
        if let Some(PlayerState::Failed(message)) = self.current.as_ref().map(|c| c.player.state())
        {
            return Some(message);
        }
        self.last_error.clone()
    }

    /// Whether the F9 overlay is on.
    pub fn overlay(&self) -> bool {
        self.overlay
    }

    /// Turns the F9 overlay on or off.
    pub fn toggle_overlay(&mut self, cx: &mut Context<Self>) {
        self.overlay = !self.overlay;
        cx.notify();
    }

    /// The overlay's lines, also used by "Copy measurements".
    pub fn measurements(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        let Some(current) = &self.current else {
            lines.push("No video playing".into());
            lines.push(format!("App CPU: {}", self.measure.cpu()));
            return lines;
        };
        let stats: PlayerStats = current.player.stats();
        let state = current.player.state();
        let name = if current.media.path.starts_with("data:") {
            "built-in web page"
        } else {
            file_name(&current.media.path)
        };
        lines.push(format!("Video: {name}"));
        lines.push(format!(
            "Backend: {} · state {state:?} · video decoding {}",
            stats.backend,
            stats.hardware_decoding.as_deref().unwrap_or("unknown")
        ));
        if let Some((w, h)) = stats.video_size {
            let fps = stats.file_fps.map_or("?".into(), |f| format!("{f:.2}"));
            lines.push(format!("Size: {w}×{h} at {fps} fps"));
        }
        let m = &mut self.measure;
        m.prune();
        lines.push(format!(
            "New frames shown: {} per second (output redraws {} per second)",
            m.frames.len(),
            m.draws.len()
        ));
        lines.push(format!(
            "Frames skipped by us: {} last second, {} since start",
            m.skipped_recent(),
            m.skipped_total
        ));
        lines.push(format!(
            "Dropped by player: decoder {}, output {}",
            opt(stats.decoder_drops),
            opt(stats.output_drops)
        ));
        lines.push(format!(
            "Frame cost: player {:.1} ms, image {:.1} ms; decode to screen {:.1} ms",
            ms(stats.last_frame_cost),
            ms(m.last_convert),
            ms(m.last_latency)
        ));
        lines.push(format!("App CPU: {}", m.cpu()));
        lines.push(sound_path(self.mixer.as_ref(), self.backend));
        lines
    }
}

/// How sound travels, for the overlay: through the mixer (and how long
/// video is held back to stay in step), or straight to the device.
fn sound_path(mixer: Option<&Mixer>, backend: Backend) -> String {
    match mixer {
        Some(_) if backend == Backend::Mpv => {
            "Sound: libmpv plays straight to the device (not through the mixer)".into()
        }
        Some(mixer) => format!(
            "Sound: through the mixer ({:.0} ms); video held back {:.0} ms to match",
            ms(mixer.delay()),
            mixer.video_hold_back_ms()
        ),
        None => "Sound: straight to the device (mixer not running)".into(),
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn opt(value: Option<i64>) -> String {
    value.map_or("?".into(), |v| v.to_string())
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

/// Rolling numbers for the overlay.
struct Measure {
    frames: VecDeque<(Instant, u64)>,
    draws: VecDeque<Instant>,
    skipped_total: u64,
    last_convert: Duration,
    last_latency: Duration,
    system: Option<System>,
    /// When CPU time was last read, and the app's total CPU time then (ms).
    cpu_checked: Option<(Instant, u64)>,
    cpu: Option<f32>,
}

impl Measure {
    fn new() -> Self {
        Self {
            frames: VecDeque::new(),
            draws: VecDeque::new(),
            skipped_total: 0,
            last_convert: Duration::ZERO,
            last_latency: Duration::ZERO,
            system: System::new().ok(),
            cpu_checked: None,
            cpu: None,
        }
    }

    /// Clears the video numbers for a new video; CPU keeps its history.
    fn reset(&mut self) {
        self.frames.clear();
        self.draws.clear();
        self.skipped_total = 0;
        self.last_convert = Duration::ZERO;
        self.last_latency = Duration::ZERO;
    }

    fn new_frame(&mut self, skipped: u64, convert: Duration, latency: Duration) {
        self.frames.push_back((Instant::now(), skipped));
        self.skipped_total += skipped;
        self.last_convert = convert;
        self.last_latency = latency;
        self.prune();
    }

    fn audience_drew(&mut self) {
        self.draws.push_back(Instant::now());
        self.prune();
    }

    fn prune(&mut self) {
        let now = Instant::now();
        while self
            .frames
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) > WINDOW)
        {
            self.frames.pop_front();
        }
        while self
            .draws
            .front()
            .is_some_and(|t| now.duration_since(*t) > WINDOW)
        {
            self.draws.pop_front();
        }
    }

    fn skipped_recent(&self) -> u64 {
        self.frames.iter().map(|(_, s)| s).sum()
    }

    /// The app's CPU use, as a share of one core (100% = one core busy),
    /// from the change in its total CPU time over about a second. Starts
    /// counting when the overlay first asks, so the first second reads
    /// "measuring…".
    fn cpu(&mut self) -> String {
        let now = Instant::now();
        let due = self
            .cpu_checked
            .is_none_or(|(t, _)| now.duration_since(t) >= WINDOW);
        if due && let Some(system) = &mut self.system {
            let pid = Pid::from_u32(std::process::id());
            system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[pid]),
                false,
                ProcessRefreshKind::nothing().with_cpu(),
            );
            if let Some(total) = system.process(pid).map(|p| p.accumulated_cpu_time()) {
                if let Some((then, before)) = self.cpu_checked {
                    let wall = now.duration_since(then).as_secs_f32() * 1000.0;
                    let used = total.saturating_sub(before) as f32;
                    self.cpu = Some(used / wall * 100.0);
                }
                self.cpu_checked = Some((now, total));
            }
        }
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        match self.cpu {
            Some(cpu) => format!(
                "{cpu:.0}% of one core ({:.0}% of all {cores})",
                cpu / cores as f32
            ),
            None => "measuring…".into(),
        }
    }
}

/// Whether `path` names a still image, which outputs draw without a player.
/// What a loop puts on the background layer for `path`: a video plays once
/// (the loop moves on when it ends); an image just stays up.
fn loop_item(path: &str) -> MediaRef {
    MediaRef {
        path: path.to_string(),
        looping: false,
        trim_db: 0,
    }
}

pub fn is_image(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [
        ".jpg", ".jpeg", ".png", ".gif", ".bmp", ".webp", ".tif", ".tiff",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}
