//! Brightness, contrast, color and blur for pictures and video frames.

use lucerna_core::PictureFilter;

/// The widest blur, as a part of the picture's width.
const WIDEST: f32 = 0.05;

/// A picture as width, height and tightly packed BGRA pixels.
pub type Pixels = (u32, u32, Vec<u8>);

/// `bgra`, a picture `width` by `height`, with `filter` on it. A blurred
/// picture comes back smaller: it has no detail to lose, less work is left
/// for the rest of the way, and drawing it at full size smooths it further.
pub fn filtered(width: u32, height: u32, bgra: &[u8], filter: &PictureFilter) -> Pixels {
    let (mut width, mut height) = (width, height);
    let mut pixels = if filter.blur == 0 {
        bgra.to_vec()
    } else {
        let radius = width as f32 * WIDEST * f32::from(filter.blur.min(100)) / 100.0;
        // About four pixels of blur are left to do after shrinking.
        let shrink = ((radius / 4.0) as u32).clamp(1, width.min(height).max(1));
        let (w, h, mut small) = shrunk(width, height, bgra, shrink);
        (width, height) = (w, h);
        let left = (radius / shrink as f32).round().max(1.0) as usize;
        // Three plain averages make a smooth blur.
        let mut other = vec![0; small.len()];
        for _ in 0..3 {
            average_rows(&small, &mut other, w as usize, left);
            average_columns(&other, &mut small, w as usize, h as usize, left);
        }
        small
    };
    recolor(&mut pixels, filter);
    (width, height, pixels)
}

/// The picture made smaller by a whole number when it is wider than `widest`.
pub(crate) fn no_wider(width: u32, height: u32, bgra: &[u8], widest: u32) -> Pixels {
    shrunk(width, height, bgra, width.div_ceil(widest.max(1)).max(1))
}

/// The picture with each `by` × `by` square averaged into one pixel.
fn shrunk(width: u32, height: u32, bgra: &[u8], by: u32) -> Pixels {
    let (w, h) = ((width / by).max(1), (height / by).max(1));
    if by == 1 {
        return (w, h, bgra.to_vec());
    }
    let (by, stride) = (by as usize, width as usize * 4);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    let mut sums = vec![[0u32; 4]; w as usize];
    for band in bgra.chunks(stride * by).take(h as usize) {
        sums.fill([0; 4]);
        let rows = band.len() / stride;
        for row in band.chunks_exact(stride) {
            for (sum, square) in sums.iter_mut().zip(row.chunks_exact(by * 4)) {
                for pixel in square.as_chunks::<4>().0 {
                    for c in 0..4 {
                        sum[c] += u32::from(pixel[c]);
                    }
                }
            }
        }
        let count = (rows * by).max(1) as u32;
        for sum in &sums {
            out.extend(sum.map(|s| (s / count) as u8));
        }
    }
    (w, h, out)
}

/// Averages each pixel with `r` pixels left and right of it.
fn average_rows(from: &[u8], to: &mut [u8], width: usize, r: usize) {
    let stride = width * 4;
    for (from, to) in from.chunks_exact(stride).zip(to.chunks_exact_mut(stride)) {
        average_line(from, to, width, r, 0, 4);
    }
}

/// Averages each pixel with `r` pixels above and below it.
fn average_columns(from: &[u8], to: &mut [u8], width: usize, height: usize, r: usize) {
    for x in 0..width {
        average_line(from, to, height, r, x * 4, width * 4);
    }
}

/// Averages `count` pixels that lie `step` bytes apart from `start` on. The
/// edge pixels stand in for what is beyond them.
fn average_line(from: &[u8], to: &mut [u8], count: usize, r: usize, start: usize, step: usize) {
    let span = (2 * r + 1) as u32;
    let at = |i: isize| start + i.clamp(0, count as isize - 1) as usize * step;
    for c in 0..4 {
        let mut sum: u32 = (-(r as isize)..=r as isize)
            .map(|i| u32::from(from[at(i) + c]))
            .sum();
        for i in 0..count as isize {
            to[at(i) + c] = (sum / span) as u8;
            sum += u32::from(from[at(i + r as isize + 1) + c]);
            sum -= u32::from(from[at(i - r as isize) + c]);
        }
    }
}

/// Changes brightness, contrast and how strong the colors are.
fn recolor(bgra: &mut [u8], filter: &PictureFilter) {
    if filter.brightness == 0 && filter.contrast == 0 && filter.saturation == 0 {
        return;
    }
    let part = |percent: i8| f32::from(percent.clamp(-100, 100)) / 100.0;
    // Full contrast is four times as steep, none is flat gray.
    let steep = if filter.contrast >= 0 {
        1.0 + part(filter.contrast) * 3.0
    } else {
        1.0 + part(filter.contrast)
    };
    let brighter = part(filter.brightness);
    let table: [u8; 256] = std::array::from_fn(|v| {
        let v = (v as f32 / 255.0 - 0.5) * steep + 0.5;
        let v = v.clamp(0.0, 1.0);
        // Brighter lifts the dark parts and leaves white white; darker
        // dims everything alike.
        let v = if brighter >= 0.0 {
            v + (1.0 - v) * brighter * 0.8
        } else {
            v * (1.0 + brighter)
        };
        (v * 255.0).round() as u8
    });
    let color = if filter.saturation >= 0 {
        256 + i32::from(filter.saturation) * 512 / 100
    } else {
        256 + i32::from(filter.saturation.max(-100)) * 256 / 100
    };
    for pixel in bgra.as_chunks_mut::<4>().0 {
        if color != 256 {
            let [b, g, r] = [pixel[0], pixel[1], pixel[2]].map(i32::from);
            let gray = (b * 18 + g * 183 + r * 55) >> 8;
            for c in &mut pixel[..3] {
                *c = (gray + (((i32::from(*c) - gray) * color) >> 8)).clamp(0, 255) as u8;
            }
        }
        for c in &mut pixel[..3] {
            *c = table[usize::from(*c)];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32, at: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| at(x, y))
            .collect()
    }

    #[test]
    fn blur_smooths_an_edge_and_keeps_the_picture() {
        let split = picture(
            320,
            180,
            |x, _| if x < 160 { [0, 0, 0, 255] } else { [255; 4] },
        );
        let filter = PictureFilter {
            blur: 100,
            ..PictureFilter::default()
        };
        let (w, h, out) = filtered(320, 180, &split, &filter);
        assert_eq!(out.len(), (w * h * 4) as usize);
        assert!((f64::from(w) / f64::from(h) - 16.0 / 9.0).abs() < 0.05);
        let row: Vec<u8> = out[..w as usize * 4].chunks(4).map(|p| p[0]).collect();
        assert_eq!((row[0], row[w as usize - 1]), (0, 255));
        assert!(row.is_sorted(), "{row:?}");
        assert!(row.iter().filter(|v| (30..225).contains(*v)).count() > 5);
        assert!(out.chunks(4).all(|p| p[3] == 255));
    }

    #[test]
    fn colors_change_as_asked() {
        let red = [40u8, 40, 200, 255];
        let gray = PictureFilter {
            saturation: -100,
            ..PictureFilter::default()
        };
        let (_, _, out) = filtered(1, 1, &red, &gray);
        assert!(out[0] == out[1] && out[1] == out[2], "{out:?}");
        let bright = PictureFilter {
            brightness: 50,
            ..PictureFilter::default()
        };
        let (_, _, out) = filtered(1, 1, &red, &bright);
        assert!(out[0] > 90 && out[2] > 200, "{out:?}");
        assert_eq!(filtered(1, 1, &red, &PictureFilter::default()).2, red);
    }
}
