#[cfg(target_os = "windows")]
use std::any::Any;
use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use crate::{
    App, Bounds, DevicePixels, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId,
    ObjectFit, Pixels, Size, Style, StyleRefinement, Styled, Window,
};
#[cfg(any(target_os = "macos", target_os = "ios"))]
use objc2_core_foundation::CFRetained;
#[cfg(any(target_os = "macos", target_os = "ios"))]
use objc2_core_video::{CVPixelBuffer, CVPixelBufferGetHeight, CVPixelBufferGetWidth};
use refineable::Refineable;

/// Names one source of [`SurfaceFrame`]s, such as a playing video. Renderers
/// keep the textures of a stream between its frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceStreamId(u64);

impl SurfaceStreamId {
    /// An id no other stream has.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(next_id())
    }
}

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// An opaque picture made outside GPUI, such as a frame of a video. It is
/// drawn from its own texture, not from the sprite atlas, so a new one for
/// every display refresh costs little.
pub struct SurfaceFrame {
    stream: SurfaceStreamId,
    sequence: u64,
    size: Size<DevicePixels>,
    content: SurfaceContent,
    failed: AtomicBool,
}

/// Where the pixels of a [`SurfaceFrame`] are.
pub enum SurfaceContent {
    /// In memory. The renderer uploads them, and the graphics card turns
    /// video's YUV into RGB.
    Memory(SurfaceImage),
    /// On the graphics card, in a texture that another Direct3D device shares.
    #[cfg(target_os = "windows")]
    Dxgi {
        /// The texture.
        texture: Arc<DxgiTexture>,
        /// Dropped once no window can draw the frame anymore, so that the
        /// other device knows when it may draw into the texture again.
        hold: Box<dyn Any + Send + Sync>,
    },
}

impl SurfaceFrame {
    /// Frame `sequence` of `stream`. The number tells renderers whether they
    /// have uploaded the frame already.
    pub fn new(
        stream: SurfaceStreamId,
        sequence: u64,
        size: Size<DevicePixels>,
        content: SurfaceContent,
    ) -> Self {
        Self {
            stream,
            sequence,
            size,
            content,
            failed: AtomicBool::new(false),
        }
    }

    /// The stream it belongs to.
    pub fn stream(&self) -> SurfaceStreamId {
        self.stream
    }

    /// Its number in the stream.
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    /// Its size in pixels.
    pub fn size(&self) -> Size<DevicePixels> {
        self.size
    }

    /// Where its pixels are.
    pub fn content(&self) -> &SurfaceContent {
        &self.content
    }

    /// Whether a renderer could not draw it, for example because its texture
    /// is on another graphics card. Send later frames another way then.
    pub fn has_failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    /// Marks that a renderer could not draw it. For renderers.
    pub fn set_failed(&self) {
        self.failed.store(true, Ordering::Relaxed);
    }
}

impl fmt::Debug for SurfaceFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SurfaceFrame")
            .field("stream", &self.stream)
            .field("sequence", &self.sequence)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// 8-bit pixels in memory.
pub struct SurfaceImage {
    /// How its planes are laid out.
    pub layout: SurfaceLayout,
    /// How YUV values turn into RGB. BGRA pixels don't use it.
    pub colors: YuvColors,
    /// The pixels.
    pub planes: Box<dyn PlaneBytes>,
}

/// Gives a renderer the pixels of a [`SurfaceImage`], from wherever they are.
pub trait PlaneBytes: Send + Sync {
    /// The bytes of a plane and how many of them lie between the starts of
    /// two rows. The last row may be shorter.
    fn plane(&self, index: usize) -> (&[u8], usize);
}

/// How the planes of a [`SurfaceImage`] are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceLayout {
    /// One plane of B, G, R and a byte that isn't used.
    Bgra,
    /// Two planes: Y, then U and V together at half the size.
    Nv12,
    /// Three planes: Y, then U and V at half the size.
    I420,
}

impl SurfaceLayout {
    /// How many planes there are.
    pub fn planes(self) -> usize {
        match self {
            Self::Bgra => 1,
            Self::Nv12 => 2,
            Self::I420 => 3,
        }
    }

    /// How many values each pixel of a plane has.
    pub fn values(self, plane: usize) -> usize {
        match (self, plane) {
            (Self::Bgra, _) => 4,
            (Self::Nv12, 1) => 2,
            _ => 1,
        }
    }

    /// The size of a plane of an image this wide and high.
    pub fn plane_size(self, plane: usize, size: Size<DevicePixels>) -> (u32, u32) {
        let (width, height) = (size.width.0.max(1) as u32, size.height.0.max(1) as u32);
        match plane {
            0 => (width, height),
            _ => (width.div_ceil(2), height.div_ceil(2)),
        }
    }
}

/// How the values of a [`SurfaceImage`] turn into RGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YuvColors {
    /// The standard they follow.
    pub matrix: YuvMatrix,
    /// Whether they use every value from 0 to 255; video mostly stays
    /// between 16 and 235.
    pub full_range: bool,
}

/// A standard for turning YUV into RGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YuvMatrix {
    /// Standard definition and JPEG.
    Bt601,
    /// High definition.
    Bt709,
    /// Ultra high definition.
    Bt2020,
}

impl YuvColors {
    /// One row for each of red, green and blue: what Y, U and V (from 0 to 1)
    /// are multiplied by, and what is added.
    pub fn to_rgb(self) -> [[f32; 4]; 3] {
        let (red, blue) = match self.matrix {
            YuvMatrix::Bt601 => (0.299, 0.114),
            YuvMatrix::Bt709 => (0.2126, 0.0722),
            YuvMatrix::Bt2020 => (0.2627, 0.0593),
        };
        let green = 1.0 - red - blue;
        let (y, black, c) = if self.full_range {
            (1.0, 0.0, 1.0)
        } else {
            (255.0 / 219.0, 16.0 / 255.0, 255.0 / 224.0)
        };
        let gray = 128.0 / 255.0;
        let row = |u: f32, v: f32| {
            let (u, v) = (u * c, v * c);
            [y, u, v, -y * black - (u + v) * gray]
        };
        [
            row(0.0, 2.0 * (1.0 - red)),
            row(
                -2.0 * (1.0 - blue) * blue / green,
                -2.0 * (1.0 - red) * red / green,
            ),
            row(2.0 * (1.0 - blue), 0.0),
        ]
    }
}

/// A BGRA texture that another Direct3D 11 device on the same graphics card
/// draws into. It was made with `D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX`, and
/// both sides take its mutex with key 0 and give it back with key 0.
///
/// Don't draw into it again while a [`SurfaceFrame`] with it can be drawn.
#[cfg(target_os = "windows")]
pub struct DxgiTexture {
    id: u64,
    handle: isize,
    _owner: Box<dyn Any + Send + Sync>,
}

#[cfg(target_os = "windows")]
impl DxgiTexture {
    /// The texture behind `handle`, from `IDXGIResource::GetSharedHandle`.
    /// `owner` is whatever keeps the texture; it is dropped with this.
    pub fn new(handle: isize, owner: Box<dyn Any + Send + Sync>) -> Self {
        Self {
            id: next_id(),
            handle,
            _owner: owner,
        }
    }

    /// Tells it from every other texture, also from one that gets the same
    /// handle later.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The shared handle.
    pub fn handle(&self) -> isize {
        self.handle
    }
}

/// A source of a surface's content.
#[derive(Clone, Debug)]
pub enum SurfaceSource {
    /// A CoreVideo image buffer
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    Surface(CFRetained<CVPixelBuffer>),
    /// A picture made outside GPUI.
    Frame(Arc<SurfaceFrame>),
}

impl SurfaceSource {
    fn size(&self) -> Size<DevicePixels> {
        match self {
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            SurfaceSource::Surface(surface) => crate::size(
                CVPixelBufferGetWidth(surface).into(),
                CVPixelBufferGetHeight(surface).into(),
            ),
            SurfaceSource::Frame(frame) => frame.size(),
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
impl From<CFRetained<CVPixelBuffer>> for SurfaceSource {
    fn from(value: CFRetained<CVPixelBuffer>) -> Self {
        SurfaceSource::Surface(value)
    }
}

impl From<Arc<SurfaceFrame>> for SurfaceSource {
    fn from(value: Arc<SurfaceFrame>) -> Self {
        SurfaceSource::Frame(value)
    }
}

/// A surface element.
pub struct Surface {
    source: SurfaceSource,
    object_fit: ObjectFit,
    style: StyleRefinement,
}

/// Create a new surface element.
pub fn surface(source: impl Into<SurfaceSource>) -> Surface {
    Surface {
        source: source.into(),
        object_fit: ObjectFit::Contain,
        style: Default::default(),
    }
}

impl Surface {
    /// Set the object fit for the image.
    pub fn object_fit(mut self, object_fit: ObjectFit) -> Self {
        self.object_fit = object_fit;
        self
    }
}

impl Element for Surface {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.refine(&self.style);
        let layout_id = window.request_layout(style, [], cx);
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        _: &mut App,
    ) {
        let new_bounds = self.object_fit.get_bounds(bounds, self.source.size());
        // TODO: Add support for corner_radii
        window.paint_surface(new_bounds, self.source.clone());
    }
}

impl Styled for Surface {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuv_black_white_and_red() {
        for matrix in [YuvMatrix::Bt601, YuvMatrix::Bt709, YuvMatrix::Bt2020] {
            for full_range in [false, true] {
                let rows = YuvColors { matrix, full_range }.to_rgb();
                let rgb = |y: f32, u: f32, v: f32| {
                    rows.map(|r| r[0] * y / 255.0 + r[1] * u / 255.0 + r[2] * v / 255.0 + r[3])
                };
                let (black, white) = if full_range { (0.0, 255.0) } else { (16.0, 235.0) };
                for c in rgb(black, 128.0, 128.0) {
                    assert!(c.abs() < 0.001);
                }
                for c in rgb(white, 128.0, 128.0) {
                    assert!((c - 1.0).abs() < 0.001);
                }
            }
        }
        // BT.709 red in video range.
        let rows = YuvColors {
            matrix: YuvMatrix::Bt709,
            full_range: false,
        }
        .to_rgb();
        let red = rows.map(|r| (r[0] * 63.0 + r[1] * 102.0 + r[2] * 240.0) / 255.0 + r[3]);
        assert!((red[0] - 1.0).abs() < 0.01 && red[1].abs() < 0.01 && red[2].abs() < 0.01);
    }
}
