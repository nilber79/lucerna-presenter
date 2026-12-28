//! Slices: parts of an output's picture that go to places of their own.
//! Several projectors make one wide picture, or the pieces of an LED wall
//! are laid out on one display. Where slices overlap, each fades out so
//! that together they are as bright as one.

use crate::language::{t, tf};
use lucerna_storage::settings::{BlendSetting, SliceSetting};

/// The smallest slice, in pixels.
pub(crate) const SMALLEST: u32 = 16;
/// How close an edge has to be to another one to jump to it, in pixels on
/// the operator's screen.
const SNAP: f32 = 7.0;

/// How tall a slice is on its display.
pub(crate) fn height(slice: &SliceSetting) -> u32 {
    let [_, _, w, h] = slice.from;
    (u64::from(slice.width) * u64::from(h) / u64::from(w.max(1))) as u32
}

/// How far each edge of a slice fades out: left, top, right and bottom, in
/// the picture's pixels. It is as far as another slice overlaps it there.
pub(crate) fn overlaps(slices: &[SliceSetting], index: usize) -> [u32; 4] {
    let mut out = [0; 4];
    let Some([x, y, w, h]) = slices.get(index).map(|s| s.from) else {
        return out;
    };
    let shared = |a: u32, along: u32, b: u32, other: u32| {
        (a + along).min(b + other).saturating_sub(a.max(b))
    };
    for (_, other) in slices.iter().enumerate().filter(|(i, _)| *i != index) {
        let [ox, oy, ow, oh] = other.from;
        let (across, down) = (shared(x, w, ox, ow), shared(y, h, oy, oh));
        if across == 0 || down == 0 {
            continue;
        }
        // Side by side when they share more of their height than of their
        // width, as seen from the smaller of the two.
        let beside = u64::from(down) * u64::from(w.min(ow));
        let above = u64::from(across) * u64::from(h.min(oh));
        if beside > above {
            if ox < x && ox + ow < x + w {
                out[0] = out[0].max(across);
            } else if ox > x && ox + ow > x + w {
                out[2] = out[2].max(across);
            }
        } else if above > beside {
            if oy < y && oy + oh < y + h {
                out[1] = out[1].max(down);
            } else if oy > y && oy + oh > y + h {
                out[3] = out[3].max(down);
            }
        }
    }
    out
}

/// How much black lies over a slice at `along` (0 at its edge, 1 where the
/// overlap ends). The light of two slices adds up to that of one.
pub(crate) fn shade(along: f32, blend: &BlendSetting) -> f32 {
    let t = along.clamp(0.0, 1.0);
    // Starts and ends softly, so no line shows.
    let light = t * t * (3.0 - 2.0 * t);
    1.0 - light.powf(10.0 / blend.curve.clamp(10, 30) as f32)
}

/// The displays `slices` are on, each once.
pub(crate) fn displays(slices: &[SliceSetting]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for key in slices.iter().filter_map(|s| s.display.as_ref()) {
        if !out.contains(key) {
            out.push(key.clone());
        }
    }
    out
}

/// One picture across `screens` (each a display's key and size) that stand
/// side by side and overlap by `overlap` pixels. Returns the size of the
/// picture and the slices.
pub(crate) fn side_by_side(
    screens: &[(Option<String>, (u32, u32))],
    overlap: u32,
) -> ((u32, u32), Vec<SliceSetting>) {
    let height = screens.iter().map(|(_, (_, h))| *h).max().unwrap_or(1080);
    let mut slices = Vec::new();
    let mut x = 0;
    let mut end = 0;
    for (i, (key, (w, h))) in screens.iter().enumerate() {
        // The same height of the picture on each.
        let across = (u64::from(*w) * u64::from(height) / u64::from((*h).max(1))) as u32;
        slices.push(SliceSetting {
            name: match (screens.len(), i) {
                (2, 0) => t("Left").into(),
                (2, 1) => t("Right").into(),
                (3, 0) => t("Left").into(),
                (3, 1) => t("Middle").into(),
                (3, 2) => t("Right").into(),
                _ => tf("Projector {}", &[&(i + 1)]),
            },
            display: key.clone(),
            from: [x, 0, across, height],
            at: [0, 0],
            width: *w,
        });
        end = x + across;
        x = end.saturating_sub(overlap.min(across / 2));
    }
    ((end, height), slices)
}

/// The slices of a row by their place from left to right, if they are one:
/// next to each other, and as high as each other in the picture.
fn row(slices: &[SliceSetting]) -> Option<Vec<usize>> {
    let first = slices.first()?.from;
    let mut order: Vec<usize> = (0..slices.len()).collect();
    order.sort_by_key(|i| slices[*i].from[0]);
    let level = |s: &SliceSetting| s.from[1] == first[1] && s.from[3] == first[3];
    let apart = order
        .windows(2)
        .all(|w| slices[w[0]].from[0] < slices[w[1]].from[0]);
    (slices.len() > 1 && apart && slices.iter().all(level)).then_some(order)
}

/// How far the first two slices of a row overlap.
pub(crate) fn overlap(slices: &[SliceSetting]) -> Option<u32> {
    let order = row(slices)?;
    let [a, b] = [slices[order[0]].from, slices[order[1]].from];
    Some((a[0] + a[2]).saturating_sub(b[0]))
}

/// Gives all slices of a row the same overlap. Returns how wide the picture
/// is then.
pub(crate) fn set_overlap(slices: &mut [SliceSetting], overlap: u32) -> Option<u32> {
    let order = row(slices)?;
    let narrowest = slices.iter().map(|s| s.from[2]).min()?;
    let overlap = overlap.min(narrowest / 2);
    let mut x = 0;
    let mut end = 0;
    for i in order {
        slices[i].from[0] = x;
        end = x + slices[i].from[2];
        x = end - overlap;
    }
    Some(end)
}

/// The picture of a display cut into `count` equal pieces, next to each
/// other, where they are now.
pub(crate) fn pieces(key: Option<String>, (w, h): (u32, u32), count: u32) -> Vec<SliceSetting> {
    let count = count.max(1);
    (0..count)
        .map(|i| {
            let (left, right) = (w * i / count, w * (i + 1) / count);
            SliceSetting {
                name: tf("Panel {}", &[&(i + 1)]),
                display: key.clone(),
                from: [left, 0, right - left, h],
                at: [left as i32, 0],
                width: right - left,
            }
        })
        .collect()
}

/// Keeps a slice inside a picture of `size`, and not too small.
pub(crate) fn keep_inside(slice: &mut SliceSetting, (w, h): (u32, u32)) {
    let [x, y, fw, fh] = &mut slice.from;
    *fw = (*fw).clamp(SMALLEST.min(w), w.max(1));
    *fh = (*fh).clamp(SMALLEST.min(h), h.max(1));
    *x = (*x).min(w - (*fw).min(w));
    *y = (*y).min(h - (*fh).min(h));
    slice.width = slice.width.clamp(SMALLEST, 16_384);
}

/// Moves `start` (and with it `start + length`) onto the nearest of
/// `edges` within reach. `scale` is how large a pixel is drawn.
pub(crate) fn snapped(start: f32, length: f32, edges: &[f32], scale: f32) -> f32 {
    let reach = SNAP / scale.max(0.001);
    edges
        .iter()
        .flat_map(|e| [e - start, e - (start + length)])
        .filter(|by| by.abs() <= reach)
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
        .map_or(start, |by| start + by)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hd(key: &str) -> (Option<String>, (u32, u32)) {
        (Some(key.into()), (1920, 1080))
    }

    #[test]
    fn projectors_share_their_overlap() {
        let (size, slices) = side_by_side(&[hd("a"), hd("b")], 288);
        assert_eq!(size, (3552, 1080));
        assert_eq!(slices[1].from, [1632, 0, 1920, 1080]);
        assert_eq!(overlaps(&slices, 0), [0, 0, 288, 0]);
        assert_eq!(overlaps(&slices, 1), [288, 0, 0, 0]);
        assert_eq!(displays(&slices), ["a", "b"]);
        let (_, three) = side_by_side(&[hd("a"), hd("b"), hd("c")], 200);
        assert_eq!(overlaps(&three, 1), [200, 0, 200, 0]);
        // Another shape gets the same height of the picture.
        let (size, two) = side_by_side(&[hd("a"), (None, (1280, 800))], 0);
        assert_eq!(size, (3648, 1080));
        assert_eq!(height(&two[1]), 800);
    }

    #[test]
    fn a_row_gets_another_overlap() {
        let (_, mut three) = side_by_side(&[hd("a"), hd("b"), hd("c")], 200);
        assert_eq!(overlap(&three), Some(200));
        assert_eq!(set_overlap(&mut three, 300), Some(5760 - 600));
        assert_eq!(overlap(&three), Some(300));
        assert_eq!(three[2].from[0], 3240);
        three[1].from[1] = 40;
        assert_eq!(overlap(&three), None);
        assert_eq!(set_overlap(&mut three, 100), None);
    }

    #[test]
    fn four_in_a_square_fade_on_their_inner_edges() {
        let slice = |x, y| SliceSetting {
            name: String::new(),
            display: None,
            from: [x, y, 1000, 600],
            at: [0, 0],
            width: 1000,
        };
        let all = [slice(0, 0), slice(900, 0), slice(0, 500), slice(900, 500)];
        assert_eq!(overlaps(&all, 0), [0, 0, 100, 100]);
        assert_eq!(overlaps(&all, 3), [100, 100, 0, 0]);
    }

    #[test]
    fn a_copy_or_a_detail_does_not_fade() {
        let slice = |from| SliceSetting {
            name: String::new(),
            display: None,
            from,
            at: [0, 0],
            width: 100,
        };
        let same = [slice([0, 0, 1920, 1080]), slice([0, 0, 1920, 1080])];
        assert_eq!(overlaps(&same, 0), [0; 4]);
        let detail = [slice([0, 0, 1920, 1080]), slice([400, 300, 200, 100])];
        assert_eq!(overlaps(&detail, 0), [0; 4]);
        assert_eq!(overlaps(&detail, 1), [0; 4]);
    }

    #[test]
    fn two_faded_edges_are_as_bright_as_one() {
        for curve in [10, 18, 22, 28] {
            let blend = BlendSetting { on: true, curve };
            let gamma = curve as f32 / 10.0;
            for step in 0..=10 {
                let t = step as f32 / 10.0;
                let light = |t| (1.0 - shade(t, &blend)).powf(gamma);
                assert!((light(t) + light(1.0 - t) - 1.0).abs() < 0.001);
            }
        }
    }

    #[test]
    fn pieces_cover_the_display() {
        let p = pieces(None, (1920, 1080), 7);
        assert_eq!(p.iter().map(|s| s.width).sum::<u32>(), 1920);
        assert_eq!(p[6].from[0] + p[6].from[2], 1920);
        assert!((0..7).all(|i| overlaps(&p, i) == [0; 4]));
    }

    #[test]
    fn slices_stay_inside_and_snap() {
        let mut s = pieces(None, (1920, 1080), 1).remove(0);
        s.from = [1800, 1000, 400, 3];
        keep_inside(&mut s, (1920, 1080));
        assert_eq!(s.from, [1520, 1000, 400, 16]);
        assert_eq!(snapped(5.0, 100.0, &[0.0, 500.0], 1.0), 0.0);
        assert_eq!(snapped(397.0, 100.0, &[0.0, 500.0], 1.0), 400.0);
        assert_eq!(snapped(50.0, 100.0, &[0.0, 500.0], 1.0), 50.0);
    }
}
