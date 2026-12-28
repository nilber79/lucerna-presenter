//! A window's picture handed to the program instead of shown on a display.

use crate::{DevicePixels, Size};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

/// How many pictures may be on their way from the graphics card at once.
const MOST_WAITING: usize = 3;

/// A finished picture. Its colors are already multiplied by their alpha.
pub struct CapturedFrame<'a> {
    /// The rows, four bytes per pixel, each `stride` bytes long.
    pub bytes: &'a [u8],
    /// The bytes from one row to the next, at least four for each pixel.
    pub stride: usize,
    /// Pixels across.
    pub width: usize,
    /// Pixels down.
    pub height: usize,
    /// Whether a pixel is red, green, blue, alpha, instead of blue, green,
    /// red, alpha.
    pub is_rgba: bool,
}

type Sink = Box<dyn Fn(CapturedFrame<'_>) + Send + Sync>;

/// Where a window's pictures go when it is drawn with
/// [`Window::capture_frame`](crate::Window::capture_frame).
pub struct FrameCapture {
    size: Size<DevicePixels>,
    sink: Sink,
    waiting: AtomicUsize,
    begun: AtomicUsize,
}

impl FrameCapture {
    /// Pictures of `size`, handed to `sink` in the order they were drawn. It
    /// may be called on any thread.
    pub fn new(
        size: Size<DevicePixels>,
        sink: impl Fn(CapturedFrame<'_>) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            size,
            sink: Box::new(sink),
            waiting: AtomicUsize::new(0),
            begun: AtomicUsize::new(0),
        })
    }

    /// The size of the pictures in pixels.
    pub fn size(&self) -> Size<DevicePixels> {
        self.size
    }

    /// For renderers: a picture has been drawn and is on its way.
    pub fn begin(self: &Arc<Self>) -> PendingFrame {
        self.waiting.fetch_add(1, Ordering::AcqRel);
        self.begun.fetch_add(1, Ordering::AcqRel);
        PendingFrame(self.clone())
    }

    pub(crate) fn is_waiting(&self) -> bool {
        self.waiting.load(Ordering::Acquire) > 0
    }

    pub(crate) fn has_room(&self) -> bool {
        self.waiting.load(Ordering::Acquire) < MOST_WAITING
    }

    pub(crate) fn begun(&self) -> usize {
        self.begun.load(Ordering::Acquire)
    }
}

/// A picture on its way from the graphics card.
pub struct PendingFrame(Arc<FrameCapture>);

impl PendingFrame {
    /// Hands the finished picture over.
    pub fn deliver(self, frame: CapturedFrame<'_>) {
        (self.0.sink)(frame);
    }
}

impl Drop for PendingFrame {
    fn drop(&mut self) {
        self.0.waiting.fetch_sub(1, Ordering::AcqRel);
    }
}

/// What a renderer does with a scene that isn't for its window.
#[derive(Clone)]
pub struct CaptureRequest {
    /// Where the picture goes.
    pub capture: Arc<FrameCapture>,
    /// Whether to draw one, or only hand over those that are ready.
    pub draw: bool,
}
