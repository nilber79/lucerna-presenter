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
use lucerna_core::{Cursor, MediaRef};
use lucerna_media::{AudioDevice, AudioOutput, Backend, Player, PlayerState, PlayerStats};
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
    /// A video the operator opened, used behind every slide instead of the
    /// slides' own backgrounds.
    replacement: Option<MediaRef>,
    /// The live slide when the replacement was opened. Moving to another
    /// slide that has its own background ends the replacement.
    replaced_at: Option<Cursor>,
    current: Option<Current>,
    last_error: Option<String>,
    overlay: bool,
    measure: Measure,
    /// Device, volume and mute from the app settings.
    output: AudioOutput,
    /// What players were last told: the chosen device while it is
    /// connected, the system default while it isn't.
    applied: AudioOutput,
    /// The computer's audio outputs, once listed.
    devices: Option<Vec<AudioDevice>>,
    /// The device listing running now, if any.
    listing: Option<Task<()>>,
    _device_poll: Task<()>,
    _observe: Subscription,
    _observe_settings: Subscription,
    _watch: Task<()>,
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
            media.set_output(output, cx);
        });
        let output = audio_output(settings.read(cx));
        // Outputs redraw every display frame only while video moves. Tell
        // them whenever that changes (a video starting, ending, pausing or
        // looping), or an output that stopped redrawing would freeze on its
        // last frame until something else made it redraw.
        let watch = cx.spawn(async move |this, cx| {
            let mut was_animating = false;
            loop {
                cx.background_executor().timer(WATCH_INTERVAL).await;
                let alive = this.update(cx, |media, cx| {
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
            replacement: None,
            replaced_at: None,
            current: None,
            last_error: None,
            overlay: false,
            measure: Measure::new(),
            applied: output.clone(),
            output,
            devices: None,
            listing: None,
            _device_poll: device_poll,
            _observe: observe,
            _observe_settings: observe_settings,
            _watch: watch,
        };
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
        if let Some(current) = &self.current {
            current.player.set_audio(&self.applied);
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
                .current
                .as_ref()
                .is_some_and(|c| c.player.audio_device_missing())
    }

    fn set_output(&mut self, output: AudioOutput, cx: &mut Context<Self>) {
        if output == self.output {
            return;
        }
        self.output = output;
        self.apply_output(cx);
        cx.notify();
    }

    /// The video the live slide wants, whether or not the output is blanked:
    /// blank hides the video but keeps it playing, so it comes back in step.
    fn wanted(&self, cx: &Context<Self>) -> Option<MediaRef> {
        let snapshot = self.live.read(cx).snapshot();
        let background = snapshot.current_slide()?.background.clone();
        match &self.replacement {
            Some(replacement) => Some(replacement.clone()),
            None => background,
        }
    }

    /// Starts, keeps or stops the player to match the live slide. The same
    /// video on the next slide keeps playing without a restart.
    fn sync(&mut self, cx: &mut Context<Self>) {
        if self.replacement.is_some() {
            let snapshot = self.live.read(cx).snapshot();
            let moved = snapshot.cursor != self.replaced_at;
            let own_background = snapshot
                .current_slide()
                .is_some_and(|slide| slide.background.is_some());
            if moved && own_background {
                self.replacement = None;
                self.replaced_at = None;
            }
        }
        let wanted = self.wanted(cx);
        if self.current.as_ref().map(|c| &c.media) == wanted.as_ref() {
            return;
        }
        if let Some(image) = self.current.take().and_then(|old| old.image) {
            cx.drop_image(image, None);
        }
        self.measure.reset();
        if let Some(media) = wanted {
            match lucerna_media::open(&media, self.backend, &self.applied) {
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

    /// Plays `path` behind every slide until [`Media::use_slide_backgrounds`]
    /// or until another slide with its own background goes live.
    pub fn replace_with(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.replacement = Some(MediaRef::looping(path.to_string_lossy()));
        self.replaced_at = self.live.read(cx).snapshot().cursor;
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
        self.replacement = Some(media);
        self.replaced_at = self.live.read(cx).snapshot().cursor;
        self.sync(cx);
    }

    /// Goes back to each slide's own background.
    pub fn use_slide_backgrounds(&mut self, cx: &mut Context<Self>) {
        self.replacement = None;
        self.replaced_at = None;
        self.sync(cx);
    }

    /// The video the operator opened, if any.
    pub fn replacement(&self) -> Option<&MediaRef> {
        self.replacement.as_ref()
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
        lines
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
