//! GStreamer backend: `playbin` decodes and plays the audio; its video goes
//! to an `appsink` that hands us BGRA frames in memory, the same path the
//! libmpv backend uses, so the two compare like for like (M3 step 2).

use std::{
    path::Path,
    sync::{
        Arc, Mutex, Once,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gstreamer_video::{self as gst_video, prelude::*};
use lucerna_core::MediaRef;

use crate::{OpenError, Player, PlayerState, PlayerStats, VideoFrame};

/// Everything the appsink callback, the bus thread and the player share.
#[derive(Default)]
struct Shared {
    latest: Mutex<Option<Arc<VideoFrame>>>,
    state: Mutex<Option<PlayerState>>,
    frames: AtomicU64,
    last_cost_micros: AtomicU64,
    size: Mutex<Option<(u32, u32)>>,
    fps: Mutex<Option<f64>>,
    dropped: AtomicU64,
    stop: AtomicBool,
}

impl Shared {
    fn set_state(&self, state: PlayerState) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = Some(state);
    }

    fn state(&self) -> PlayerState {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or(PlayerState::Loading)
    }
}

/// A file playing through GStreamer.
pub struct GstPlayer {
    pipeline: gst::Element,
    shared: Arc<Shared>,
    bus_thread: Option<JoinHandle<()>>,
}

/// Initialises GStreamer once. When the app ships GStreamer's plugins in a
/// `gstreamer` folder beside it (the Windows test build), point GStreamer
/// there before it loads anything.
fn init() -> Result<(), OpenError> {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        if let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("gstreamer")))
            .filter(|dir| dir.is_dir())
        {
            set_env("GST_PLUGIN_SYSTEM_PATH_1_0", &dir.join("plugins"));
            set_env(
                "GST_PLUGIN_SCANNER_1_0",
                &dir.join("gst-plugin-scanner.exe"),
            );
            set_env(
                "GST_REGISTRY_1_0",
                &std::env::temp_dir().join("lucerna-gst-registry.bin"),
            );
        }
    });
    gst::init().map_err(|error| OpenError(format!("GStreamer failed to start: {error}")))
}

fn set_env(name: &str, value: &Path) {
    #[allow(unsafe_code)]
    // SAFETY: called once from `init`, before GStreamer starts its threads
    // and before the app reads these variables anywhere else.
    unsafe {
        std::env::set_var(name, value)
    };
}

fn uri_for(path: &str) -> Result<String, OpenError> {
    if path.contains("://") {
        return Ok(path.to_string());
    }
    let absolute =
        std::path::absolute(path).map_err(|error| OpenError(format!("{path}: {error}")))?;
    gst::glib::filename_to_uri(&absolute, None)
        .map(|uri| uri.to_string())
        .map_err(|error| OpenError(format!("{path}: {error}")))
}

impl GstPlayer {
    /// Builds the pipeline and starts playing.
    pub fn open(media: &MediaRef) -> Result<Self, OpenError> {
        init()?;
        let uri = uri_for(&media.path)?;
        let shared = Arc::new(Shared::default());

        let sink = gst_app::AppSink::builder()
            .caps(
                &gst_video::VideoCapsBuilder::new()
                    .format(gst_video::VideoFormat::Bgrx)
                    .build(),
            )
            // Keep only the newest frame; the app reads at display rate.
            .max_buffers(1)
            .drop(true)
            .sync(true)
            .build();
        let callback_shared = shared.clone();
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    publish(&callback_shared, &sample);
                    Ok(gst::FlowSuccess::Ok)
                })
                .new_preroll(|_| Ok(gst::FlowSuccess::Ok))
                .build(),
        );

        let pipeline = gst::ElementFactory::make("playbin")
            .property("uri", &uri)
            .property("video-sink", &sink)
            .build()
            .map_err(|_| {
                OpenError("GStreamer has no playbin (is gst-plugins-base installed?)".into())
            })?;

        let bus = pipeline
            .bus()
            .ok_or_else(|| OpenError("GStreamer pipeline has no bus".into()))?;
        let bus_shared = shared.clone();
        let bus_pipeline = pipeline.downgrade();
        let looping = media.looping;
        let bus_thread = std::thread::Builder::new()
            .name("gst-bus".into())
            .spawn(move || watch_bus(&bus, &bus_pipeline, &bus_shared, looping))
            .map_err(|error| OpenError(format!("could not start a thread: {error}")))?;

        let player = Self {
            pipeline,
            shared,
            bus_thread: Some(bus_thread),
        };
        player
            .pipeline
            .set_state(gst::State::Playing)
            .map_err(|_| OpenError(format!("GStreamer could not play {}", media.path)))?;
        Ok(player)
    }

    /// The video decoder playbin picked, by factory name, e.g. `d3d11h264dec`
    /// (hardware) or `avdec_h264` (software).
    fn decoder(&self) -> Option<String> {
        let bin = self.pipeline.downcast_ref::<gst::Bin>()?;
        bin.iterate_recurse()
            .into_iter()
            .flatten()
            .filter_map(|element| element.factory())
            .find(|factory| {
                let klass = factory.klass();
                klass.contains("Decoder") && klass.contains("Video")
            })
            .map(|factory| factory.name().to_string())
    }
}

/// Copies a sample into a tightly packed BGRA frame and publishes it.
fn publish(shared: &Shared, sample: &gst::SampleRef) {
    let started = Instant::now();
    let (Some(buffer), Some(caps)) = (sample.buffer(), sample.caps()) else {
        return;
    };
    let Ok(info) = gst_video::VideoInfo::from_caps(caps) else {
        return;
    };
    let Ok(frame) = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info) else {
        return;
    };
    let (width, height) = (info.width(), info.height());
    let row = width as usize * 4;
    let stride = frame.plane_stride()[0] as usize;
    let Ok(data) = frame.plane_data(0) else {
        return;
    };
    let mut bgra = Vec::with_capacity(row * height as usize);
    for line in data.chunks(stride).take(height as usize) {
        bgra.extend_from_slice(&line[..row]);
    }
    // BGRx leaves the fourth byte undefined; make every pixel opaque.
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    let fps = info.fps();
    let sequence = shared.frames.fetch_add(1, Ordering::Relaxed) + 1;
    *shared.latest.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(VideoFrame {
        width,
        height,
        bgra,
        sequence,
        ready_at: Instant::now(),
    }));
    *shared.size.lock().unwrap_or_else(|e| e.into_inner()) = Some((width, height));
    if fps.denom() > 0 && fps.numer() > 0 {
        *shared.fps.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(fps.numer() as f64 / fps.denom() as f64);
    }
    shared
        .last_cost_micros
        .store(started.elapsed().as_micros() as u64, Ordering::Relaxed);
}

fn watch_bus(
    bus: &gst::Bus,
    pipeline: &gst::glib::WeakRef<gst::Element>,
    shared: &Shared,
    looping: bool,
) {
    use gst::MessageView;
    while !shared.stop.load(Ordering::SeqCst) {
        let Some(message) = bus.timed_pop(gst::ClockTime::from_mseconds(250)) else {
            continue;
        };
        match message.view() {
            MessageView::Error(error) => {
                shared.set_state(PlayerState::Failed(format!(
                    "could not play the file: {}",
                    error.error()
                )));
            }
            MessageView::Eos(_) => {
                if looping {
                    if let Some(pipeline) = pipeline.upgrade() {
                        let _ = pipeline.seek_simple(
                            gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT,
                            gst::ClockTime::ZERO,
                        );
                    }
                } else {
                    shared.set_state(PlayerState::Ended);
                }
            }
            MessageView::StateChanged(change) => {
                let from_pipeline = pipeline
                    .upgrade()
                    .is_some_and(|p| message.src() == Some(p.upcast_ref::<gst::Object>()));
                if from_pipeline {
                    match (change.current(), shared.state()) {
                        (gst::State::Playing, PlayerState::Loading | PlayerState::Paused) => {
                            shared.set_state(PlayerState::Playing)
                        }
                        // A flushing seek (looping back to the start) briefly
                        // drops the pipeline to Paused with Playing pending.
                        // Only a settled Paused is a real pause.
                        (gst::State::Paused, PlayerState::Playing)
                            if change.pending() == gst::State::VoidPending =>
                        {
                            shared.set_state(PlayerState::Paused)
                        }
                        _ => {}
                    }
                }
            }
            MessageView::Qos(qos) => {
                let (_, dropped) = qos.stats();
                if let gst::GenericFormattedValue::Buffers(Some(dropped)) = dropped {
                    shared.dropped.store(*dropped, Ordering::Relaxed);
                }
            }
            _ => {}
        }
    }
}

impl Player for GstPlayer {
    fn play(&self) {
        let _ = self.pipeline.set_state(gst::State::Playing);
    }

    fn pause(&self) {
        let _ = self.pipeline.set_state(gst::State::Paused);
    }

    fn state(&self) -> PlayerState {
        self.shared.state()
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
            backend: "GStreamer",
            frames: self.shared.frames.load(Ordering::Relaxed),
            file_fps: *self.shared.fps.lock().unwrap_or_else(|e| e.into_inner()),
            decoder_drops: None,
            output_drops: Some(self.shared.dropped.load(Ordering::Relaxed) as i64),
            last_frame_cost: Duration::from_micros(
                self.shared.last_cost_micros.load(Ordering::Relaxed),
            ),
            video_size: *self.shared.size.lock().unwrap_or_else(|e| e.into_inner()),
            hardware_decoding: self.decoder(),
        }
    }
}

impl Drop for GstPlayer {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        let _ = self.pipeline.set_state(gst::State::Null);
        if let Some(thread) = self.bus_thread.take() {
            let _ = thread.join();
        }
    }
}
