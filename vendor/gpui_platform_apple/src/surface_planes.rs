//! The planes of pictures from outside GPUI, such as frames of a video.

use std::ptr;

use anyhow::{Context as _, Result};
use gpui::{
    DevicePixels, PaintSurface, Size, SurfaceContent, SurfaceFrame, SurfaceSource, SurfaceStreamId,
    SurfaceImage, SurfaceLayout,
};
use gpui_util::collections::FxHashMap;
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_metal::{
    MTLDevice, MTLOrigin, MTLPixelFormat, MTLRegion, MTLSize, MTLStorageMode, MTLTexture,
    MTLTextureDescriptor, MTLTextureUsage,
};

/// How many frames of a stream can be on the graphics card at a time. It may
/// still draw the last ones while the next one is written.
const FRAMES: usize = 4;

/// The textures of one frame.
pub(crate) type Planes = Vec<Retained<ProtocolObject<dyn MTLTexture>>>;

/// The uploaded frames of the streams in a window.
#[derive(Default)]
pub(crate) struct SurfacePlanes {
    streams: FxHashMap<SurfaceStreamId, Stream>,
}

struct Stream {
    layout: SurfaceLayout,
    size: Size<DevicePixels>,
    sequence: Option<u64>,
    /// The newest frame is last.
    frames: Vec<Planes>,
}

impl SurfacePlanes {
    /// Lets go of the streams that aren't in the scene anymore.
    pub(crate) fn retain(&mut self, surfaces: &[PaintSurface]) {
        self.streams.retain(|stream, _| {
            surfaces.iter().any(
                |s| matches!(&s.source, SurfaceSource::Frame(frame) if frame.stream() == *stream),
            )
        });
    }

    /// The textures of `frame`, uploaded if it is new. `None` when it can't
    /// be shown: that must not stop the window from drawing.
    pub(crate) fn of(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        shared_storage: bool,
        frame: &SurfaceFrame,
    ) -> Option<Planes> {
        if frame.has_failed() {
            return None;
        }
        let SurfaceContent::Memory(image) = frame.content();
        self.upload(device, shared_storage, frame, image)
            .inspect_err(|error| {
                log::error!("a surface can't be drawn: {error:#}");
                frame.set_failed();
            })
            .ok()
    }

    fn upload(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        shared_storage: bool,
        frame: &SurfaceFrame,
        image: &SurfaceImage,
    ) -> Result<Planes> {
        let (layout, size) = (image.layout, frame.size());
        let stream = self
            .streams
            .entry(frame.stream())
            .or_insert_with(|| Stream {
                layout,
                size,
                sequence: None,
                frames: Vec::new(),
            });
        if stream.layout != layout || stream.size != size {
            stream.layout = layout;
            stream.size = size;
            stream.sequence = None;
            stream.frames.clear();
        }
        if stream.sequence != Some(frame.sequence()) {
            let planes = if stream.frames.len() < FRAMES {
                new_planes(device, shared_storage, layout, size)?
            } else {
                stream.frames.remove(0)
            };
            for (index, texture) in planes.iter().enumerate() {
                write_plane(texture, image, index, size)?;
            }
            stream.frames.push(planes);
            stream.sequence = Some(frame.sequence());
        }
        stream.frames.last().cloned().context("no frame")
    }
}

fn new_planes(
    device: &ProtocolObject<dyn MTLDevice>,
    shared_storage: bool,
    layout: SurfaceLayout,
    size: Size<DevicePixels>,
) -> Result<Planes> {
    (0..layout.planes())
        .map(|index| {
            let (width, height) = layout.plane_size(index, size);
            anyhow::ensure!(
                width <= 16384 && height <= 16384,
                "{width} by {height} is too big"
            );
            let descriptor = MTLTextureDescriptor::new();
            // SAFETY: The size is within what Metal takes and not zero.
            unsafe {
                descriptor.setWidth(width as usize);
                descriptor.setHeight(height as usize);
            }
            descriptor.setPixelFormat(match layout.values(index) {
                1 => MTLPixelFormat::R8Unorm,
                2 => MTLPixelFormat::RG8Unorm,
                _ => MTLPixelFormat::BGRA8Unorm,
            });
            descriptor.setUsage(MTLTextureUsage::ShaderRead);
            descriptor.setStorageMode(if shared_storage {
                MTLStorageMode::Shared
            } else {
                MTLStorageMode::Managed
            });
            device
                .newTextureWithDescriptor(&descriptor)
                .context("creating a plane's texture")
        })
        .collect()
}

fn write_plane(
    texture: &ProtocolObject<dyn MTLTexture>,
    image: &SurfaceImage,
    index: usize,
    size: Size<DevicePixels>,
) -> Result<()> {
    let (width, height) = image.layout.plane_size(index, size);
    let (bytes, stride) = image.planes.plane(index);
    let row = width as usize * image.layout.values(index);
    anyhow::ensure!(
        stride >= row && bytes.len() >= stride * (height as usize - 1) + row,
        "plane {index} is too short"
    );
    let region = MTLRegion {
        origin: MTLOrigin { x: 0, y: 0, z: 0 },
        size: MTLSize {
            width: width as usize,
            height: height as usize,
            depth: 1,
        },
    };
    // SAFETY: `bytes` has every row of the region.
    unsafe {
        texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(
            region,
            0,
            ptr::NonNull::from(bytes).cast(),
            stride,
        );
    }
    Ok(())
}
