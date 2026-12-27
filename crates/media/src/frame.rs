//! Decoded video frames and where their pixels are.

use std::{fmt, time::Instant};

/// One decoded video frame. It is opaque, whatever alpha its pixels have.
pub struct VideoFrame {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Its pixels.
    pub pixels: FramePixels,
    /// Counts up by one for every frame the player produces, so a consumer
    /// can tell how many it skipped.
    pub sequence: u64,
    /// When the backend finished making this frame, for measuring the time
    /// from decode to screen.
    pub ready_at: Instant,
}

/// Where a frame's pixels are.
pub enum FramePixels {
    /// Tightly packed B, G, R and a byte that isn't used.
    Bgra(Vec<u8>),
    /// As a decoder left them.
    Planes(PlanePixels),
    /// In a texture on the graphics card. They never were in memory.
    #[cfg(all(windows, feature = "gstreamer"))]
    Card(crate::card::CardPixels),
}

/// Pixels in one or more planes, with rows that may have bytes at their end
/// that aren't used.
pub struct PlanePixels {
    /// What the planes are.
    pub layout: PlaneLayout,
    /// How YUV turns into RGB.
    pub colors: Colors,
    /// The planes.
    pub planes: Box<dyn Planes>,
}

/// Gives the bytes of planes, from wherever they are.
pub trait Planes: Send + Sync {
    /// A plane's bytes, and how many lie between the starts of two rows.
    fn plane(&self, index: usize) -> (&[u8], usize);
}

/// The planes of [`PlanePixels`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaneLayout {
    /// One: B, G, R and a byte that isn't used.
    Bgra,
    /// Two: Y, then U and V together at half the size.
    Nv12,
    /// Three: Y, then U and V at half the size.
    I420,
}

/// How YUV turns into RGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    /// The standard.
    pub matrix: Matrix,
    /// Whether every value from 0 to 255 is used, not only 16 to 235.
    pub full_range: bool,
}

/// The standards for turning YUV into RGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Matrix {
    /// Standard definition and JPEG.
    Bt601,
    /// High definition.
    Bt709,
    /// Ultra high definition.
    Bt2020,
}

impl PlaneLayout {
    /// How many planes there are.
    pub fn count(self) -> usize {
        match self {
            Self::Bgra => 1,
            Self::Nv12 => 2,
            Self::I420 => 3,
        }
    }
}

impl fmt::Debug for VideoFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VideoFrame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("sequence", &self.sequence)
            .finish_non_exhaustive()
    }
}

impl VideoFrame {
    /// The frame as BGRA, made smaller by a whole number when it is wider
    /// than `widest`. `None` when a texture can't be read.
    pub fn to_bgra(&self, widest: u32) -> Option<crate::Pixels> {
        match &self.pixels {
            FramePixels::Bgra(pixels) => Some(crate::filter::no_wider(
                self.width,
                self.height,
                pixels,
                widest,
            )),
            FramePixels::Planes(pixels) => Some(pixels.to_bgra(self.width, self.height, widest)),
            #[cfg(all(windows, feature = "gstreamer"))]
            FramePixels::Card(pixels) => {
                let (width, height, pixels) = pixels.read()?;
                Some(crate::filter::no_wider(width, height, &pixels, widest))
            }
        }
    }
}

impl Matrix {
    /// How much of red and of blue is in Y.
    fn weights(self) -> (f32, f32) {
        match self {
            Self::Bt601 => (0.299, 0.114),
            Self::Bt709 => (0.2126, 0.0722),
            Self::Bt2020 => (0.2627, 0.0593),
        }
    }
}

impl PlanePixels {
    fn to_bgra(&self, width: u32, height: u32, widest: u32) -> crate::Pixels {
        let by = width.div_ceil(widest.max(1)).max(1);
        let (w, h) = ((width / by).max(1), (height / by).max(1));
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        let (luma, luma_row) = self.planes.plane(0);
        let half = by / 2;
        if self.layout == PlaneLayout::Bgra {
            for y in 0..h {
                let row = &luma[(y * by + half).min(height - 1) as usize * luma_row..];
                for x in 0..w {
                    let at = (x * by + half).min(width - 1) as usize * 4;
                    out.extend_from_slice(&[row[at], row[at + 1], row[at + 2], 255]);
                }
            }
            return (w, h, out);
        }
        let (red, blue) = self.colors.matrix.weights();
        let green = 1.0 - red - blue;
        let (scale, black, chroma) = if self.colors.full_range {
            (1.0, 0, 1.0)
        } else {
            (255.0 / 219.0, 16, 255.0 / 224.0)
        };
        // Sixteen bits after the point.
        let fixed = |v: f32| (v * 65536.0).round() as i32;
        let y_by = fixed(scale);
        let r_by = fixed(2.0 * (1.0 - red) * chroma);
        let b_by = fixed(2.0 * (1.0 - blue) * chroma);
        let gu = fixed(2.0 * (1.0 - blue) * blue / green * chroma);
        let gv = fixed(2.0 * (1.0 - red) * red / green * chroma);
        let (us, u_row) = self.planes.plane(1);
        for y in 0..h {
            let from = (y * by + half).min(height - 1) as usize;
            let row = &luma[from * luma_row..];
            let u_line = &us[from / 2 * u_row..];
            let v_line = match self.layout {
                PlaneLayout::I420 => {
                    let (vs, v_row) = self.planes.plane(2);
                    &vs[from / 2 * v_row..]
                }
                _ => u_line,
            };
            for x in 0..w {
                let at = (x * by + half).min(width - 1) as usize;
                let (u, v) = match self.layout {
                    PlaneLayout::I420 => (u_line[at / 2], v_line[at / 2]),
                    _ => (u_line[at / 2 * 2], u_line[at / 2 * 2 + 1]),
                };
                let light = (i32::from(row[at]) - black) * y_by + 32768;
                let (u, v) = (i32::from(u) - 128, i32::from(v) - 128);
                let byte = |v: i32| (v >> 16).clamp(0, 255) as u8;
                out.extend_from_slice(&[
                    byte(light + u * b_by),
                    byte(light - u * gu - v * gv),
                    byte(light + v * r_by),
                    255,
                ]);
            }
        }
        (w, h, out)
    }
}

/// Planes that were copied.
pub(crate) struct Copied(pub(crate) Vec<(Vec<u8>, usize)>);

impl Planes for Copied {
    fn plane(&self, index: usize) -> (&[u8], usize) {
        let (bytes, stride) = &self.0[index];
        (bytes, *stride)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuv_turns_into_rgb() {
        // Red in high definition video, in both layouts, with unused bytes
        // at the end of each row.
        let y = (vec![63; 6 * 4], 6);
        let planes = |layout, chroma: Vec<(Vec<u8>, usize)>| PlanePixels {
            layout,
            colors: Colors {
                matrix: Matrix::Bt709,
                full_range: false,
            },
            planes: Box::new(Copied([vec![y.clone()], chroma].concat())),
        };
        for pixels in [
            planes(
                PlaneLayout::Nv12,
                vec![([102, 240, 102, 240, 0, 0].repeat(2), 6)],
            ),
            planes(
                PlaneLayout::I420,
                vec![(vec![102; 4], 2), (vec![240; 4], 2)],
            ),
        ] {
            for (widest, size) in [(1920, (4, 4)), (2, (2, 2))] {
                let (w, h, out) = pixels.to_bgra(4, 4, widest);
                assert_eq!((w, h), size);
                assert_eq!(out.len(), (w * h * 4) as usize);
                for p in out.as_chunks::<4>().0 {
                    assert!(p[0] < 4 && p[1] < 4 && p[2] > 251 && p[3] == 255, "{p:?}");
                }
            }
        }
    }
}
