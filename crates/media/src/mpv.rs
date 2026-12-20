//! libmpv backend.
//!
//! mpv decodes, plays the audio and keeps A/V sync. Its software render API
//! draws each frame into a buffer we own, which the desktop app uploads to
//! the GPU. The `libmpv2` crate only wraps mpv's OpenGL render API, so this
//! module calls the C API through `libmpv2-sys` directly.
//!
//! Threads: a render thread waits for mpv's "new frame" callback and renders
//! frames; an event thread follows mpv's events (file loaded, ended, failed).
//! Both stop and are joined before the mpv handle is destroyed.

// The mpv C API needs `unsafe`. Every block states why it is sound.
#![allow(unsafe_code)]

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    ptr,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use libmpv2_sys as sys;
use lucerna_core::MediaRef;

use crate::{AudioOutput, OpenError, Player, PlayerState, PlayerStats, VideoFrame};

/// The mpv client handle. mpv's client API is thread-safe, so the handle may
/// be shared between threads; it is destroyed once, in `MpvPlayer::drop`,
/// after every thread using it has been joined.
struct Handle(*mut sys::mpv_handle);
// SAFETY: see the type's documentation.
unsafe impl Send for Handle {}
// SAFETY: see the type's documentation.
unsafe impl Sync for Handle {}

/// The render context. Owned and freed by the render thread only.
struct RenderContext(*mut sys::mpv_render_context);
// SAFETY: mpv's render API may be used from any one thread at a time; the
// context moves to the render thread and is used only there.
unsafe impl Send for RenderContext {}

struct Shared {
    latest: Mutex<Option<Arc<VideoFrame>>>,
    state: Mutex<PlayerState>,
    frames: AtomicU64,
    last_cost_micros: AtomicU64,
    size: Mutex<Option<(u32, u32)>>,
    stop: AtomicBool,
    wake: Mutex<bool>,
    wake_signal: Condvar,
    looping: bool,
}

impl Shared {
    fn set_state(&self, state: PlayerState) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = state;
    }

    fn signal(&self) {
        *self.wake.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.wake_signal.notify_one();
    }
}

/// A file playing through libmpv.
pub struct MpvPlayer {
    handle: Arc<Handle>,
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl MpvPlayer {
    /// Creates an mpv instance, starts its threads and loads the file.
    pub fn open(media: &MediaRef, output: &AudioOutput) -> Result<Self, OpenError> {
        // SAFETY: mpv_create has no preconditions; a null result is handled.
        let raw = unsafe { sys::mpv_create() };
        if raw.is_null() {
            return Err(OpenError("libmpv could not start".into()));
        }
        let handle = Arc::new(Handle(raw));
        let destroy = |handle: &Handle| {
            // SAFETY: the handle is valid and no other thread uses it yet.
            unsafe { sys::mpv_terminate_destroy(handle.0) }
        };

        // mpv's volume is already "as heard" (cubic), 0-100. It plays to
        // the system default device: choosing one is GStreamer only, since
        // libmpv goes away once the GPU path is proven (ADR-0005).
        let volume = format!("{:.0}", output.volume.clamp(0.0, 1.0) * 100.0);
        let options = [
            ("vo", "libmpv"),
            ("hwdec", "auto-copy-safe"),
            ("keep-open", "yes"),
            ("loop-file", if media.looping { "inf" } else { "no" }),
            ("terminal", "no"),
            ("input-default-bindings", "no"),
            ("audio-display", "no"),
            ("volume", volume.as_str()),
            ("mute", if output.muted { "yes" } else { "no" }),
        ];
        for (name, value) in options {
            if let Err(error) = set_option(&handle, name, value) {
                destroy(&handle);
                return Err(error);
            }
        }
        // SAFETY: valid handle, called once before any other use.
        let code = unsafe { sys::mpv_initialize(handle.0) };
        if code < 0 {
            destroy(&handle);
            return Err(OpenError(format!(
                "libmpv failed to start: {}",
                error_string(code)
            )));
        }
        // With keep-open, mpv holds the last frame at the end instead of
        // ending the file, so the end is seen through this property.
        // SAFETY: valid, initialised handle; the name is a static C string.
        unsafe {
            sys::mpv_observe_property(
                handle.0,
                0,
                c"eof-reached".as_ptr(),
                sys::mpv_format_MPV_FORMAT_FLAG,
            )
        };

        let mut context: *mut sys::mpv_render_context = ptr::null_mut();
        let mut params = [
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                data: sys::MPV_RENDER_API_TYPE_SW.as_ptr() as *mut c_void,
            },
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        // SAFETY: `params` is terminated by an INVALID entry and lives for
        // the call; `context` receives the new context.
        let code =
            unsafe { sys::mpv_render_context_create(&mut context, handle.0, params.as_mut_ptr()) };
        if code < 0 || context.is_null() {
            destroy(&handle);
            return Err(OpenError(format!(
                "libmpv has no software renderer: {}",
                error_string(code)
            )));
        }

        let shared = Arc::new(Shared {
            latest: Mutex::new(None),
            state: Mutex::new(PlayerState::Loading),
            frames: AtomicU64::new(0),
            last_cost_micros: AtomicU64::new(0),
            size: Mutex::new(None),
            stop: AtomicBool::new(false),
            wake: Mutex::new(false),
            wake_signal: Condvar::new(),
            looping: media.looping,
        });
        // SAFETY: the callback only touches `Shared` through the pointer,
        // and `Shared` outlives the context: the render thread frees the
        // context before `MpvPlayer::drop` releases its `Arc<Shared>`.
        unsafe {
            sys::mpv_render_context_set_update_callback(
                context,
                Some(on_update),
                Arc::as_ptr(&shared) as *mut c_void,
            );
        }

        let render = {
            let handle = handle.clone();
            let shared = shared.clone();
            let context = RenderContext(context);
            std::thread::Builder::new()
                .name("mpv-render".into())
                .spawn(move || render_loop(&handle, context, &shared))
        };
        let events = {
            let handle = handle.clone();
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("mpv-events".into())
                .spawn(move || event_loop(&handle, &shared))
        };
        let mut player = MpvPlayer {
            handle,
            shared,
            threads: Vec::new(),
        };
        for thread in [render, events] {
            match thread {
                Ok(thread) => player.threads.push(thread),
                Err(error) => return Err(OpenError(format!("could not start a thread: {error}"))),
            }
        }

        command(&player.handle, &["loadfile", &media.path])?;
        Ok(player)
    }

    fn property_f64(&self, name: &str) -> Option<f64> {
        let name = CString::new(name).ok()?;
        let mut value = 0.0f64;
        // SAFETY: valid handle; `value` matches the DOUBLE format.
        let code = unsafe {
            sys::mpv_get_property(
                self.handle.0,
                name.as_ptr(),
                sys::mpv_format_MPV_FORMAT_DOUBLE,
                (&raw mut value).cast(),
            )
        };
        (code >= 0).then_some(value)
    }

    fn property_i64(&self, name: &str) -> Option<i64> {
        property_i64(&self.handle, name)
    }

    fn property_string(&self, name: &str) -> Option<String> {
        let name = CString::new(name).ok()?;
        // SAFETY: valid handle; the returned string is freed with mpv_free.
        unsafe {
            let raw = sys::mpv_get_property_string(self.handle.0, name.as_ptr());
            if raw.is_null() {
                return None;
            }
            let value = CStr::from_ptr(raw).to_string_lossy().into_owned();
            sys::mpv_free(raw.cast());
            Some(value)
        }
    }

    fn set_pause(&self, pause: bool) {
        let _ = set_property(&self.handle, "pause", if pause { "yes" } else { "no" });
    }
}

impl Player for MpvPlayer {
    fn set_audio(&self, output: &AudioOutput) {
        let volume = format!("{:.0}", output.volume.clamp(0.0, 1.0) * 100.0);
        let _ = set_property(&self.handle, "volume", &volume);
        let _ = set_property(
            &self.handle,
            "mute",
            if output.muted { "yes" } else { "no" },
        );
    }

    fn play(&self) {
        self.set_pause(false);
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if *state == PlayerState::Paused {
            *state = PlayerState::Playing;
        }
    }

    fn pause(&self) {
        self.set_pause(true);
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if *state == PlayerState::Playing {
            *state = PlayerState::Paused;
        }
    }

    fn state(&self) -> PlayerState {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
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
            backend: "libmpv",
            frames: self.shared.frames.load(Ordering::Relaxed),
            file_fps: self.property_f64("container-fps"),
            decoder_drops: self.property_i64("decoder-frame-drop-count"),
            output_drops: self.property_i64("frame-drop-count"),
            last_frame_cost: Duration::from_micros(
                self.shared.last_cost_micros.load(Ordering::Relaxed),
            ),
            video_size: *self.shared.size.lock().unwrap_or_else(|e| e.into_inner()),
            hardware_decoding: self.property_string("hwdec-current"),
        }
    }
}

impl Drop for MpvPlayer {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.signal();
        // SAFETY: valid handle; wakes the event thread from mpv_wait_event.
        unsafe { sys::mpv_wakeup(self.handle.0) };
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
        // SAFETY: both threads have been joined, the render context is
        // freed, and nothing else holds the raw handle.
        unsafe { sys::mpv_terminate_destroy(self.handle.0) };
    }
}

/// mpv's "new frame or redraw needed" callback. Must not call mpv.
unsafe extern "C" fn on_update(context: *mut c_void) {
    // SAFETY: `context` is the `Arc<Shared>` pointer registered in `open`,
    // which outlives the render context (see there).
    let shared = unsafe { &*(context as *const Shared) };
    shared.signal();
}

fn render_loop(handle: &Handle, context: RenderContext, shared: &Shared) {
    let mut spare: Option<Vec<u8>> = None;
    while !shared.stop.load(Ordering::SeqCst) {
        {
            let guard = shared.wake.lock().unwrap_or_else(|e| e.into_inner());
            let (mut woken, _) = shared
                .wake_signal
                .wait_timeout_while(guard, Duration::from_millis(50), |woken| !*woken)
                .unwrap_or_else(|e| e.into_inner());
            *woken = false;
        }
        if shared.stop.load(Ordering::SeqCst) {
            break;
        }
        // SAFETY: the context is valid and used only on this thread.
        let flags = unsafe { sys::mpv_render_context_update(context.0) };
        if flags & u64::from(sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME) == 0 {
            continue;
        }
        let (Some(width), Some(height)) = (
            property_i64(handle, "dwidth").filter(|w| *w > 0),
            property_i64(handle, "dheight").filter(|h| *h > 0),
        ) else {
            continue;
        };
        let (width, height) = (width as u32, height as u32);
        let started = Instant::now();
        let len = width as usize * height as usize * 4;
        let mut pixels = spare.take().unwrap_or_default();
        pixels.resize(len, 0);

        let mut size = [width as c_int, height as c_int];
        let mut stride = width as usize * 4;
        let format = c"bgr0";
        let mut params = [
            render_param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
                size.as_mut_ptr(),
            ),
            render_param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
                format.as_ptr() as *mut c_char,
            ),
            render_param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
                &mut stride,
            ),
            render_param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
                pixels.as_mut_ptr(),
            ),
            render_param(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
                ptr::null_mut::<c_void>(),
            ),
        ];
        // SAFETY: the context is valid; every pointer in `params` points to
        // live data of the type mpv expects for that parameter, and
        // `pixels` holds `stride * height` bytes.
        let code = unsafe { sys::mpv_render_context_render(context.0, params.as_mut_ptr()) };
        if code < 0 {
            spare = Some(pixels);
            continue;
        }
        // "bgr0" leaves the fourth byte undefined; outputs need it opaque.
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        let sequence = shared.frames.fetch_add(1, Ordering::Relaxed) + 1;
        let frame = Arc::new(VideoFrame {
            width,
            height,
            bgra: pixels,
            sequence,
            ready_at: Instant::now(),
        });
        let previous = shared
            .latest
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(frame);
        // Reuse the previous buffer if no one else holds it.
        spare = previous
            .and_then(|p| Arc::try_unwrap(p).ok())
            .map(|f| f.bgra);
        *shared.size.lock().unwrap_or_else(|e| e.into_inner()) = Some((width, height));
        shared
            .last_cost_micros
            .store(started.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
    // SAFETY: the context was created in `open`, is used only here, and is
    // freed exactly once, before the handle is destroyed.
    unsafe { sys::mpv_render_context_free(context.0) };
}

fn event_loop(handle: &Handle, shared: &Shared) {
    while !shared.stop.load(Ordering::SeqCst) {
        // SAFETY: valid handle; the returned event stays valid until the
        // next mpv_wait_event call on this handle, which only this thread
        // makes.
        let event = unsafe { &*sys::mpv_wait_event(handle.0, 0.25) };
        match event.event_id {
            sys::mpv_event_id_MPV_EVENT_FILE_LOADED => {
                let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                if *state == PlayerState::Loading {
                    *state = PlayerState::Playing;
                }
            }
            sys::mpv_event_id_MPV_EVENT_END_FILE if !event.data.is_null() => {
                // SAFETY: END_FILE events carry an mpv_event_end_file.
                let end = unsafe { &*(event.data as *const sys::mpv_event_end_file) };
                if end.reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_ERROR {
                    shared.set_state(PlayerState::Failed(format!(
                        "could not play the file: {}",
                        error_string(end.error)
                    )));
                } else if end.reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_EOF
                    && !shared.looping
                {
                    shared.set_state(PlayerState::Ended);
                }
            }
            sys::mpv_event_id_MPV_EVENT_PROPERTY_CHANGE if !event.data.is_null() => {
                // SAFETY: PROPERTY_CHANGE events carry an mpv_event_property;
                // the only property observed is the FLAG "eof-reached".
                let property = unsafe { &*(event.data as *const sys::mpv_event_property) };
                let ended = property.format == sys::mpv_format_MPV_FORMAT_FLAG
                    && !property.data.is_null()
                    // SAFETY: a FLAG property's data points to a c_int.
                    && unsafe { *(property.data as *const c_int) } != 0;
                if ended && !shared.looping {
                    shared.set_state(PlayerState::Ended);
                }
            }
            sys::mpv_event_id_MPV_EVENT_SHUTDOWN => break,
            _ => {}
        }
    }
}

fn render_param<T>(kind: sys::mpv_render_param_type, data: *mut T) -> sys::mpv_render_param {
    sys::mpv_render_param {
        type_: kind,
        data: data.cast(),
    }
}

fn property_i64(handle: &Handle, name: &str) -> Option<i64> {
    let name = CString::new(name).ok()?;
    let mut value = 0i64;
    // SAFETY: valid handle; `value` matches the INT64 format.
    let code = unsafe {
        sys::mpv_get_property(
            handle.0,
            name.as_ptr(),
            sys::mpv_format_MPV_FORMAT_INT64,
            (&raw mut value).cast(),
        )
    };
    (code >= 0).then_some(value)
}

fn set_option(handle: &Handle, name: &str, value: &str) -> Result<(), OpenError> {
    let (name_c, value_c) = c_strings(name, value)?;
    // SAFETY: valid handle and NUL-terminated strings that outlive the call.
    let code = unsafe { sys::mpv_set_option_string(handle.0, name_c.as_ptr(), value_c.as_ptr()) };
    if code < 0 {
        return Err(OpenError(format!(
            "libmpv refused option {name}={value}: {}",
            error_string(code)
        )));
    }
    Ok(())
}

fn set_property(handle: &Handle, name: &str, value: &str) -> Result<(), OpenError> {
    let (name_c, value_c) = c_strings(name, value)?;
    // SAFETY: valid handle and NUL-terminated strings that outlive the call.
    let code = unsafe { sys::mpv_set_property_string(handle.0, name_c.as_ptr(), value_c.as_ptr()) };
    if code < 0 {
        return Err(OpenError(error_string(code)));
    }
    Ok(())
}

fn command(handle: &Handle, args: &[&str]) -> Result<(), OpenError> {
    let owned: Vec<CString> = args
        .iter()
        .map(|a| CString::new(*a).map_err(|_| OpenError("text contains a NUL byte".into())))
        .collect::<Result<_, _>>()?;
    let mut pointers: Vec<*const c_char> = owned.iter().map(|a| a.as_ptr()).collect();
    pointers.push(ptr::null());
    // SAFETY: valid handle; `pointers` is a NULL-terminated array of
    // strings that outlive the call.
    let code = unsafe { sys::mpv_command(handle.0, pointers.as_mut_ptr()) };
    if code < 0 {
        return Err(OpenError(format!("libmpv: {}", error_string(code))));
    }
    Ok(())
}

fn c_strings(name: &str, value: &str) -> Result<(CString, CString), OpenError> {
    let bad = |_| OpenError("text contains a NUL byte".into());
    Ok((
        CString::new(name).map_err(bad)?,
        CString::new(value).map_err(bad)?,
    ))
}

fn error_string(code: c_int) -> String {
    // SAFETY: mpv_error_string returns a static NUL-terminated string for
    // any code.
    unsafe { CStr::from_ptr(sys::mpv_error_string(code)) }
        .to_string_lossy()
        .into_owned()
}
