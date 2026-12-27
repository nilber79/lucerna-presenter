//! Video frames as GPUI draws them: straight from where the player left
//! them, in memory or on the graphics card.

use std::sync::Arc;

use gpui::{
    DevicePixels, PlaneBytes, SurfaceContent, SurfaceFrame, SurfaceImage, SurfaceLayout,
    SurfaceStreamId, YuvColors, YuvMatrix, size,
};
use lucerna_media::{FramePixels, Matrix, PlaneLayout, VideoFrame};

/// The frames of one player, for GPUI.
pub struct Stream {
    id: SurfaceStreamId,
    /// The textures its frames take turns with, by their numbers.
    #[cfg(windows)]
    textures: std::collections::HashMap<u64, Arc<gpui::DxgiTexture>>,
}

/// Lends GPUI the pixels of a frame.
struct Lent(Arc<VideoFrame>);

impl PlaneBytes for Lent {
    fn plane(&self, index: usize) -> (&[u8], usize) {
        match &self.0.pixels {
            FramePixels::Bgra(bytes) => (bytes, self.0.width as usize * 4),
            FramePixels::Planes(pixels) => pixels.planes.plane(index),
            #[cfg(windows)]
            FramePixels::Card(_) => (&[], 0),
        }
    }
}

impl Stream {
    /// For a new player.
    pub fn new() -> Self {
        Self {
            id: SurfaceStreamId::new(),
            #[cfg(windows)]
            textures: Default::default(),
        }
    }

    /// `frame`, number `sequence` of what the stream shows.
    pub fn surface(&mut self, frame: Arc<VideoFrame>, sequence: u64) -> Arc<SurfaceFrame> {
        let pixels = size(
            DevicePixels(frame.width as i32),
            DevicePixels(frame.height as i32),
        );
        let (layout, colors) = match &frame.pixels {
            FramePixels::Bgra(_) => (SurfaceLayout::Bgra, None),
            FramePixels::Planes(pixels) => (
                match pixels.layout {
                    PlaneLayout::Bgra => SurfaceLayout::Bgra,
                    PlaneLayout::Nv12 => SurfaceLayout::Nv12,
                    PlaneLayout::I420 => SurfaceLayout::I420,
                },
                Some(pixels.colors),
            ),
            #[cfg(windows)]
            FramePixels::Card(card) => {
                // Those of another size aren't used again.
                if self.textures.len() > 16 {
                    self.textures.clear();
                }
                let texture = self
                    .textures
                    .entry(card.texture_id())
                    .or_insert_with(|| {
                        Arc::new(gpui::DxgiTexture::new(card.handle(), card.owner()))
                    })
                    .clone();
                let hold = card.hold();
                let content = SurfaceContent::Dxgi { texture, hold };
                return Arc::new(SurfaceFrame::new(self.id, sequence, pixels, content));
            }
        };
        let colors = YuvColors {
            matrix: match colors.map(|c| c.matrix) {
                Some(Matrix::Bt601) => YuvMatrix::Bt601,
                Some(Matrix::Bt2020) => YuvMatrix::Bt2020,
                _ => YuvMatrix::Bt709,
            },
            full_range: colors.is_some_and(|c| c.full_range),
        };
        let content = SurfaceContent::Memory(SurfaceImage {
            layout,
            colors,
            planes: Box::new(Lent(frame)),
        });
        Arc::new(SurfaceFrame::new(self.id, sequence, pixels, content))
    }
}
