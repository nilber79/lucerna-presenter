//! Pictures of an output for something that isn't a display, such as other
//! computers on the network. The output is drawn in a window nobody sees, and
//! its pictures are sent from a thread that keeps the time.

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use gpui::{
    AnyWindowHandle, App, AsyncApp, CapturedFrame, DevicePixels, FrameCapture, WeakEntity,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, size,
};

use crate::outputs::{OutputId, Outputs};

/// A picture that doesn't change is still sent this often, for those who
/// tune in or lost one.
const REPEAT: Duration = Duration::from_millis(200);

/// How often to look for someone watching while nobody is.
const LOOK: Duration = Duration::from_millis(500);

/// How an output is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Format {
    /// What the others see it as.
    pub name: String,
    /// Its size in pixels.
    pub size: (u32, u32),
    /// Pictures per second.
    pub fps: u32,
    /// Whether what is behind the slides is see-through.
    pub clear: bool,
}

/// A picture to send.
#[derive(Default)]
pub struct Picture {
    /// Its rows, four bytes per pixel, with nothing between them. Colors are
    /// not multiplied by their alpha.
    pub bytes: Vec<u8>,
    /// Whether a pixel is red, green, blue, alpha, instead of blue, green,
    /// red, alpha.
    pub is_rgba: bool,
}

/// Something that takes pictures.
pub trait Receiver {
    /// Sends a picture.
    fn send(&mut self, picture: &Picture);
    /// How many are watching.
    fn watchers(&mut self) -> u32;
}

/// The pictures on their way to the thread that sends them.
#[derive(Default)]
struct Shared {
    newest: Mutex<Option<Picture>>,
    /// Used again, so sending doesn't ask for new memory all the time.
    spare: Mutex<Vec<Vec<u8>>>,
    stopped: AtomicBool,
    watchers: AtomicU32,
}

impl Shared {
    fn take(&self, frame: &CapturedFrame<'_>) {
        let mut bytes = lock(&self.spare).pop().unwrap_or_default();
        bytes.clear();
        let row = frame.width * 4;
        for line in frame.bytes.chunks(frame.stride).take(frame.height) {
            bytes.extend_from_slice(&line[..row]);
        }
        let picture = Picture {
            bytes,
            is_rgba: frame.is_rgba,
        };
        if let Some(old) = lock(&self.newest).replace(picture) {
            self.give_back(old);
        }
    }

    fn give_back(&self, picture: Picture) {
        let mut spare = lock(&self.spare);
        if spare.len() < 3 {
            spare.push(picture.bytes);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sends pictures until it is dropped.
struct Sending {
    format: Format,
    shared: Arc<Shared>,
    capture: Arc<FrameCapture>,
    /// Hears when it is time for the next picture.
    next: async_channel::Receiver<()>,
}

impl Drop for Sending {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
    }
}

impl Sending {
    /// Starts a thread that sends to what `open` makes there.
    fn start(format: Format, open: Open) -> Self {
        let shared = Arc::<Shared>::default();
        let (tell, next) = async_channel::bounded(1);
        let (to_send, sent_format) = (shared.clone(), format.clone());
        std::thread::Builder::new()
            .name("feed".into())
            .spawn(move || match open(&sent_format) {
                Ok(receiver) => keep_sending(receiver, &sent_format, &to_send, &tell),
                Err(error) => eprintln!("{}: {error:#}", sent_format.name),
            })
            .map_err(|error| eprintln!("no thread for {}: {error}", format.name))
            .ok();
        let taking = shared.clone();
        let (width, height) = format.size;
        let capture = FrameCapture::new(
            size(DevicePixels(width as i32), DevicePixels(height as i32)),
            move |frame| taking.take(&frame),
        );
        Self {
            format,
            shared,
            capture,
            next,
        }
    }
}

/// Makes what takes the pictures.
pub type Open = fn(&Format) -> anyhow::Result<Box<dyn Receiver>>;

/// Keeps the time: sends the newest picture and asks for the next one.
fn keep_sending(
    mut receiver: Box<dyn Receiver>,
    format: &Format,
    shared: &Shared,
    tell: &async_channel::Sender<()>,
) {
    let step = Duration::from_secs(1) / format.fps.max(1);
    let mut due = Instant::now();
    let mut shown: Option<Picture> = None;
    let mut sent = Instant::now();
    while !shared.stopped.load(Ordering::Acquire) {
        let watchers = receiver.watchers();
        shared.watchers.store(watchers, Ordering::Release);
        if tell.try_send(()).is_err_and(|e| e.is_closed()) {
            return;
        }
        let newest = lock(&shared.newest).take();
        let is_new = newest.is_some();
        if let Some(mut newest) = newest {
            if format.clear {
                divide_by_alpha(&mut newest.bytes);
            }
            if let Some(old) = shown.replace(newest) {
                shared.give_back(old);
            }
        }
        if let Some(picture) = shown
            .as_ref()
            .filter(|_| is_new || sent.elapsed() >= REPEAT)
        {
            receiver.send(picture);
            sent = Instant::now();
        }
        due += if watchers == 0 { LOOK } else { step };
        let now = Instant::now();
        // Don't hurry to catch up after the computer was busy.
        due = due.max(now);
        std::thread::sleep(due - now);
    }
}

/// Takes the alpha out of the colors, which the graphics card multiplied
/// into them.
fn divide_by_alpha(bytes: &mut [u8]) {
    for pixel in bytes.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha != 0 && alpha != 255 {
            for color in &mut pixel[..3] {
                *color = ((u32::from(*color) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
}

/// A window nobody sees. Its size doesn't matter: the pictures have their
/// own.
pub fn window_options(cx: &App) -> WindowOptions {
    // X11 has no windows that start hidden. The tiniest one that no window
    // manager touches will do. On Wayland a window without a picture isn't
    // there.
    let tiny = cx.compositor_name() == "X11";
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::new(
            gpui::Point::default(),
            size(gpui::px(1.0), gpui::px(1.0)),
        ))),
        titlebar: None,
        focus: false,
        show: false,
        kind: if tiny {
            WindowKind::PopUp
        } else {
            WindowKind::Normal
        },
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some("lucerna-presenter".into()),
        ..Default::default()
    }
}

/// Sends the pictures of an output's window until that is closed.
pub async fn run(
    id: OutputId,
    window: AnyWindowHandle,
    outputs: WeakEntity<Outputs>,
    open: Open,
    cx: &mut AsyncApp,
) {
    let mut sending: Option<Sending> = None;
    let mut watchers = 0;
    loop {
        let Ok(Some(format)) = outputs.read_with(cx, |o, _| o.feed_format(id)) else {
            return;
        };
        // Another name, size or speed needs a new start.
        if sending.as_ref().is_none_or(|s| s.format != format) {
            // The old one goes first: two can't have the same name.
            drop(sending.take());
            sending = Some(Sending::start(format, open));
        }
        let Some(now) = &sending else { return };
        let was = watchers;
        watchers = now.shared.watchers.load(Ordering::Acquire);
        if was != watchers
            && outputs
                .update(cx, |o, cx| o.set_watchers(id, watchers, cx))
                .is_err()
        {
            return;
        }
        let drawn = window.update(cx, |_, window, cx| {
            window.capture_frame(&now.capture, cx);
        });
        if drawn.is_err() {
            return;
        }
        if now.next.recv().await.is_err() {
            // What takes the pictures is gone, for example because NDI was
            // removed. Closing the output ends this.
            let wait = cx.background_executor().timer(Duration::from_secs(5));
            wait.await;
            sending = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_get_their_strength_back() {
        let mut bytes = vec![64, 0, 128, 128, 10, 20, 30, 255, 0, 0, 0, 0];
        divide_by_alpha(&mut bytes);
        assert_eq!(bytes, [128, 0, 255, 128, 10, 20, 30, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn rows_come_without_what_is_between_them() {
        let shared = Shared::default();
        shared.take(&CapturedFrame {
            bytes: &[1, 2, 3, 4, 0, 0, 5, 6, 7, 8],
            stride: 6,
            width: 1,
            height: 2,
            is_rgba: false,
        });
        let picture = lock(&shared.newest).take().unwrap();
        assert_eq!(picture.bytes, [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn it_sends_the_newest_picture_and_stops() {
        struct Count(Arc<AtomicU32>);
        impl Receiver for Count {
            fn send(&mut self, picture: &Picture) {
                assert_eq!(picture.bytes, [9, 9, 9, 9]);
                self.0.fetch_add(1, Ordering::AcqRel);
            }
            fn watchers(&mut self) -> u32 {
                1
            }
        }
        let format = Format {
            name: "Test".into(),
            size: (1, 1),
            fps: 100,
            clear: false,
        };
        let shared = Arc::<Shared>::default();
        shared.take(&CapturedFrame {
            bytes: &[9, 9, 9, 9],
            stride: 4,
            width: 1,
            height: 1,
            is_rgba: true,
        });
        let sent = Arc::<AtomicU32>::default();
        let (tell, next) = async_channel::bounded(1);
        let receiver = Box::new(Count(sent.clone()));
        let of_thread = shared.clone();
        let thread = std::thread::spawn(move || keep_sending(receiver, &format, &of_thread, &tell));
        assert!(next.recv_blocking().is_ok());
        assert!(next.recv_blocking().is_ok());
        shared.stopped.store(true, Ordering::Release);
        thread.join().unwrap();
        assert!(sent.load(Ordering::Acquire) >= 1);
        assert_eq!(shared.watchers.load(Ordering::Acquire), 1);
    }
}
