//! Draws elements that are turned. GPUI draws words, pictures and boxes
//! upright only, so a turned one is made into an image as large as the
//! pixels it covers, and kept while it is shown.

use std::{
    cell::RefCell,
    collections::HashMap,
    fmt::Write,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    App, Bounds, Corners, DevicePixels, Pixels, RenderImage, SvgSize, Window, WindowId, point, px,
    size,
};
use image::{Frame, RgbaImage, imageops};
use lucerna_core::{Color, Element, ElementKind, Picture, PictureFit, Shape, ShapeKind};

/// An image not drawn for this long in a window that was drawn since isn't
/// on it anymore.
const REST: Duration = Duration::from_millis(500);
/// Images larger than this many pixels are made only where they are seen.
const LARGE: f32 = 4_000_000.0;
/// How many pictures are kept at the size a turned one last had.
const SCALED: usize = 8;

/// A turned box on its window, in the window's pixels.
#[derive(Clone, Copy)]
struct Area {
    /// The part of the window the image covers.
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    /// The box's middle, from the image's corner.
    middle: (f32, f32),
}

impl Area {
    /// The place of a box of `w` by `h` turned about `middle`, no larger
    /// than needed for what can be seen through `seen` (left, top, right,
    /// bottom).
    fn new(
        middle: (f32, f32),
        (w, h): (f32, f32),
        degrees: f32,
        seen: (f32, f32, f32, f32),
    ) -> Option<Area> {
        // On whole pixels, so that moving it doesn't make a new image.
        let middle = (middle.0.round(), middle.1.round());
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (sin, cos) = (sin.abs(), cos.abs());
        let half_w = ((w * cos + h * sin) / 2.0).ceil() + 1.0;
        let half_h = ((h * cos + w * sin) / 2.0).ceil() + 1.0;
        let (mut left, mut top) = (middle.0 - half_w, middle.1 - half_h);
        let (mut right, mut bottom) = (middle.0 + half_w, middle.1 + half_h);
        if left >= seen.2 || top >= seen.3 || right <= seen.0 || bottom <= seen.1 {
            return None;
        }
        if (right - left) * (bottom - top) > LARGE {
            left = left.max(seen.0.floor());
            top = top.max(seen.1.floor());
            right = right.min(seen.2.ceil());
            bottom = bottom.min(seen.3.ceil());
        }
        Some(Area {
            x: left as i32,
            y: top as i32,
            width: (right - left).max(1.0) as u32,
            height: (bottom - top).max(1.0) as u32,
            middle: (middle.0 - left, middle.1 - top),
        })
    }
}

/// An image that was made, and when each window last drew it.
struct Kept {
    image: Arc<RenderImage>,
    seen: HashMap<WindowId, Instant>,
}

thread_local! {
    static KEPT: RefCell<HashMap<u64, Kept>> = RefCell::default();
    /// Pictures at the size a turned one last had, newest last.
    static SMALLER: RefCell<Vec<(u64, Arc<RgbaImage>)>> = RefCell::default();
}

/// Loads the computer's fonts for turned words ahead of the first ones,
/// which would otherwise hold up the screens for a moment.
pub fn get_ready(cx: &App) {
    let svg = cx.svg_renderer();
    cx.background_executor()
        .spawn(async move {
            let words = drawing(
                1.0,
                "<text font-family=\"Inter\">a</text>",
                8,
                8,
                (0.0, 0.0),
                0.0,
            );
            let _ = svg.render_single_frame(words.as_bytes(), 1.0);
        })
        .detach();
}

/// Draws `element`, which sits at `bounds` before it is turned. `inside`
/// draws words as SVG, and says whether to cut them off at the box's edges.
pub fn paint(
    element: &Element,
    bounds: Bounds<Pixels>,
    slide_h: f32,
    inside: impl FnOnce(&mut Window) -> (String, bool),
    window: &mut Window,
    cx: &mut App,
) {
    let scale = window.scale_factor();
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let middle = bounds.center();
    let seen = window.content_mask().bounds;
    let edge = |p: Pixels| f32::from(p) * scale;
    let Some(area) = Area::new(
        (edge(middle.x), edge(middle.y)),
        (w * scale, h * scale),
        element.turn,
        (
            edge(seen.left()),
            edge(seen.top()),
            edge(seen.right()),
            edge(seen.bottom()),
        ),
    ) else {
        return;
    };
    let image = if let ElementKind::Picture(picture) = &element.kind {
        let inner = w / picture.crop.width.max(0.01);
        let Some((source, frame)) = crate::pictures::now(&picture.path, inner, window, cx) else {
            return;
        };
        let mut key = DefaultHasher::new();
        (source.id.0, frame, element.turn.to_bits()).hash(&mut key);
        let corner = picture.corner_radius * slide_h * scale;
        for part in [
            w * scale,
            h * scale,
            corner,
            picture.opacity,
            picture.crop.x,
            picture.crop.y,
            picture.crop.width,
            picture.crop.height,
            area.middle.0,
            area.middle.1,
        ] {
            part.to_bits().hash(&mut key);
        }
        (picture.fit as u8, area.width, area.height).hash(&mut key);
        keep(key.finish(), window, cx, |_| {
            let pixels = turn_picture(
                picture,
                (source.id.0, frame, &source),
                (w * scale, h * scale),
                corner,
                element.turn,
                &area,
            )?;
            Some(Arc::new(RenderImage::new([Frame::new(pixels)])))
        })
    } else {
        let (drawn, cut) = match &element.kind {
            ElementKind::Shape(shape) => (shape_svg(shape, w, h, slide_h), false),
            _ => inside(window),
        };
        let whole = format!(
            "<g transform=\"translate({} {})\">{drawn}</g>",
            -w / 2.0,
            -h / 2.0
        );
        let svg = drawing(
            scale,
            &whole,
            area.width,
            area.height,
            area.middle,
            element.turn,
        );
        let mut key = DefaultHasher::new();
        svg.hash(&mut key);
        keep(key.finish(), window, cx, |cx| {
            let renderer = cx.svg_renderer();
            let parsed = renderer.parse_svg(svg.as_bytes()).ok()?;
            let exact = SvgSize::ExactSize(size(
                DevicePixels(area.width as i32),
                DevicePixels(area.height as i32),
            ));
            let image = renderer.render_parsed(&parsed, exact).ok()?;
            if !cut {
                return Some(image);
            }
            // SVG's own way to cut takes several times as long, too long
            // for words that move.
            let bytes = image.as_bytes(0)?.to_vec();
            let mut pixels = RgbaImage::from_raw(area.width, area.height, bytes)?;
            cut_off(&mut pixels, (w * scale, h * scale), element.turn, &area);
            Some(Arc::new(RenderImage::new([Frame::new(pixels)])))
        })
    };
    if let Some(image) = image {
        let at = Bounds {
            origin: point(px(area.x as f32 / scale), px(area.y as f32 / scale)),
            size: size(
                px(area.width as f32 / scale),
                px(area.height as f32 / scale),
            ),
        };
        let _ = window.paint_image(at, at, Corners::default(), image, 0, false);
    }
}

/// An SVG file with `inside` turned about `middle`.
fn drawing(
    scale: f32,
    inside: &str,
    width: u32,
    height: u32,
    middle: (f32, f32),
    degrees: f32,
) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\">\
         <g transform=\"translate({} {}) rotate({degrees}) scale({scale})\">{inside}</g></svg>",
        middle.0, middle.1
    )
}

/// The image kept under `key`, or a new one. Lets go of the ones this
/// window doesn't show anymore.
fn keep(
    key: u64,
    window: &mut Window,
    cx: &mut App,
    make: impl FnOnce(&mut App) -> Option<Arc<RenderImage>>,
) -> Option<Arc<RenderImage>> {
    let now = Instant::now();
    let id = window.window_handle().window_id();
    let known = KEPT.with_borrow_mut(|kept| {
        let entry = kept.get_mut(&key)?;
        entry.seen.insert(id, now);
        Some(entry.image.clone())
    });
    if known.is_some() {
        return known;
    }
    let image = make(cx)?;
    let open: Vec<WindowId> = cx.windows().iter().map(|w| w.window_id()).collect();
    let gone = KEPT.with_borrow_mut(|kept| {
        for entry in kept.values_mut() {
            entry.seen.retain(|w, at| {
                (*w != id || now.duration_since(*at) < REST) && (*w == id || open.contains(w))
            });
        }
        let gone: Vec<Kept> = kept
            .extract_if(|_, entry| entry.seen.is_empty())
            .map(|(_, entry)| entry)
            .collect();
        kept.insert(
            key,
            Kept {
                image: image.clone(),
                seen: HashMap::from([(id, now)]),
            },
        );
        gone
    });
    for old in gone {
        cx.drop_image(old.image, Some(window));
    }
    Some(image)
}

/// ` fill="…"` (or `stroke`) with its opacity.
pub fn paint_attribute(name: &str, c: Color) -> String {
    format!(
        " {name}=\"#{:02x}{:02x}{:02x}\" {name}-opacity=\"{:.3}\"",
        c.r,
        c.g,
        c.b,
        f32::from(c.a) / 255.0
    )
}

/// `text` for use between tags and in attributes.
pub fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Not allowed in XML.
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// A shape as [`crate::slide::draw`] shows it upright.
pub fn shape_svg(shape: &Shape, w: f32, h: f32, slide_h: f32) -> String {
    let edge = (shape.border_width * slide_h).max(1.0);
    let mut out = format!("<g opacity=\"{}\">", shape.opacity.clamp(0.0, 1.0));
    match shape.kind {
        ShapeKind::Rectangle | ShapeKind::RoundedRectangle => {
            let corner = if shape.kind == ShapeKind::RoundedRectangle {
                (shape.corner_radius * slide_h).min(w.min(h) / 2.0)
            } else {
                0.0
            };
            if let Some(fill) = shape.fill {
                let _ = write!(
                    out,
                    "<rect width=\"{w}\" height=\"{h}\" rx=\"{corner}\"{}/>",
                    paint_attribute("fill", fill)
                );
            }
            if let Some(border) = shape.border {
                // The edge lies inside the box.
                let _ = write!(
                    out,
                    "<rect x=\"{0}\" y=\"{0}\" width=\"{1}\" height=\"{2}\" rx=\"{3}\" \
                     fill=\"none\" stroke-width=\"{edge}\"{4}/>",
                    edge / 2.0,
                    (w - edge).max(0.1),
                    (h - edge).max(0.1),
                    (corner - edge / 2.0).max(0.0),
                    paint_attribute("stroke", border)
                );
            }
        }
        ShapeKind::Ellipse => {
            let around = format!(
                "cx=\"{0}\" cy=\"{1}\" rx=\"{0}\" ry=\"{1}\"",
                w / 2.0,
                h / 2.0
            );
            if let Some(fill) = shape.fill {
                let _ = write!(out, "<ellipse {around}{}/>", paint_attribute("fill", fill));
            }
            if let Some(border) = shape.border {
                let _ = write!(
                    out,
                    "<ellipse {around} fill=\"none\" stroke-width=\"{edge}\"{}/>",
                    paint_attribute("stroke", border)
                );
            }
        }
        ShapeKind::Slice(from, to) => {
            let points: Vec<String> = lucerna_core::slice_points(from, to, w, h)
                .into_iter()
                .map(|(x, y)| format!("{x},{y}"))
                .collect();
            if let Some(fill) = shape.fill {
                let _ = write!(
                    out,
                    "<polygon points=\"{}\"{}/>",
                    points.join(" "),
                    paint_attribute("fill", fill)
                );
            }
        }
        ShapeKind::Line => {
            let color = shape.border.or(shape.fill).unwrap_or(Color::WHITE);
            let (x, y, across, down) = if w >= h {
                (0.0, (h - edge) / 2.0, w, edge)
            } else {
                ((w - edge) / 2.0, 0.0, edge, h)
            };
            let _ = write!(
                out,
                "<rect x=\"{x}\" y=\"{y}\" width=\"{across}\" height=\"{down}\"{}/>",
                paint_attribute("fill", color)
            );
        }
    }
    out.push_str("</g>");
    out
}

/// The picture at the size it is shown, so that it stays smooth.
fn scaled(id: usize, frame: usize, source: &RenderImage, w: f32, h: f32) -> Option<Arc<RgbaImage>> {
    let whole = source.size(frame);
    let (from_w, from_h) = (whole.width.0 as u32, whole.height.0 as u32);
    let to = (
        (w.round() as u32).clamp(1, from_w.max(1)),
        (h.round() as u32).clamp(1, from_h.max(1)),
    );
    let mut key = DefaultHasher::new();
    (id, frame, to).hash(&mut key);
    let key = key.finish();
    let known = SMALLER.with_borrow(|all| {
        let (_, image) = all.iter().find(|(k, _)| *k == key)?;
        Some(image.clone())
    });
    if known.is_some() {
        return known;
    }
    let pixels = RgbaImage::from_raw(from_w, from_h, source.as_bytes(frame)?.to_vec())?;
    let pixels = Arc::new(if to == (from_w, from_h) {
        pixels
    } else {
        imageops::thumbnail(&pixels, to.0, to.1)
    });
    SMALLER.with_borrow_mut(|all| {
        if all.len() >= SCALED {
            all.remove(0);
        }
        all.push((key, pixels.clone()));
    });
    Some(pixels)
}

/// The part of a picture its box shows, turned. `w` and `h` are the box's.
fn turn_picture(
    picture: &Picture,
    (id, frame, source): (usize, usize, &RenderImage),
    (w, h): (f32, f32),
    corner: f32,
    degrees: f32,
    area: &Area,
) -> Option<RgbaImage> {
    let crop = picture.crop;
    // The whole picture's room, of which the box shows the cropped part.
    let room = (w / crop.width.max(0.01), h / crop.height.max(0.01));
    let whole = source.size(frame);
    let (from_w, from_h) = (whole.width.0.max(1) as f32, whole.height.0.max(1) as f32);
    let by = (room.0 / from_w, room.1 / from_h);
    let (by_x, by_y) = match picture.fit {
        PictureFit::Fill => (by.0.max(by.1), by.0.max(by.1)),
        PictureFit::Fit => (by.0.min(by.1), by.0.min(by.1)),
        PictureFit::Stretch => by,
    };
    let (fit_w, fit_h) = (from_w * by_x, from_h * by_y);
    let left = (room.0 - fit_w) / 2.0 - crop.x * room.0;
    let top = (room.1 - fit_h) / 2.0 - crop.y * room.1;
    let pixels = scaled(id, frame, source, fit_w, fit_h)?;
    let (have_w, have_h) = pixels.dimensions();
    let (to_x, to_y) = (have_w as f32 / fit_w, have_h as f32 / fit_h);
    let corner = corner.min(w.min(h) / 2.0);
    let opacity = picture.opacity.clamp(0.0, 1.0);
    let (sin, cos) = degrees.to_radians().sin_cos();
    let mut out = RgbaImage::new(area.width, area.height);
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        // Back to where this was before the turn, from the box's middle.
        let (dx, dy) = (
            x as f32 + 0.5 - area.middle.0,
            y as f32 + 0.5 - area.middle.1,
        );
        let (bx, by) = (dx * cos + dy * sin, dy * cos - dx * sin);
        // How far inside the (round) edge, which is made soft over a pixel.
        let (ox, oy) = (bx.abs() - (w / 2.0 - corner), by.abs() - (h / 2.0 - corner));
        let past = ox.max(0.0).hypot(oy.max(0.0)) + ox.max(oy).min(0.0) - corner;
        let (px, py) = (bx + w / 2.0 - left, by + h / 2.0 - top);
        let inside = [px, py, fit_w - px, fit_h - py]
            .into_iter()
            .fold(-past, f32::min);
        let cover = (inside + 0.5).clamp(0.0, 1.0) * opacity;
        if cover <= 0.0 {
            continue;
        }
        *pixel = between(&pixels, px * to_x - 0.5, py * to_y - 0.5, cover);
    }
    Some(out)
}

/// Makes what is outside the turned box of `w` by `h` see-through.
fn cut_off(pixels: &mut RgbaImage, (w, h): (f32, f32), degrees: f32, area: &Area) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    for (x, y, pixel) in pixels.enumerate_pixels_mut() {
        if pixel[3] == 0 {
            continue;
        }
        let (dx, dy) = (
            x as f32 + 0.5 - area.middle.0,
            y as f32 + 0.5 - area.middle.1,
        );
        let across = w / 2.0 - (dx * cos + dy * sin).abs();
        let down = h / 2.0 - (dy * cos - dx * sin).abs();
        let cover = (across.min(down) + 0.5).clamp(0.0, 1.0);
        pixel[3] = (f32::from(pixel[3]) * cover).round() as u8;
    }
}

/// The color between the four pixels around a place.
fn between(pixels: &RgbaImage, x: f32, y: f32, cover: f32) -> image::Rgba<u8> {
    let (last_x, last_y) = (pixels.width() as i32 - 1, pixels.height() as i32 - 1);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let mut sum = [0.0_f32; 4];
    for (dx, dy, share) in [
        (0, 0, (1.0 - fx) * (1.0 - fy)),
        (1, 0, fx * (1.0 - fy)),
        (0, 1, (1.0 - fx) * fy),
        (1, 1, fx * fy),
    ] {
        let p = pixels.get_pixel(
            (x0 as i32 + dx).clamp(0, last_x) as u32,
            (y0 as i32 + dy).clamp(0, last_y) as u32,
        );
        // See-through pixels must not lend their color.
        let alpha = share * f32::from(p[3]);
        for (total, part) in sum.iter_mut().zip(&p.0[..3]) {
            *total += f32::from(*part) * alpha;
        }
        sum[3] += alpha;
    }
    if sum[3] <= 0.0 {
        return image::Rgba([0; 4]);
    }
    let color = |n: usize| (sum[n] / sum[3]).round() as u8;
    image::Rgba([color(0), color(1), color(2), (sum[3] * cover).round() as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quarter_turn_swaps_the_sides() {
        let seen = (0.0, 0.0, 1000.0, 1000.0);
        let area = Area::new((500.0, 500.0), (200.0, 100.0), 90.0, seen).unwrap();
        assert!((area.width as i32 - 102).abs() <= 2 && (area.height as i32 - 202).abs() <= 2);
        assert!(Area::new((-500.0, 0.0), (200.0, 100.0), 45.0, seen).is_none());
    }

    #[test]
    fn a_picture_turns_clockwise() {
        // Red on the left, blue on the right.
        let mut pixels = RgbaImage::new(40, 20);
        for (x, _, p) in pixels.enumerate_pixels_mut() {
            *p = image::Rgba(if x < 20 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            });
        }
        let source = RenderImage::new([Frame::new(pixels)]);
        let mut picture = Picture::new("a.png");
        picture.fit = PictureFit::Stretch;
        let area = Area::new((50.0, 50.0), (40.0, 20.0), 90.0, (0.0, 0.0, 100.0, 100.0)).unwrap();
        let out = turn_picture(
            &picture,
            (source.id.0, 0, &source),
            (40.0, 20.0),
            0.0,
            90.0,
            &area,
        )
        .unwrap();
        let middle = area.middle.0 as u32;
        // The left end is up now.
        assert_eq!(out.get_pixel(middle, 5).0, [255, 0, 0, 255]);
        assert_eq!(out.get_pixel(middle, area.height - 6).0, [0, 0, 255, 255]);
    }

    #[test]
    fn what_is_outside_the_box_is_cut_off() {
        let area = Area::new((50.0, 50.0), (40.0, 20.0), 90.0, (0.0, 0.0, 100.0, 100.0)).unwrap();
        let mut pixels = RgbaImage::from_pixel(area.width, area.height, image::Rgba([255; 4]));
        cut_off(&mut pixels, (40.0, 20.0), 90.0, &area);
        let (x, y) = (area.middle.0 as u32, area.middle.1 as u32);
        assert_eq!(pixels.get_pixel(x, y)[3], 255);
        assert_eq!(pixels.get_pixel(x, 0)[3], 0);
        assert_eq!(pixels.get_pixel(0, y)[3], 0);
    }

    #[test]
    fn words_cannot_break_out_of_the_drawing() {
        assert_eq!(escaped("<a> & \"b\"\u{1}"), "&lt;a&gt; &amp; &quot;b&quot;");
    }
}
