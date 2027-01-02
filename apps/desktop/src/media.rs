//! Background video for the live slide.
//!
//! [`Media`] keeps one player for the live slide's background and turns its
//! newest frame into a GPUI surface once, for every window that draws it.
//!
//! It also keeps the numbers for the F9 measurement overlay.

use crate::language::{t, tf};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{AppContext as _, Context, Entity, Subscription, SurfaceFrame, Task};
use lucerna_core::{AtEnd, MediaRef, effects::Effects};
use lucerna_media::{
    AudioDevice, AudioOutput, AudioRoute, MIXES, Meter, MixOutput, Mixer, Player, PlayerState,
    PlayerStats, SourceKind, StripLevel,
};
use lucerna_storage::settings::{PlaylistItem, PlaylistSetting, Settings};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::{
    live::Live,
    settings::AppSettings,
    slide::{Backdrop, BackdropPicture},
    video::Stream,
};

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
    current: Option<Current>,
    last_error: Option<String>,
    /// A camera or screen being opened, and when to try again if it can't.
    opening: Option<(String, Task<()>)>,
    retry: Option<Instant>,
    /// When the lyric videos coming up were last looked for.
    readied: Option<Instant>,
    /// Whether this computer couldn't show frames from the graphics card.
    card_refused: bool,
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
    /// The playlist on the background layer, if any.
    media_loop: Option<MediaLoop>,
    /// Playlists that ended by themselves since last asked.
    ended_playlists: Vec<u32>,
    /// Files that ended by themselves since last asked.
    ended_files: Vec<String>,
    _observe: Subscription,
    _observe_settings: Subscription,
    _watch: Task<()>,
}

/// A playlist of videos and pictures playing one after another on the
/// background layer.
struct MediaLoop {
    /// The playlist's id, or `None` for a folder played as it is.
    id: Option<u32>,
    /// Its name, for the operator.
    name: String,
    playlist: lucerna_core::Playlist,
    /// How long each picture stays up, and pictures with their own time.
    picture_seconds: u32,
    own_seconds: HashMap<String, u32>,
    /// What the playlist put on the background layer.
    item: MediaRef,
    /// When that item went up.
    since: Instant,
    /// How long it had been up when it was paused.
    paused: Option<Duration>,
}

impl MediaLoop {
    /// How long the item has been up, not counting pauses.
    fn up_for(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.since.elapsed())
    }

    fn seconds(&self) -> Duration {
        let seconds = self
            .own_seconds
            .get(&self.item.path)
            .copied()
            .unwrap_or(self.picture_seconds);
        Duration::from_secs(u64::from(seconds.max(1)))
    }
}

/// What the operator sees of the background layer.
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundStatus {
    /// The file or address on the layer.
    pub path: String,
    /// The running playlist, if one put it there.
    pub playlist: Option<PlaylistStatus>,
    /// Whether it is paused.
    pub paused: bool,
    /// Whether a video starts over at its end.
    pub looping: bool,
    /// Where it is, and how long it is, where that is known.
    pub at: Option<Duration>,
    pub length: Option<Duration>,
    /// Whether a lyric video waits for someone to sign in.
    pub sign_in: bool,
}

/// The playlist on the background layer.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistStatus {
    pub id: Option<u32>,
    pub name: String,
    /// Which item of the round, from 1.
    pub position: usize,
    pub count: usize,
    pub shuffle: bool,
    pub repeat: bool,
}

/// How screens' addresses start; the display's key and, after a "#", its
/// name follow.
pub const SCREEN: &str = "screen://";

/// How long to wait before trying a camera or screen again.
const LIVE_RETRY: Duration = Duration::from_secs(3);

/// The lyric videos of `presentation` around the live slide: the one before
/// it, its own, and the next two.
fn lyric_videos_near(
    presentation: &lucerna_core::Presentation,
    live: Option<(usize, usize)>,
) -> Vec<MediaRef> {
    let mut near: Vec<MediaRef> = Vec::new();
    let mut after = 0;
    for (item, presented) in presentation.items.iter().enumerate() {
        for (slide, presented) in presented.slides.iter().enumerate() {
            let Some(media) = presented
                .background
                .as_ref()
                .filter(|m| lucerna_media::is_lyric_video(&m.path))
            else {
                continue;
            };
            let at = (item, slide);
            if live.is_some_and(|live| at < live) {
                // Only the last one before the live slide.
                near.clear();
            } else if near.iter().any(|m| m.path == media.path) {
                continue;
            } else if live != Some(at) {
                if after == 2 {
                    return near;
                }
                after += 1;
            }
            near.push(media.clone());
        }
    }
    near
}

/// How often Media looks which lyric videos come next.
const READY_EVERY: Duration = Duration::from_secs(2);

/// How often Media looks for audio devices coming and going.
const DEVICE_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// How often Media checks whether the player started or stopped moving.
const WATCH_INTERVAL: Duration = Duration::from_millis(100);

struct Current {
    media: MediaRef,
    player: Box<dyn Player>,
    /// Its frames as GPUI draws them, and the newest.
    stream: Stream,
    image: Option<Arc<SurfaceFrame>>,
    sequence: Option<u64>,
    /// When it was opened.
    since: Instant,
    /// Whether its end was dealt with.
    ended: bool,
}

impl Media {
    /// Starts following the live slide's background.
    pub fn new(live: Entity<Live>, settings: Entity<AppSettings>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&live, |media, _, cx| media.sync(cx));
        let observe_settings = cx.observe(&settings, |media, settings, cx| {
            let output = audio_output(settings.read(cx));
            media.setup = settings.read(cx).get().clone();
            crate::web_pages::remember(&media.setup.web_pages);
            media.set_output(output, cx);
            media.apply_mixer_setup();
            media.follow_card();
        });
        let output = audio_output(settings.read(cx));
        let setup = settings.read(cx).get().clone();
        crate::web_pages::remember(&setup.web_pages);
        lucerna_media::keep_on_card(setup.video_on_card);
        lucerna_media::ndi::list_sources(setup.ndi);
        lucerna_media::omt::list_sources(setup.omt);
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
                    media.tick_end(cx);
                    media.tick_live(cx);
                    media.tick_card(cx);
                    media.tick_ready(cx);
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
            current: None,
            last_error: None,
            opening: None,
            retry: None,
            readied: None,
            card_refused: false,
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
            ended_playlists: Vec::new(),
            ended_files: Vec::new(),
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
    pub fn route(&self) -> AudioRoute {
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
        // Turned off as an add-on, they do nothing but keep their settings.
        let has_effects = self.setup.effects;
        let wanted = |effects| {
            if has_effects {
                effects
            } else {
                Effects::default()
            }
        };
        mixer.set_effects(Meter::Mix(0), wanted(self.setup.main_effects));
        for (kind, strip) in [
            (SourceKind::Video, &self.setup.strips.video),
            (SourceKind::Audio, &self.setup.strips.audio),
            (SourceKind::Web, &self.setup.strips.web),
            (SourceKind::Click, &self.setup.strips.click),
        ] {
            mixer.set_strip(
                kind,
                StripLevel {
                    volume: strip.volume,
                    muted: strip.muted,
                },
            );
            mixer.set_effects(Meter::Strip(kind), wanted(strip.effects));
            for index in 0..MIXES {
                mixer.set_send(kind, index, strip.sends_to(index));
            }
        }
        for index in 0..MIXES - 1 {
            let mix = self.setup.mix(index);
            mixer.set_effects(Meter::Mix(index + 1), wanted(mix.effects));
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
            && current.media.looping != wanted.looping
        {
            let looping = MediaRef {
                looping: wanted.looping,
                ..current.media.clone()
            };
            if looping.same_source(wanted) && current.player.set_looping(wanted.looping) {
                current.media = looping;
            }
        }
        if let (Some(current), Some(wanted)) = (self.current.as_mut(), wanted.as_ref())
            && current.media.same_source(wanted)
        {
            // Same video or page: only its trim may have changed, which
            // doesn't need it opened again.
            if current.media.trim_db != wanted.trim_db {
                current.player.set_trim(wanted.trim_db);
                current.media.trim_db = wanted.trim_db;
            }
            if current.media.filter != wanted.filter {
                current.player.set_filter(wanted.filter);
                current.sequence = None;
                cx.notify();
            }
            current.media = wanted.clone();
            return;
        }
        if self.current.is_none() && self.opening.is_none() && wanted.is_none() {
            self.retry = None;
            return;
        }
        if let (Some((path, _)), Some(wanted)) = (&self.opening, &wanted)
            && *path == wanted.path
        {
            return;
        }
        self.current = None;
        self.measure.reset();
        self.opening = None;
        self.retry = None;
        if let Some(media) = wanted {
            if media.is_live() {
                self.open_live(media, cx);
                return;
            }
            match lucerna_media::open(&media, &self.route()) {
                Ok(player) => {
                    self.last_error = None;
                    self.current = Some(Current {
                        media,
                        player,
                        stream: Stream::new(),
                        image: None,
                        sequence: None,
                        since: Instant::now(),
                        ended: false,
                    });
                }
                Err(error) => self.last_error = Some(tf("{}: {error}", &[&media.path, &error])),
            }
        }
        cx.notify();
    }

    /// Opens a camera or a screen. Finding a camera takes a moment, so it
    /// happens beside the show.
    fn open_live(&mut self, media: MediaRef, cx: &mut Context<Self>) {
        let screen = media.path.strip_prefix(SCREEN).map(|which| {
            let (key, name) = which.split_once('#').unwrap_or((which, ""));
            let displays = crate::outputs::read_displays(&self.setup.displays, cx);
            displays
                .iter()
                .find(|d| d.key == key || d.old_key.as_deref() == Some(key))
                .or_else(|| displays.iter().find(|d| d.name == name))
                .map(|d| crate::outputs::area(d, cx))
        });
        let route = self.route();
        let path = media.path.clone();
        let open = cx.background_spawn({
            let media = media.clone();
            async move {
                match screen {
                    None => lucerna_media::open(&media, &route),
                    Some(Some(area)) => lucerna_media::open_screen(area),
                    Some(None) => Err(lucerna_media::OpenError(
                        t("this display isn\u{2019}t connected").into(),
                    )),
                }
            }
        });
        let task = cx.spawn(async move |this, cx| {
            let opened = open.await;
            let _ = this.update(cx, |this, cx| {
                this.opening = None;
                match opened {
                    Ok(player) => {
                        // What is wanted may have changed its looks since.
                        let media = this
                            .wanted(cx)
                            .filter(|w| w.same_source(&media))
                            .unwrap_or(media);
                        player.set_filter(media.filter);
                        this.last_error = None;
                        this.current = Some(Current {
                            media,
                            player,
                            stream: Stream::new(),
                            image: None,
                            sequence: None,
                            since: Instant::now(),
                            ended: false,
                        });
                    }
                    Err(error) => {
                        this.last_error = Some(tf(
                            "{}: {error}",
                            &[&crate::background_bar::media_name(&media.path), &error],
                        ));
                        this.retry = Some(Instant::now() + LIVE_RETRY);
                    }
                }
                cx.notify();
            });
        });
        self.opening = Some((path, task));
        cx.notify();
    }

    /// Opens a camera or screen again after it failed or was unplugged.
    fn tick_live(&mut self, cx: &mut Context<Self>) {
        if self.opening.is_some() {
            return;
        }
        if let Some(current) = &self.current
            && current.media.is_live()
            && let PlayerState::Failed(why) = current.player.state()
        {
            self.last_error = Some(tf(
                "{}: {why}",
                &[
                    &crate::background_bar::media_name(&current.media.path),
                    &why,
                ],
            ));
            self.current = None;
            self.retry = Some(Instant::now() + LIVE_RETRY);
            cx.notify();
        }
        if self.retry.is_some_and(|at| Instant::now() >= at) {
            self.retry = None;
            if let Some(media) = self.wanted(cx).filter(MediaRef::is_live) {
                self.open_live(media, cx);
            }
        }
    }

    /// Loads the lyric videos around the live slide, so they start at once:
    /// the one before, and the next two. Before the show, its first ones.
    fn tick_ready(&mut self, cx: &mut Context<Self>) {
        if self.readied.is_some_and(|at| at.elapsed() < READY_EVERY) {
            return;
        }
        self.readied = Some(Instant::now());
        let snapshot = self.live.read(cx).snapshot();
        let live = snapshot.cursor.map(|c| (c.item, c.slide));
        let near = snapshot
            .presentation
            .as_ref()
            .map(|p| lyric_videos_near(p, live))
            .unwrap_or_default();
        // Someone may have signed in or out, or a page said its name.
        if !near.is_empty() || lucerna_media::account() == lucerna_media::Account::Checking {
            cx.notify();
        }
        lucerna_media::keep_ready(&near, &self.route());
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

    /// Shows a web address behind every slide, like an opened video. Text
    /// that isn't a web address is reported, not opened.
    #[cfg(feature = "web")]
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
            self.last_error = Some(t("Copy a web address first, then click again").into());
            cx.notify();
            return;
        }
        self.set_background(Some(media), cx);
    }

    /// Plays the videos and pictures in a folder, one after another.
    pub fn play_folder(&mut self, name: String, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let playlist = PlaylistSetting {
            name,
            items: files
                .into_iter()
                .map(|path| PlaylistItem {
                    path,
                    seconds: None,
                })
                .collect(),
            picture_seconds: self.setup.loop_image_seconds,
            shuffle: self.setup.loop_shuffle,
            ..PlaylistSetting::default()
        };
        self.play_list(&playlist, None, cx);
    }

    /// Plays a playlist's videos and pictures on the background layer, from
    /// `first` or its first item.
    pub fn play_list(
        &mut self,
        playlist: &PlaylistSetting,
        first: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let items: Vec<(String, Option<u32>)> = playlist
            .items
            .iter()
            .map(|i| (i.path.to_string_lossy().into_owned(), i.seconds))
            .filter(|(path, _)| !crate::music::is_audio(path))
            .collect();
        let files = items.iter().map(|(p, _)| p.clone()).collect();
        let mut order = lucerna_core::Playlist::new(files, playlist.shuffle, seed());
        order.set_repeat(playlist.repeat);
        if let Some(path) = first.and_then(|n| playlist.items.get(n)) {
            let path = path.path.to_string_lossy();
            for _ in 0..items.len() {
                if order.current() == Some(path.as_ref()) {
                    break;
                }
                order.advance();
            }
        }
        let Some(item) = order.current().map(MediaRef::once) else {
            self.last_error = Some(tf("{} has no videos or pictures", &[&playlist.name]));
            cx.notify();
            return;
        };
        self.media_loop = Some(MediaLoop {
            id: (playlist.id != 0).then_some(playlist.id),
            name: playlist.name.clone(),
            playlist: order,
            picture_seconds: playlist.picture_seconds,
            own_seconds: items
                .into_iter()
                .filter_map(|(p, s)| Some((p, s?)))
                .collect(),
            item: item.clone(),
            since: Instant::now(),
            paused: None,
        });
        self.last_error = None;
        self.restart_if_same(&item);
        self.set_background(Some(item), cx);
    }

    /// The playlist's next item now.
    pub fn skip_loop(&mut self, cx: &mut Context<Self>) {
        self.step_loop(false, cx);
    }

    /// The playlist's item before.
    pub fn back_loop(&mut self, cx: &mut Context<Self>) {
        self.step_loop(true, cx);
    }

    fn step_loop(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(media_loop) = self.media_loop.as_mut() else {
            return;
        };
        let next = if back {
            media_loop.playlist.back()
        } else {
            media_loop.playlist.advance()
        };
        let Some(next) = next.map(MediaRef::once) else {
            // The end of a playlist that doesn't start over: its last
            // picture stays.
            if let Some(id) = media_loop.id {
                self.ended_playlists.push(id);
            }
            self.media_loop = None;
            cx.notify();
            return;
        };
        media_loop.item = next.clone();
        media_loop.since = Instant::now();
        media_loop.paused = None;
        self.restart_if_same(&next);
        self.set_background(Some(next), cx);
    }

    /// The same video again (a playlist of one) must start from the top.
    fn restart_if_same(&mut self, next: &MediaRef) {
        if self
            .current
            .as_ref()
            .is_some_and(|c| c.media.same_source(next))
        {
            self.current = None;
        }
    }

    /// Pauses the background, or carries on.
    pub fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        let paused = self.is_paused();
        if let Some(media_loop) = self.media_loop.as_mut() {
            match media_loop.paused.take() {
                Some(up) => {
                    media_loop.since = Instant::now().checked_sub(up).unwrap_or_else(Instant::now);
                }
                None => media_loop.paused = Some(media_loop.since.elapsed()),
            }
        }
        if let Some(current) = &self.current {
            if paused {
                current.player.play();
            } else {
                current.player.pause();
            }
        }
        cx.notify();
    }

    /// Turns a page of the slides on the internet that show.
    pub fn turn_page(&self, forward: bool) {
        if let Some(current) = &self.current {
            current.player.turn_page(forward);
        }
    }

    fn is_paused(&self) -> bool {
        self.media_loop.as_ref().is_some_and(|l| l.paused.is_some())
            || self
                .current
                .as_ref()
                .is_some_and(|c| c.player.state() == PlayerState::Paused)
    }

    /// Jumps to a place in the video, from 0 to 1.
    pub fn seek(&mut self, place: f64, cx: &mut Context<Self>) {
        if let Some(current) = self.current.as_mut()
            && let Some(length) = current.player.duration()
        {
            current.ended = false;
            current.player.seek(length.mul_f64(place.clamp(0.0, 0.999)));
        }
        cx.notify();
    }

    /// Changes shuffle or repeat of the running playlist, and keeps that in
    /// the playlist; for a single video, whether it starts over.
    pub fn set_modes(
        &mut self,
        shuffle: Option<bool>,
        repeat: Option<bool>,
        settings: &Entity<AppSettings>,
        cx: &mut Context<Self>,
    ) {
        let Some(media_loop) = self.media_loop.as_mut() else {
            let background = self.live.read(cx).snapshot().background.clone();
            if let (Some(repeat), Some(mut media)) = (repeat, background) {
                media.looping = repeat;
                self.set_background(Some(media), cx);
            }
            return;
        };
        if let Some(shuffle) = shuffle {
            media_loop.playlist.set_shuffle(shuffle);
        }
        if let Some(repeat) = repeat {
            media_loop.playlist.set_repeat(repeat);
        }
        let id = media_loop.id;
        settings.update(cx, |s, cx| {
            s.update(
                |s| match id {
                    None => s.loop_shuffle = shuffle.unwrap_or(s.loop_shuffle),
                    Some(id) => {
                        if let Some(p) = s.playlists.iter_mut().find(|p| p.id == id) {
                            p.shuffle = shuffle.unwrap_or(p.shuffle);
                            p.repeat = repeat.unwrap_or(p.repeat);
                        }
                    }
                },
                cx,
            )
        });
        cx.notify();
    }

    /// Runs ten times a second: ends the playlist if something else took
    /// the background layer, and moves on when a video ends or a picture's
    /// time is up.
    fn tick_loop(&mut self, cx: &mut Context<Self>) {
        let Some(media_loop) = self.media_loop.as_ref() else {
            return;
        };
        let background = self.live.read(cx).snapshot().background.clone();
        if background.as_ref() != Some(&media_loop.item) {
            // Cleared, or a slide brought its own background: the playlist
            // is done.
            self.media_loop = None;
            cx.notify();
            return;
        }
        if media_loop.paused.is_some() {
            return;
        }
        let done = if endless(&media_loop.item) {
            media_loop.up_for() >= media_loop.seconds()
        } else {
            self.current.as_ref().is_some_and(|c| {
                c.media.same_source(&media_loop.item)
                    && matches!(
                        c.player.state(),
                        PlayerState::Ended | PlayerState::Failed(_)
                    )
            }) || (self.current.is_none() && media_loop.up_for() > Duration::from_secs(2))
        };
        if done {
            self.skip_loop(cx);
        }
    }

    /// Does what a video's settings say when it ends.
    fn tick_end(&mut self, cx: &mut Context<Self>) {
        if self.media_loop.is_some() {
            return;
        }
        let Some(current) = self.current.as_mut() else {
            return;
        };
        if current.ended || current.player.state() != PlayerState::Ended {
            return;
        }
        current.ended = true;
        self.ended_files.push(current.media.path.clone());
        match current.media.at_end {
            AtEnd::Hold => {}
            AtEnd::Next => self.live.update(cx, |live, cx| live.ask_next(cx)),
            AtEnd::Clear => self.set_background(None, cx),
        }
    }

    /// Playlists that ended since the last call.
    pub fn take_ended_playlists(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.ended_playlists)
    }

    /// Videos that ended since the last call.
    pub fn take_ended_files(&mut self) -> Vec<String> {
        std::mem::take(&mut self.ended_files)
    }

    /// What is on the background layer.
    pub fn background_status(&self, cx: &gpui::App) -> Option<BackgroundStatus> {
        let background = self.live.read(cx).snapshot().background.clone()?;
        let playlist = self
            .media_loop
            .as_ref()
            .filter(|l| l.item == background)
            .map(|l| PlaylistStatus {
                id: l.id,
                name: l.name.clone(),
                position: l.playlist.position() + 1,
                count: l.playlist.len(),
                shuffle: l.playlist.shuffled(),
                repeat: l.playlist.repeats(),
            });
        let still = is_image(&background.path);
        let timed = still || (playlist.is_some() && endless(&background));
        let player = self.current.as_ref().map(|c| &c.player);
        let (at, length) = if timed {
            match &self.media_loop {
                Some(l) if playlist.is_some() => (Some(l.up_for()), Some(l.seconds())),
                _ => (None, None),
            }
        } else {
            (
                player.and_then(|p| p.position()),
                player.and_then(|p| p.duration()),
            )
        };
        Some(BackgroundStatus {
            path: background.path,
            paused: self.is_paused(),
            looping: background.looping,
            playlist,
            at,
            length,
            sign_in: self
                .current
                .as_ref()
                .is_some_and(|c| c.player.needs_sign_in()),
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

    /// How far the player is, for the operator.
    pub fn state(&self) -> Option<PlayerState> {
        self.current.as_ref().map(|c| c.player.state())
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

    /// What the background layer shows now: a still image, or the
    /// player's newest frame.
    pub fn backdrop(&mut self, cx: &mut Context<Self>) -> Option<Backdrop> {
        let background = self.live.read(cx).snapshot().background.clone()?;
        let picture = if is_image(&background.path) {
            BackdropPicture::Image(background.path.into(), background.filter)
        } else {
            BackdropPicture::Video(self.frame()?)
        };
        Some(Backdrop {
            picture,
            fit: background.fit,
            dim: background.dim,
        })
    }

    /// The newest frame, the same one for every window that asks.
    pub fn frame(&mut self) -> Option<Arc<SurfaceFrame>> {
        let current = self.current.as_mut()?;
        let Some(frame) = current.player.latest_frame() else {
            return current.image.clone();
        };
        if current.sequence == Some(frame.sequence) {
            return current.image.clone();
        }
        let started = Instant::now();
        let (sequence, ready_at) = (frame.sequence, frame.ready_at);
        let image = current.stream.surface(frame, sequence);
        self.measure.last_convert = started.elapsed();
        self.measure.last_latency = ready_at.elapsed();
        current.sequence = Some(sequence);
        current.image = Some(image.clone());
        Some(image)
    }

    /// Uses the graphics card for the next videos, if the operator wants that
    /// and this computer can.
    fn follow_card(&self) {
        lucerna_media::keep_on_card(self.setup.video_on_card && !self.card_refused);
    }

    /// Plays the video through memory instead when its frames can't go
    /// straight from the graphics card to the screens on this computer.
    fn tick_card(&mut self, cx: &mut Context<Self>) {
        const PATIENCE: Duration = Duration::from_secs(4);
        let Some(current) = self.current.as_mut() else {
            return;
        };
        if !current.player.on_card() {
            return;
        }
        let refused = current.image.as_ref().is_some_and(|i| i.has_failed());
        let state = current.player.state();
        let stuck = current.player.latest_frame().is_none()
            && (matches!(state, PlayerState::Failed(_)) || current.since.elapsed() > PATIENCE);
        if !refused && !stuck {
            return;
        }
        let at = current.player.position();
        let paused = state == PlayerState::Paused;
        // A file that can't be played at all says nothing about the card.
        self.card_refused |= refused;
        lucerna_media::keep_on_card(false);
        let media = current.media.clone();
        self.current = None;
        self.sync(cx);
        self.follow_card();
        if let Some(current) = self.current.as_ref().filter(|c| c.media == media) {
            if let Some(at) = at.filter(|at| *at > Duration::from_secs(1)) {
                current.player.seek(at);
            }
            if paused {
                current.player.pause();
            }
        }
        cx.notify();
    }

    /// Notes how much work a window was in the last second or so.
    pub fn window_took(&mut self, window: &str, took: gpui::WindowTimings) {
        self.measure
            .windows
            .insert(window.to_string(), (Instant::now(), took));
    }

    /// Called by an output each time it has drawn what
    /// [`backdrop`](Self::backdrop) gave it, to measure how well a video
    /// gets there.
    pub fn output_drew(&mut self, output: &str) {
        let sequence = self.current.as_ref().and_then(|c| c.sequence);
        self.measure.output_drew(output, sequence);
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
        lines.push(format!(
            "Frames: {}",
            if stats.on_card {
                "stay on the graphics card"
            } else {
                "pass through memory"
            }
        ));
        if let Some((w, h)) = stats.video_size {
            let fps = stats.file_fps.map_or("?".into(), |f| format!("{f:.2}"));
            lines.push(format!("Size: {w}×{h} at {fps} fps"));
        }
        let m = &mut self.measure;
        m.prune();
        if m.outputs.is_empty() {
            lines.push(
                "No output has shown this video yet: turn one on to see how well it plays there"
                    .into(),
            );
        }
        for (output, on) in &m.outputs {
            lines.extend(on.whole.line(on.skipped).map(|l| format!("{output}: {l}")));
            lines.push(format!(
                "{output}, last second: {} new frames, longest wait {:.0} ms, {} skipped, drawn \
                 {} times",
                on.frames.len(),
                ms(on.longest_wait()),
                on.frames.iter().map(|(_, skipped)| skipped).sum::<u64>(),
                on.draws.len()
            ));
        }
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
        // One that is closed no longer says anything.
        m.windows
            .retain(|_, (at, _)| at.elapsed() < Duration::from_secs(3));
        lines.extend(
            m.windows
                .iter()
                .map(|(window, (_, took))| window_line(window, *took)),
        );
        lines.push(format!("App CPU: {}", m.cpu()));
        lines.push(sound_path(self.mixer.as_ref()));
        lines
    }
}

/// How much work a window was, for the overlay.
fn window_line(window: &str, took: gpui::WindowTimings) -> String {
    let each = |time: Duration, times: u32| ms(time.checked_div(times).unwrap_or_default());
    format!(
        "{window}: drawn {} times ({:.1} ms each), shown {} times ({:.1} ms each)",
        took.draws,
        each(took.drawing, took.draws),
        took.shows,
        each(took.showing, took.shows),
    )
}

/// How sound travels, for the overlay: through the mixer (and how long
/// video is held back to stay in step), or straight to the device.
fn sound_path(mixer: Option<&Mixer>) -> String {
    match mixer {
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
    /// How much work each window was in the last second.
    windows: std::collections::BTreeMap<String, (Instant, gpui::WindowTimings)>,
    /// How the video gets to each output that has shown it.
    outputs: std::collections::BTreeMap<String, OnOutput>,
    last_convert: Duration,
    last_latency: Duration,
    system: Option<System>,
    /// When CPU time was last read, and the app's total CPU time then (ms).
    cpu_checked: Option<(Instant, u64)>,
    cpu: Option<f32>,
}

/// What one output showed of a video.
#[derive(Default)]
struct OnOutput {
    sequence: Option<u64>,
    /// The new frames of the last second, and how many were passed over
    /// before each.
    frames: VecDeque<(Instant, u64)>,
    draws: VecDeque<Instant>,
    skipped: u64,
    whole: Whole,
}

impl OnOutput {
    fn drew(&mut self, now: Instant, sequence: Option<u64>) {
        self.draws.push_back(now);
        if let Some(new) = sequence.filter(|s| self.sequence != Some(*s)) {
            let passed = self
                .sequence
                .map_or(0, |last| new.saturating_sub(last.saturating_add(1)));
            self.sequence = Some(new);
            self.skipped += passed;
            self.frames.push_back((now, passed));
            self.whole.frame(now);
        }
        self.prune(now);
    }

    /// The longest time between two new frames in the last second. At 60
    /// frames a second even motion stays near 17 ms.
    fn longest_wait(&self) -> Duration {
        let next = self.frames.iter().skip(1);
        let waits = self.frames.iter().zip(next).map(|(a, b)| b.0 - a.0);
        waits.max().unwrap_or_default()
    }

    fn prune(&mut self, now: Instant) {
        let old = |t: &Instant| now.duration_since(*t) > WINDOW;
        while self.frames.front().is_some_and(|(t, _)| old(t)) {
            self.frames.pop_front();
        }
        while self.draws.front().is_some_and(old) {
            self.draws.pop_front();
        }
    }
}

/// The new frames of a video since it started, still there after it ended.
#[derive(Default)]
struct Whole {
    last: Option<Instant>,
    shown: u64,
    /// The time between them, without pauses.
    playing: Duration,
    longest: Duration,
    /// How many came more than one and a half times later than the average.
    late: u64,
}

impl Whole {
    fn frame(&mut self, now: Instant) {
        let wait = self.last.map(|last| now - last);
        self.last = Some(now);
        // Longer than a second is a pause, not a hitch.
        let Some(wait) = wait.filter(|w| *w < Duration::from_secs(1)) else {
            return;
        };
        let usual = self.playing.checked_div(self.shown as u32);
        self.shown += 1;
        self.playing += wait;
        self.longest = self.longest.max(wait);
        // The first ones are too few for an average.
        if self.shown > 10 && usual.is_some_and(|usual| wait > usual * 3 / 2) {
            self.late += 1;
        }
    }

    fn line(&self, skipped: u64) -> Option<String> {
        let seconds = self.playing.as_secs_f64();
        (self.shown > 0 && seconds > 0.0).then(|| {
            format!(
                "{} new frames in {seconds:.0} s, {:.1} per second; longest wait {:.0} ms, {} \
                 came late, {skipped} skipped",
                self.shown,
                self.shown as f64 / seconds,
                ms(self.longest),
                self.late,
            )
        })
    }
}

impl Measure {
    fn new() -> Self {
        Self {
            windows: Default::default(),
            outputs: Default::default(),
            last_convert: Duration::ZERO,
            last_latency: Duration::ZERO,
            system: System::new().ok(),
            cpu_checked: None,
            cpu: None,
        }
    }

    /// Clears the video numbers for a new video; CPU keeps its history.
    fn reset(&mut self) {
        self.outputs.clear();
        self.last_convert = Duration::ZERO;
        self.last_latency = Duration::ZERO;
    }

    fn output_drew(&mut self, output: &str, sequence: Option<u64>) {
        // Without a frame it has shown nothing of the video.
        if sequence.is_some() && !self.outputs.contains_key(output) {
            self.outputs.insert(output.to_string(), OnOutput::default());
        }
        if let Some(on) = self.outputs.get_mut(output) {
            on.drew(Instant::now(), sequence);
        }
    }

    fn prune(&mut self) {
        let now = Instant::now();
        for on in self.outputs.values_mut() {
            on.prune(now);
        }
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

/// A number that differs each time, for shuffling.
pub fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
}

/// Whether something in a playlist has no end of its own, so its time is
/// set like a picture's.
fn endless(media: &MediaRef) -> bool {
    is_image(&media.path)
        || media.is_live()
        || (crate::web_pages::is_web(&media.path)
            && !lucerna_media::is_lyric_video(&media.path)
            && !matches!(
                lucerna_media::player(&media.path),
                Some((lucerna_media::Linked::Video, _))
            ))
}

/// Whether `path` names a still image, which outputs draw without a player.
pub fn is_image(path: &str) -> bool {
    if crate::web_pages::is_web(path) {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    [
        ".jpg", ".jpeg", ".png", ".gif", ".bmp", ".webp", ".tif", ".tiff",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lucerna_core::{Item, Presentation, Slide};

    #[test]
    fn the_numbers_of_a_whole_video_leave_pauses_out() {
        let start = Instant::now();
        let mut whole = Whole::default();
        let mut at = start;
        for n in 0..121 {
            // One hitch, and a pause.
            at += Duration::from_millis(match n {
                60 => 60,
                90 => 5000,
                _ => 20,
            });
            whole.frame(at);
        }
        assert_eq!((whole.shown, whole.late), (119, 1));
        assert_eq!(whole.longest, Duration::from_millis(60));
        let line = whole.line(3).unwrap();
        assert!(
            line.contains("119 new frames in 2 s, 49.2 per second"),
            "{line}"
        );
        assert!(Whole::default().line(0).is_none());
    }

    #[test]
    fn each_output_has_numbers_of_its_own() {
        let now = Instant::now();
        let at = |n: u64| now + Duration::from_millis(20 * n);
        let mut smooth = OnOutput::default();
        let mut slow = OnOutput::default();
        for n in 0..30 {
            smooth.drew(at(n), Some(n));
            slow.drew(at(n), Some(n / 3 * 3));
        }
        assert_eq!((smooth.frames.len(), smooth.skipped), (30, 0));
        assert_eq!((slow.frames.len(), slow.skipped), (10, 18));
        assert_eq!(slow.draws.len(), 30);
        assert_eq!(slow.longest_wait(), Duration::from_millis(60));
    }

    #[test]
    fn lyric_videos_around_the_live_slide_are_loaded() {
        let song = |n: u64| {
            format!(
                "https://songselect.ccli.com/lyric-videos/setlists/00000000-0000-0000-0000-{n:012}"
            )
        };
        let items = (0..6)
            .map(|n| {
                let mut slides = vec![Slide::text(1, "Words"); 2];
                for slide in &mut slides {
                    slide.background = Some(MediaRef::once(song(n)));
                }
                Item::new(n, "Song", slides)
            })
            .collect();
        let show = Presentation::new(1, "Show", items);
        let near = |live| -> Vec<String> {
            lyric_videos_near(&show, live)
                .into_iter()
                .map(|m| m.path)
                .collect()
        };
        let songs = |range: std::ops::Range<u64>| range.map(song).collect::<Vec<_>>();
        assert_eq!(near(None), songs(0..2));
        assert_eq!(near(Some((2, 0))), songs(1..5));
        assert_eq!(near(Some((2, 1))), songs(2..5));
        assert_eq!(near(Some((5, 1))), songs(5..6));
    }
}
