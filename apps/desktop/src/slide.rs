//! Draws a slide description from core. The same code draws the audience
//! output, the stage display and the operator's thumbnails, so what the
//! operator sees is what the audience gets.

use std::{
    cell::RefCell,
    collections::HashMap,
    fmt::Write,
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    sync::Arc,
    time::Instant,
};

use gpui::{
    App, Bounds, Div, FontStyle, FontWeight, Hsla, ImageSource, ObjectFit, PathBuilder, Pixels,
    RenderImage, Size, TextAlign, TextRun, UnderlineStyle, Window, div, img, linear_color_stop,
    linear_gradient, point, prelude::*, px, size,
};
use lucerna_core::{
    BoxContent, ClockFormat, Color, Element, ElementKind, EntranceKind, Fill, HAlign, ListKind,
    Picture, PictureFilter, PictureFit, Run, SOFT_BREAK, Scroll, Shape, ShapeKind, TextBox,
    TextStyle, VAlign,
};

use crate::theme;

/// Slides are designed on a 16:9 canvas.
pub const ASPECT: f32 = 16.0 / 9.0;

/// The largest 16:9 size that fits inside `area`.
pub fn fit(area: Size<Pixels>) -> Size<Pixels> {
    let width = f32::from(area.width).max(1.0);
    let height = f32::from(area.height).max(1.0);
    if width / height > ASPECT {
        size(px(height * ASPECT), px(height))
    } else {
        size(px(width), px(width / ASPECT))
    }
}

/// What fills a slide behind its elements.
#[derive(Clone)]
pub struct Backdrop {
    /// The picture itself.
    pub picture: BackdropPicture,
    /// How it fills the slide.
    pub fit: PictureFit,
    /// How much darker it shows, in percent.
    pub dim: u8,
}

/// Where a backdrop's picture comes from.
#[derive(Clone)]
pub enum BackdropPicture {
    /// A frame of a video or web page.
    Video(Arc<gpui::SurfaceFrame>),
    /// A picture in memory, such as a still from a video.
    Still(Arc<RenderImage>),
    /// A still image file.
    Image(std::path::PathBuf, PictureFilter),
}

/// A slide of the given size: its fill (black when none), then its
/// elements.
pub fn canvas(elements: &[Element], fill: Option<Fill>, canvas: Size<Pixels>) -> Div {
    canvas_with_video(elements, fill, None, canvas)
}

/// A slide of the given size: its fill, a video frame or picture filling
/// the slide, then its elements.
pub fn canvas_with_video(
    elements: &[Element],
    fill: Option<Fill>,
    backdrop: Option<Backdrop>,
    canvas: Size<Pixels>,
) -> Div {
    let width = f32::from(canvas.width);
    let height = f32::from(canvas.height);
    let base = div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .overflow_hidden();
    let fill = fill.map(|fill| match fill {
        Fill::Color(c) => Fill::Color(crate::matte::inked(c)),
        Fill::Gradient { from, to, angle } => Fill::Gradient {
            from: crate::matte::inked(from),
            to: crate::matte::inked(to),
            angle,
        },
    });
    let base = match fill {
        None => base.bg(crate::matte::ground()),
        Some(Fill::Color(c)) => base.bg(hsla(c)),
        Some(Fill::Gradient { from, to, angle }) => base.bg(linear_gradient(
            angle,
            linear_color_stop(hsla(from), 0.0),
            linear_color_stop(hsla(to), 1.0),
        )),
    };
    base.children(backdrop.map(|backdrop| {
        let picture = |source: ImageSource| {
            img(source)
                .absolute()
                .w(px(width))
                .h(px(height))
                .object_fit(object_fit(backdrop.fit))
                .into_any_element()
        };
        // A video hides all that is behind it.
        let solid = |w: gpui::DevicePixels, h: gpui::DevicePixels| {
            let (mut seen_w, mut seen_h) = (width, height);
            if backdrop.fit == PictureFit::Fit {
                let by =
                    (width / i32::from(w).max(1) as f32).min(height / i32::from(h).max(1) as f32);
                seen_w = i32::from(w) as f32 * by;
                seen_h = i32::from(h) as f32 * by;
            }
            div()
                .absolute()
                .left(px((width - seen_w) / 2.0))
                .top(px((height - seen_h) / 2.0))
                .w(px(seen_w))
                .h(px(seen_h))
                .bg(gpui::white())
                .into_any_element()
        };
        let matte = crate::matte::on();
        let picture = match backdrop.picture {
            BackdropPicture::Video(frame) if matte => {
                solid(frame.size().width, frame.size().height)
            }
            BackdropPicture::Still(still) if matte => {
                let size = still.size(0);
                solid(size.width, size.height)
            }
            BackdropPicture::Video(frame) => gpui::surface(frame)
                .absolute()
                .w(px(width))
                .h(px(height))
                .object_fit(object_fit(backdrop.fit))
                .into_any_element(),
            BackdropPicture::Still(still) => picture(ImageSource::Render(still)),
            BackdropPicture::Image(path, filter) => picture(crate::pictures::source(
                &path.to_string_lossy(),
                width,
                filter,
            )),
        };
        let shade = f32::from(backdrop.dim) / 100.0;
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(picture)
            .children((backdrop.dim > 0 && !matte).then(|| {
                div()
                    .absolute()
                    .size_full()
                    .bg(gpui::hsla(0.0, 0.0, 0.0, shade))
            }))
    }))
    .children(
        elements
            .iter()
            .filter(|e| !e.hidden)
            .map(|element| draw(element, width, height)),
    )
}

fn object_fit(fit: PictureFit) -> ObjectFit {
    match fit {
        PictureFit::Fill => ObjectFit::Cover,
        PictureFit::Fit => ObjectFit::Contain,
        PictureFit::Stretch => ObjectFit::Fill,
    }
}

/// A core color for GPUI.
pub fn hsla(c: Color) -> Hsla {
    gpui::Rgba {
        r: f32::from(c.r) / 255.0,
        g: f32::from(c.g) / 255.0,
        b: f32::from(c.b) / 255.0,
        a: f32::from(c.a) / 255.0,
    }
    .into()
}

/// One element on a slide of this size.
pub fn draw(element: &Element, width: f32, height: f32) -> Div {
    draw_as(element, width, height, false)
}

/// One element on a screen that is being shown: words that scroll do.
pub fn draw_moving(element: &Element, width: f32, height: f32) -> Div {
    draw_as(element, width, height, true)
}

/// Whether it moves by itself while it is shown.
pub fn moves(element: &Element) -> bool {
    match &element.kind {
        ElementKind::Text(text) => text.style.scroll.is_some(),
        ElementKind::Effect(effect) => effect.speed > 0.0,
        _ => false,
    }
}

/// The time of day now, or the date.
pub fn clock(format: ClockFormat) -> String {
    let now = jiff::Zoned::now();
    now.strftime(format.pattern()).to_string()
}

fn draw_as(element: &Element, width: f32, height: f32, moving: bool) -> Div {
    let told;
    let element = match element.source {
        Some(BoxContent::Clock(format)) => {
            let mut now = element.clone();
            if let Some(text) = now.text_box_mut() {
                text.set_text(&clock(format));
            }
            told = now;
            &told
        }
        _ => element,
    };
    if let ElementKind::Data(data) = &element.kind {
        let rows = crate::sheets::rows(data);
        let parts = data.parts(&rows, element.bounds, element.turn, width / height);
        let parts = parts.iter().map(|p| draw_as(p, width, height, moving));
        return div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .children(parts);
    }
    let white;
    let element = if crate::matte::on() {
        white = crate::matte::whitened(element);
        &white
    } else {
        element
    };
    let b = element.bounds;
    let frame = div()
        .absolute()
        .left(px(b.x * width))
        .top(px(b.y * height))
        .w(px(b.width * width))
        .h(px(b.height * height));
    // Behind the words, also while there are none yet.
    let panel = element.text_box().and_then(|text| text.style.panel());
    if let ElementKind::Effect(effect) = element.kind {
        return crate::visual_effects::draw(frame, effect, height, moving);
    }
    if element.turn != 0.0 {
        let element = element.clone();
        return frame.child(
            gpui::canvas(
                |_, _, _| {},
                move |bounds, (), window, cx| {
                    let words = |window: &mut Window| match &element.kind {
                        ElementKind::Text(text) => {
                            let (words, cut) = words_svg(text, bounds.size, height, moving, window);
                            let behind = panel.as_ref().map(|panel| {
                                let (w, h) = (bounds.size.width, bounds.size.height);
                                crate::turned::shape_svg(panel, w.into(), h.into(), height)
                            });
                            (behind.unwrap_or_default() + &words, cut)
                        }
                        _ => (String::new(), false),
                    };
                    crate::turned::paint(&element, bounds, height, words, window, cx);
                },
            )
            .size_full(),
        );
    }
    match &element.kind {
        ElementKind::Text(text) => {
            let text = text.clone();
            let behind = panel.map(|panel| {
                let (w, h) = (b.width * width, b.height * height);
                draw_shape(div().absolute().size_full(), &panel, w, h, height)
            });
            frame.children(behind).child(
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| match text.style.scroll {
                        Some(scroll) if moving => {
                            paint_scrolling(&text, scroll, bounds, height, window, cx)
                        }
                        _ => paint_text(&text, bounds, height, window, cx),
                    },
                )
                .size_full(),
            )
        }
        ElementKind::Picture(picture) => {
            draw_picture(frame, picture, b.width * width, b.height * height, height)
        }
        ElementKind::Shape(shape) => {
            draw_shape(frame, shape, b.width * width, b.height * height, height)
        }
        // Drawn above, part by part.
        ElementKind::Data(_) | ElementKind::Effect(_) => frame,
    }
}

/// An element while its slide comes in: `elapsed` milliseconds after the
/// slide was shown, on an output whose own fade has come as far as `fade`
/// (0 to 1).
pub fn draw_coming_in(element: &Element, width: f32, height: f32, elapsed: u32, fade: f32) -> Div {
    let Some(entrance) = element.entrance else {
        return faded(fade).child(draw(element, width, height));
    };
    let p = entrance.progress(elapsed);
    if p >= 1.0 {
        return draw(element, width, height);
    }
    let away = 1.0 - p;
    let mut moved = element.clone();
    let reach = element.bounds.turned(element.turn, width / height);
    let b = &mut moved.bounds;
    let mut seen = p;
    match entrance.kind {
        EntranceKind::Fade => {}
        EntranceKind::Rise => b.y += 0.08 * away,
        EntranceKind::Drop => b.y -= 0.08 * away,
        EntranceKind::FromLeft => {
            b.x -= (reach.x + reach.width) * away;
            seen = 1.0;
        }
        EntranceKind::FromRight => {
            b.x += (1.0 - reach.x) * away;
            seen = 1.0;
        }
        EntranceKind::Wipe => {
            let at = b.turned(element.turn, width / height);
            (b.x, b.y) = (b.x - at.x, b.y - at.y);
            return div()
                .absolute()
                .left(px(at.x * width))
                .top(px(at.y * height))
                .w(px(at.width * width * p))
                .h(px(at.height * height))
                .overflow_hidden()
                .child(draw(&moved, width, height));
        }
    }
    faded(if elapsed < entrance.delay_ms {
        0.0
    } else {
        seen
    })
    .child(draw(&moved, width, height))
}

/// Something over the whole slide, see-through by `opacity`.
pub fn faded(opacity: f32) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .opacity(opacity.clamp(0.0, 1.0))
}

fn draw_picture(frame: Div, picture: &Picture, w: f32, h: f32, slide_h: f32) -> Div {
    let crop = picture.crop;
    let crop_w = crop.width.max(0.01);
    let crop_h = crop.height.max(0.01);
    // The whole picture is laid out larger than the box, so that only the
    // cropped part shows through it.
    let inner_w = w / crop_w;
    let inner_h = h / crop_h;
    frame
        .overflow_hidden()
        .rounded(px(picture.corner_radius * slide_h))
        .opacity(picture.opacity.clamp(0.0, 1.0))
        .child(
            img(crate::pictures::source(
                &picture.path,
                inner_w,
                PictureFilter::default(),
            ))
            .absolute()
            .left(px(-crop.x * inner_w))
            .top(px(-crop.y * inner_h))
            .w(px(inner_w))
            .h(px(inner_h))
            .object_fit(object_fit(picture.fit)),
        )
}

fn draw_shape(frame: Div, shape: &Shape, w: f32, h: f32, slide_h: f32) -> Div {
    let frame = frame.opacity(shape.opacity.clamp(0.0, 1.0));
    let edge = (shape.border_width * slide_h).max(1.0);
    match shape.kind {
        ShapeKind::Rectangle | ShapeKind::RoundedRectangle => {
            let mut out = frame;
            if shape.kind == ShapeKind::RoundedRectangle {
                out = out.rounded(px(shape.corner_radius * slide_h));
            }
            if let Some(fill) = shape.fill {
                out = out.bg(hsla(fill));
            }
            if let Some(border) = shape.border {
                out = out.border(px(edge)).border_color(hsla(border));
            }
            out
        }
        ShapeKind::Line => {
            let color = shape.border.or(shape.fill).unwrap_or(Color::WHITE);
            let line = div().absolute().bg(hsla(color));
            // Along the box's longer side, through its middle.
            let line = if w >= h {
                line.left_0().w(px(w)).top(px((h - edge) / 2.0)).h(px(edge))
            } else {
                line.top_0().h(px(h)).left(px((w - edge) / 2.0)).w(px(edge))
            };
            frame.child(line)
        }
        ShapeKind::Ellipse | ShapeKind::Slice(..) => {
            let kind = shape.kind;
            let fill = shape.fill;
            let border = shape.border;
            frame.child(
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, (), window: &mut Window, _: &mut App| {
                        let points = match kind {
                            ShapeKind::Slice(from, to) => {
                                let (w, h) = (bounds.size.width, bounds.size.height);
                                lucerna_core::slice_points(from, to, w.into(), h.into())
                                    .into_iter()
                                    .map(|(x, y)| bounds.origin + point(px(x), px(y)))
                                    .collect()
                            }
                            _ => ellipse_points(bounds),
                        };
                        if let Some(fill) = fill {
                            let mut path = PathBuilder::fill();
                            path.add_polygon(&points, true);
                            if let Ok(path) = path.build() {
                                window.paint_path(path, hsla(fill));
                            }
                        }
                        if let Some(border) = border {
                            let mut path = PathBuilder::stroke(px(edge));
                            path.add_polygon(&points, true);
                            if let Ok(path) = path.build() {
                                window.paint_path(path, hsla(border));
                            }
                        }
                    },
                )
                .size_full(),
            )
        }
    }
}

fn ellipse_points(bounds: Bounds<Pixels>) -> Vec<gpui::Point<Pixels>> {
    let center = bounds.center();
    let rx = f32::from(bounds.size.width) / 2.0;
    let ry = f32::from(bounds.size.height) / 2.0;
    (0..96)
        .map(|i| {
            let t = i as f32 / 96.0 * std::f32::consts::TAU;
            point(center.x + px(rx * t.cos()), center.y + px(ry * t.sin()))
        })
        .collect()
}

/// One line of a text box, ready to shape.
struct LineRuns {
    text: String,
    runs: Vec<TextRun>,
    /// Each run's size, as a share of the slide's height.
    sizes: Vec<f32>,
    /// The size of an empty line.
    size: f32,
    /// How many bytes of `text` are its bullet or number.
    marker: usize,
    /// How many levels under the first it is in a list. That many tabs at
    /// its start aren't in `text`.
    level: usize,
}

/// A line of a text box shaped at the box's width.
struct ShapedRows {
    /// The height of all its rows.
    height: f32,
    rows: Rows,
}

impl ShapedRows {
    /// How wide its widest row is.
    fn width(&self) -> f32 {
        match &self.rows {
            Rows::Even(_, lines) => lines
                .iter()
                .map(|l| f32::from(l.width()))
                .fold(0.0, f32::max),
            Rows::Mixed(rows) => rows.iter().map(|r| r.width).fold(0.0, f32::max),
        }
    }
}

enum Rows {
    /// Words of one size, wrapped by GPUI.
    Even(Pixels, Vec<gpui::WrappedLine>),
    /// Words of several sizes, wrapped here: GPUI shapes a line in one
    /// size only.
    Mixed(Vec<MixedRow>),
}

struct MixedRow {
    height: f32,
    /// Its width without the spaces at its end.
    width: f32,
    /// Each piece and how far from the row's left edge it starts.
    pieces: Vec<(f32, gpui::ShapedLine)>,
    /// Where each piece starts in the line's words.
    offsets: Vec<usize>,
    /// Places for the cursor without a piece: before tabs and row ends.
    marks: Vec<(usize, f32)>,
}

impl MixedRow {
    fn new() -> Self {
        MixedRow {
            height: 0.0,
            width: 0.0,
            pieces: Vec::new(),
            offsets: Vec::new(),
            marks: Vec::new(),
        }
    }
}

/// The smallest a box's words shrink to fit: a fifth of their size.
const SMALLEST_SHRINK: f32 = 0.2;

/// A text box's lines, shaped and placed in the box.
struct Laid {
    lines: Vec<LineRuns>,
    shaped: Vec<ShapedRows>,
    /// How much the words shrank to fit.
    scale: f32,
    /// The room kept free at the box's edges.
    pad: f32,
    width: f32,
    room: f32,
    /// Where the first row starts, from the box's top.
    top: f32,
}

/// Lays out a text box: rows are as tall as their largest words, wrap at
/// the box's width, and shrink together when they don't fit and the box
/// asks for that.
fn lay_out(text: &TextBox, box_size: Size<Pixels>, slide_h: f32, window: &mut Window) -> Laid {
    let style = &text.style;
    let pad = slide_h * style.padding;
    let width = (f32::from(box_size.width) - pad * 2.0).max(1.0);
    let room = (f32::from(box_size.height) - pad * 2.0).max(1.0);
    let lines = line_runs(text, None);
    let mut scale = 1.0;
    let mut shaped = shape_lines(&lines, scale, slide_h, width, style, window);
    if style.shrink_to_fit && style.scroll.is_none() {
        for _ in 0..6 {
            let used: f32 = shaped.iter().map(|line| line.height).sum();
            if used <= room || scale <= SMALLEST_SHRINK {
                break;
            }
            scale = (scale * (room / used) * 0.98).max(SMALLEST_SHRINK);
            shaped = shape_lines(&lines, scale, slide_h, width, style, window);
        }
    }
    let used: f32 = shaped.iter().map(|line| line.height).sum();
    let top = pad
        + match style.valign {
            VAlign::Top => 0.0,
            VAlign::Middle => (room - used) / 2.0,
            VAlign::Bottom => room - used,
        };
    Laid {
        lines,
        shaped,
        scale,
        pad,
        width,
        room,
        top,
    }
}

/// How wide and high the words of a text box are, in shares of the slide:
/// in a box `width` wide, or each line in one row.
pub(crate) fn words_size(text: &TextBox, width: Option<f32>, window: &mut Window) -> (f32, f32) {
    const HIGH: f32 = 1080.0;
    const WIDE: f32 = HIGH * ASPECT;
    let lines = line_runs(text, None);
    let room = width.map_or(WIDE * 100.0, |w| (w * WIDE).max(1.0));
    let shaped = shape_lines(&lines, 1.0, HIGH, room, &text.style, window);
    let wide = shaped.iter().map(ShapedRows::width).fold(0.0, f32::max);
    let high: f32 = shaped.iter().map(|line| line.height).sum();
    // A little more, so that the last letter of a row never wraps.
    ((wide + 3.0) / WIDE, high / HIGH)
}

/// Where the cursor can stand in one row of a text box, from the box's top
/// left corner.
pub struct CaretRow {
    /// The row's top.
    pub top: f32,
    /// Its height.
    pub height: f32,
    /// Places between letters: the byte in the box's words and how far
    /// from the left.
    pub stops: Vec<(usize, f32)>,
}

/// A list as it looks while its words are typed: the empty line with the
/// cursor (at byte `at`) has its bullet already. Outputs show none before
/// there are words. `None` when nothing is different.
pub fn with_marker(text: &TextBox, at: usize) -> Option<TextBox> {
    let words = text.text();
    let at = at.min(words.len());
    if text.style.list == ListKind::None || !words.is_char_boundary(at) {
        return None;
    }
    let start = words[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = words[at..].find('\n').map_or(words.len(), |i| at + i);
    let empty = words[start..end].bytes().all(|b| b == b'\t');
    empty.then(|| {
        let mut out = text.clone();
        // A space is enough to make it a line with words.
        out.set_text(&format!("{} {}", &words[..end], &words[end..]));
        out
    })
}

/// The rows of a text box while its words are typed, with the cursor at
/// `at`.
pub fn typing_rows(
    text: &TextBox,
    at: usize,
    box_size: Size<Pixels>,
    slide_h: f32,
    window: &mut Window,
) -> Vec<CaretRow> {
    let Some(shown) = with_marker(text, at) else {
        return caret_rows(text, box_size, slide_h, window);
    };
    let end = text.text()[at..]
        .find('\n')
        .map_or(text.text().len(), |i| at + i);
    let mut rows = caret_rows(&shown, box_size, slide_h, window);
    for row in &mut rows {
        // The space isn't among the words.
        row.stops.retain(|(i, _)| *i != end + 1);
        for (i, _) in &mut row.stops {
            *i -= usize::from(*i > end);
        }
    }
    rows
}

/// The rows of a text box as [`draw`] shows them, for typing in place.
fn caret_rows(
    text: &TextBox,
    box_size: Size<Pixels>,
    slide_h: f32,
    window: &mut Window,
) -> Vec<CaretRow> {
    let laid = lay_out(text, box_size, slide_h, window);
    let share = match text.style.align {
        HAlign::Left => 0.0,
        HAlign::Center => 0.5,
        HAlign::Right => 1.0,
    };
    let left = |row_width: f32| laid.pad + (laid.width - row_width) * share;
    let mut out = Vec::new();
    let mut top = laid.top;
    // Where the line starts in the box's words.
    let mut start = 0;
    for (line, shaped) in laid.lines.iter().zip(&laid.shaped) {
        let len = line.level + line.text.len() - line.marker;
        let stop = |i: usize| (i >= line.marker).then(|| start + line.level + i - line.marker);
        let letters = || {
            line.text
                .char_indices()
                .map(|(i, _)| i)
                .chain([line.text.len()])
        };
        match &shaped.rows {
            Rows::Even(height, wrapped) => {
                let height = f32::from(*height);
                let Some(words) = wrapped.first() else {
                    out.push(CaretRow {
                        top,
                        height,
                        stops: vec![(start, left(0.0))],
                    });
                    top += shaped.height;
                    start += len + 1;
                    continue;
                };
                let x = |i: usize| f32::from(words.unwrapped_layout.x_for_index(i));
                let breaks = row_ends(words, line.text.len());
                let mut from = 0;
                for (n, to) in breaks.iter().copied().enumerate() {
                    let last = n + 1 == breaks.len();
                    let edge = left(x(to) - x(from));
                    out.push(CaretRow {
                        top: top + n as f32 * height,
                        height,
                        stops: letters()
                            .filter(|i| *i >= from && (*i < to || (last && *i == to)))
                            .filter_map(|i| Some((stop(i)?, edge + x(i) - x(from))))
                            .collect(),
                    });
                    from = to;
                }
            }
            Rows::Mixed(rows) => {
                let mut row_top = top;
                for (n, row) in rows.iter().enumerate() {
                    let edge = left(row.width);
                    let mut stops: Vec<(usize, f32)> = row
                        .marks
                        .iter()
                        .filter_map(|(i, x)| Some((stop(*i)?, edge + x)))
                        .collect();
                    if n == 0 {
                        // Before the tabs of its level is the same place.
                        let first = stops
                            .iter()
                            .find(|s| s.0 == start + line.level)
                            .map(|s| s.1);
                        let first = first.or_else(|| {
                            let k = row.offsets.iter().position(|o| *o == line.marker)?;
                            Some(edge + row.pieces[k].0)
                        });
                        stops.extend((0..line.level).filter_map(|i| Some((start + i, first?))));
                    }
                    for (k, (at, piece)) in row.pieces.iter().enumerate() {
                        let from = row.offsets[k];
                        for i in letters().filter(|i| (from..from + piece.len()).contains(i)) {
                            if let Some(offset) = stop(i) {
                                stops.push((
                                    offset,
                                    edge + at + f32::from(piece.x_for_index(i - from)),
                                ));
                            }
                        }
                    }
                    stops.sort_by_key(|s| s.0);
                    out.push(CaretRow {
                        top: row_top,
                        height: row.height,
                        stops,
                    });
                    row_top += row.height;
                }
            }
        }
        top += shaped.height;
        start += len + 1;
    }
    out.retain(|row| !row.stops.is_empty());
    out
}

/// Where the columns of `text` start in a box of this size, as shares of the
/// width its words have.
pub fn columns(
    text: &TextBox,
    box_size: Size<Pixels>,
    slide_h: f32,
    window: &mut Window,
) -> Vec<f32> {
    let laid = lay_out(text, box_size, slide_h, window);
    let unit = laid.scale * slide_h;
    let flow = flow_of(&laid.lines, unit, laid.width, &text.style, window);
    let shares = flow.columns.iter().map(|c| c / laid.width);
    shares.map(|c| c.clamp(0.0, 1.0)).collect()
}

/// How often the words are drawn around themselves for their outline.
const OUTLINE_STEPS: usize = 16;

/// Draws a text box.
fn paint_text(
    text: &TextBox,
    bounds: Bounds<Pixels>,
    slide_h: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let style = &text.style;
    let Laid {
        shaped,
        scale,
        pad,
        width,
        room,
        top,
        ..
    } = lay_out(text, bounds.size, slide_h, window);
    let top = f32::from(bounds.origin.y) + top;
    let align = match style.align {
        HAlign::Left => TextAlign::Left,
        HAlign::Center => TextAlign::Center,
        HAlign::Right => TextAlign::Right,
    };
    let left = bounds.origin.x + px(pad);
    let area = |y: f32| Bounds {
        origin: point(left, px(y)),
        size: size(px(width), px(room)),
    };
    if let Some(shade) = style.shadow {
        let dark = line_runs(text, Some(shade));
        let shadow = shape_lines(&dark, scale, slide_h, width, style, window);
        let offset = style.size * slide_h * scale * style.shadow_distance;
        paint_rows(
            &shadow,
            point(left + px(offset), px(top + offset)),
            area(top + offset).size,
            align,
            window,
            cx,
        );
    }
    if let Some(color) = style.outline {
        // GPUI can't draw a letter's edge, so the words are drawn all
        // around where they go.
        let edge = line_runs(text, Some(color));
        let edge = shape_lines(&edge, scale, slide_h, width, style, window);
        let away = style.outline_width * style.size * slide_h * scale;
        for step in 0..OUTLINE_STEPS {
            let (y, x) = (step as f32 * std::f32::consts::TAU / OUTLINE_STEPS as f32).sin_cos();
            paint_rows(
                &edge,
                point(left + px(x * away), px(top + y * away)),
                area(top).size,
                align,
                window,
                cx,
            );
        }
    }
    paint_rows(
        &shaped,
        point(left, px(top)),
        area(top).size,
        align,
        window,
        cx,
    );
}

thread_local! {
    /// Since when words have been scrolling, and when they were last
    /// drawn, so every screen shows them in the same place.
    static SCROLLING: RefCell<HashMap<u64, (Instant, Instant)>> = RefCell::default();
}

/// How far words of this kind have come, in seconds. They start over when
/// they were away.
fn scrolling_for(text: &TextBox, now: Instant) -> f32 {
    let mut key = DefaultHasher::new();
    text.text().hash(&mut key);
    SCROLLING.with_borrow_mut(|all| {
        all.retain(|_, (_, seen)| now.duration_since(*seen).as_secs() < 1);
        let (since, seen) = all.entry(key.finish()).or_insert((now, now));
        *seen = now;
        now.duration_since(*since).as_secs_f32()
    })
}

/// Draws a text box whose words run through it: to the left in one line,
/// or up as credits do. They start over when they are through.
fn paint_scrolling(
    text: &TextBox,
    scroll: Scroll,
    bounds: Bounds<Pixels>,
    slide_h: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let (text, at, room) = scrolled(text, scroll, bounds.size, slide_h, window);
    let area = Bounds {
        origin: bounds.origin + at,
        size: room,
    };
    window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
        paint_text(&text, area, slide_h, window, cx)
    });
}

/// Where scrolling words are now: how they are laid out, how far from the
/// box's corner, and in how much room.
fn scrolled(
    text: &TextBox,
    scroll: Scroll,
    box_size: Size<Pixels>,
    slide_h: f32,
    window: &mut Window,
) -> (TextBox, gpui::Point<Pixels>, Size<Pixels>) {
    /// Wide enough that a line never wraps.
    const ONE_LINE: f32 = 1e6;
    let mut text = text.clone();
    let gone = scrolling_for(&text, Instant::now()) * scroll.speed * slide_h;
    let (w, h) = (f32::from(box_size.width), f32::from(box_size.height));
    let mut room = box_size;
    if scroll.up {
        text.style.valign = VAlign::Top;
    } else {
        text.style.align = HAlign::Left;
        for run in &mut text.runs {
            run.text = run.text.replace('\n', "   \u{00b7}   ");
            run.text = run.text.replace(['\t', SOFT_BREAK], "   ");
        }
        room.width = px(ONE_LINE);
    }
    let laid = lay_out(&text, room, slide_h, window);
    let place = |length: f32, through: f32| length - gone % (length + through).max(1.0);
    let at = if scroll.up {
        let height: f32 = laid.shaped.iter().map(|l| l.height).sum();
        point(px(0.0), px(place(h, height + laid.pad * 2.0)))
    } else {
        let width = laid
            .shaped
            .iter()
            .map(ShapedRows::width)
            .fold(0.0, f32::max);
        point(px(place(w, width + laid.pad * 2.0)), px(0.0))
    };
    (text, at, room)
}

/// A text box as SVG, for turned ones: every word exactly where
/// [`paint_text`] puts it, and whether they run past the box's edges.
fn words_svg(
    text: &TextBox,
    box_size: Size<Pixels>,
    slide_h: f32,
    moving: bool,
    window: &mut Window,
) -> (String, bool) {
    let (w, h) = (f32::from(box_size.width), f32::from(box_size.height));
    let scroll = text.style.scroll.filter(|_| moving);
    let (text, at, room) = match scroll {
        Some(scroll) => scrolled(text, scroll, box_size, slide_h, window),
        None => (text.clone(), point(px(0.0), px(0.0)), box_size),
    };
    let laid = lay_out(&text, room, slide_h, window);
    let (from_x, from_y) = (f32::from(at.x), f32::from(at.y));
    let mut words = String::new();
    if let Some(shade) = text.style.shadow {
        let by = text.style.size * slide_h * laid.scale * text.style.shadow_distance;
        let shift = (from_x + by, from_y + by);
        rows_svg(
            &laid,
            text.style.align,
            shift,
            (w, h),
            Some((shade, 0.0)),
            &mut words,
        );
    }
    if let Some(color) = text.style.outline {
        let away = text.style.outline_width * text.style.size * slide_h * laid.scale;
        rows_svg(
            &laid,
            text.style.align,
            (from_x, from_y),
            (w, h),
            Some((color, away)),
            &mut words,
        );
    }
    rows_svg(
        &laid,
        text.style.align,
        (from_x, from_y),
        (w, h),
        None,
        &mut words,
    );
    (words, scroll.is_some())
}

/// Writes the words of `laid`, moved by `shift`, that can be seen in a box
/// of `room`. `shade` replaces every color, and draws them larger by so
/// much all around.
fn rows_svg(
    laid: &Laid,
    align: HAlign,
    shift: (f32, f32),
    room: (f32, f32),
    shade: Option<(Color, f32)>,
    out: &mut String,
) {
    let share = match align {
        HAlign::Left => 0.0,
        HAlign::Center => 0.5,
        HAlign::Right => 1.0,
    };
    let left = |row_width: f32| shift.0 + laid.pad + (laid.width - row_width) * share;
    // Without its spaces: SVG would drop them, and the place is known.
    let mut write = |line: &LineRuns,
                     range: Range<usize>,
                     run: usize,
                     (x, end): (f32, f32),
                     base: f32,
                     drop: f32,
                     font_size: f32| {
        let away = font_size * 2.0;
        if end < -away || x > room.0 + away || base < -away || base > room.1 + away {
            return;
        }
        let word = line.text[range].trim();
        let run = &line.runs[run];
        let color = shade.map_or_else(|| core_color(run.color), |(color, _)| color);
        let mut fill = crate::turned::paint_attribute("fill", color);
        if let Some((color, wider)) = shade.filter(|(_, wider)| *wider > 0.0) {
            let edge = crate::turned::paint_attribute("stroke", color);
            let _ = write!(
                fill,
                "{edge} stroke-width=\"{:.2}\" stroke-linejoin=\"round\"",
                wider * 2.0
            );
        }
        if !word.is_empty() {
            let _ = write!(
                out,
                "<text x=\"{x:.2}\" y=\"{base:.2}\" font-size=\"{font_size:.3}\" \
                 font-family=\"&apos;{}&apos;\" font-weight=\"{}\" font-style=\"{}\"{fill}>{}</text>",
                crate::turned::escaped(&run.font.family),
                run.font.weight.0,
                if run.font.style == FontStyle::Italic {
                    "italic"
                } else {
                    "normal"
                },
                crate::turned::escaped(word),
            );
        }
        if let Some(under) = &run.underline {
            let _ = write!(
                out,
                "<rect x=\"{x:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{}\"{fill}/>",
                base + drop * 0.618,
                end - x,
                f32::from(under.thickness),
            );
        }
    };
    let mut top = shift.1 + laid.top;
    for (line, shaped) in laid.lines.iter().zip(&laid.shaped) {
        match &shaped.rows {
            Rows::Even(height, wrapped) => {
                let Some(words_line) = wrapped.first() else {
                    top += shaped.height;
                    continue;
                };
                let layout = &words_line.unwrapped_layout;
                let height = f32::from(*height);
                let (up, down) = (f32::from(layout.ascent), f32::from(layout.descent));
                let x = |i: usize| f32::from(layout.x_for_index(i));
                let mut from = 0;
                for (n, to) in row_ends(words_line, line.text.len())
                    .into_iter()
                    .enumerate()
                {
                    let edge = left(x(to) - x(from)) - x(from);
                    let base = top + n as f32 * height + (height - up - down) / 2.0 + up;
                    for word in words(&line.text) {
                        let part = word.start.max(from)..word.end.min(to);
                        if part.is_empty() {
                            continue;
                        }
                        for (range, run) in split_by_runs(part, &line.runs) {
                            let ends = (edge + x(range.start), edge + x(range.end));
                            write(
                                line,
                                range,
                                run,
                                ends,
                                base,
                                down,
                                f32::from(layout.font_size),
                            );
                        }
                    }
                    from = to;
                }
            }
            Rows::Mixed(rows) => {
                let mut row_top = top;
                for row in rows {
                    let edge = left(row.width);
                    let lowest = row
                        .pieces
                        .iter()
                        .map(|(_, p)| f32::from(p.ascent - p.descent) / 2.0)
                        .fold(0.0, f32::max);
                    let base = row_top + row.height / 2.0 + lowest;
                    for (from, (x, piece)) in row.offsets.iter().zip(&row.pieces) {
                        for (range, run) in split_by_runs(*from..from + piece.len(), &line.runs) {
                            let start = edge + x;
                            let ends = (start, start + f32::from(piece.width));
                            let size = f32::from(piece.font_size);
                            write(line, range, run, ends, base, f32::from(piece.descent), size);
                        }
                    }
                    row_top += row.height;
                }
            }
        }
        top += shaped.height;
    }
}

/// The byte each row of a wrapped line ends at.
fn row_ends(line: &gpui::WrappedLine, len: usize) -> Vec<usize> {
    line.wrap_boundaries()
        .iter()
        .map(|b| line.unwrapped_layout.runs[b.run_ix].glyphs[b.glyph_ix].index)
        .chain([len])
        .collect()
}

/// A GPUI color for core.
fn core_color(c: Hsla) -> Color {
    let c = gpui::Rgba::from(c);
    let part = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    Color {
        r: part(c.r),
        g: part(c.g),
        b: part(c.b),
        a: part(c.a),
    }
}

/// Paints shaped lines one under another from `origin`.
fn paint_rows(
    lines: &[ShapedRows],
    origin: gpui::Point<Pixels>,
    room: Size<Pixels>,
    align: TextAlign,
    window: &mut Window,
    cx: &mut App,
) {
    let mut y = origin.y;
    for line in lines {
        match &line.rows {
            Rows::Even(line_height, wrapped) => {
                let at = point(origin.x, y);
                for words in wrapped {
                    let area = Bounds {
                        origin: at,
                        size: room,
                    };
                    let _ = words.paint(at, *line_height, align, Some(area), window, cx);
                }
            }
            Rows::Mixed(rows) => {
                let mut row_y = y;
                for row in rows {
                    let spare = f32::from(room.width) - row.width;
                    let left = match align {
                        TextAlign::Left => 0.0,
                        TextAlign::Center => spare / 2.0,
                        TextAlign::Right => spare,
                    };
                    // Every piece sits on the baseline of the tallest one.
                    let base = |p: &gpui::ShapedLine| f32::from(p.ascent - p.descent) / 2.0;
                    let lowest = row.pieces.iter().map(|(_, p)| base(p)).fold(0.0, f32::max);
                    for (x, piece) in &row.pieces {
                        let at = point(origin.x + px(left + x), row_y + px(lowest - base(piece)));
                        let _ = piece.paint(at, px(row.height), TextAlign::Left, None, window, cx);
                    }
                    row_y += px(row.height);
                }
            }
        }
        y += px(line.height);
    }
}

/// Shapes each line at `scale`.
fn shape_lines(
    lines: &[LineRuns],
    scale: f32,
    slide_h: f32,
    width: f32,
    style: &TextStyle,
    window: &mut Window,
) -> Vec<ShapedRows> {
    let spacing = style.line_spacing;
    let unit = scale * slide_h;
    let flow = flow_of(lines, unit, width, style, window);
    let mut shaped: Vec<ShapedRows> = lines
        .iter()
        .enumerate()
        .map(|(n, line)| {
            let breaks = line.text.contains(SOFT_BREAK);
            if breaks || flow.starts[n].is_some() {
                return shape_mixed(line, unit, width, spacing, &flow.of(n), window);
            }
            let size = line.sizes.first().copied().unwrap_or(line.size);
            if line.sizes.iter().any(|s| (s - size).abs() > 1e-5) {
                return shape_mixed(line, unit, width, spacing, &Flow::default(), window);
            }
            let font_size = (size * slide_h * scale).max(1.0);
            let line_height = px(font_size * spacing);
            if line.text.is_empty() {
                return ShapedRows {
                    height: f32::from(line_height),
                    rows: Rows::Even(line_height, Vec::new()),
                };
            }
            let shaped: Vec<gpui::WrappedLine> = window
                .text_system()
                .shape_text(
                    line.text.clone().into(),
                    px(font_size),
                    &line.runs,
                    Some(px(width)),
                    None,
                )
                .map(|lines| lines.into_iter().collect())
                .unwrap_or_default();
            let rows: usize = shaped.iter().map(|l| l.wrap_boundaries().len() + 1).sum();
            ShapedRows {
                height: f32::from(line_height) * rows.max(1) as f32,
                rows: Rows::Even(line_height, shaped),
            }
        })
        .collect();
    // Lines that share columns or levels stay under each other: the box
    // places them as one.
    let together = |n: usize| flow.starts[n].is_some();
    let widest = shaped
        .iter()
        .enumerate()
        .filter(|(n, _)| together(*n))
        .map(|(_, line)| line.width())
        .fold(0.0, f32::max);
    for (n, line) in shaped.iter_mut().enumerate() {
        if let Rows::Mixed(rows) = &mut line.rows
            && together(n)
        {
            rows.iter_mut().for_each(|row| row.width = widest);
        }
    }
    shaped
}

/// Where the parts of a line go that are not simply one after another.
#[derive(Default)]
struct Flow {
    /// Where its bullet or number is, and where its words start. `None` for
    /// a line that has neither columns nor levels.
    start: Option<(f32, f32)>,
    /// Where the columns after its tabs start.
    columns: Vec<f32>,
    /// Whether those are set by hand: a tab goes to the next one after the
    /// words before it.
    by_hand: bool,
    /// The least room a tab leaves.
    gap: f32,
}

/// The same for all lines of a box.
struct Flows {
    starts: Vec<Option<(f32, f32)>>,
    columns: Vec<f32>,
    by_hand: bool,
    gap: f32,
}

impl Flows {
    fn of(&self, line: usize) -> Flow {
        Flow {
            start: self.starts[line],
            columns: self.columns.clone(),
            by_hand: self.by_hand,
            gap: self.gap,
        }
    }
}

impl Flow {
    /// Where tab number `nth` of a row goes from `x`.
    fn after_tab(&self, nth: usize, x: f32) -> f32 {
        let next = if self.by_hand {
            self.columns.iter().copied().find(|c| *c > x + 1.0)
        } else {
            self.columns.get(nth).copied().filter(|c| *c > x)
        };
        next.unwrap_or(x + self.gap)
    }
}

/// How wide a bullet's place and a column's least room are, as a multiple of
/// the words' size.
const TAB_GAP: f32 = 1.2;

/// Finds where the levels of a list and the columns of tabs go.
fn flow_of(
    lines: &[LineRuns],
    unit: f32,
    width: f32,
    style: &TextStyle,
    window: &mut Window,
) -> Flows {
    let gap = style.size * unit * TAB_GAP;
    let list = style.list != ListKind::None;
    let special = |line: &LineRuns| {
        line.level > 0 || line.text.contains('\t') || (list && line.text.contains(SOFT_BREAK))
    };
    let mut out = Flows {
        starts: vec![None; lines.len()],
        columns: Vec::new(),
        by_hand: !style.tabs.is_empty(),
        gap,
    };
    // In a list, wrapped words go under the words, not under the bullet.
    if list && (style.align == HAlign::Left || lines.iter().any(special)) {
        let mut hangs: Vec<f32> = Vec::new();
        for line in lines {
            if hangs.len() <= line.level {
                hangs.resize(line.level + 1, 0.0);
            }
            let wide = measure(line, 0..line.marker, false, unit, window);
            hangs[line.level] = hangs[line.level].max(wide);
        }
        for hang in &mut hangs {
            if *hang == 0.0 {
                *hang = gap;
            }
        }
        for (n, line) in lines.iter().enumerate() {
            let marker: f32 = hangs[..line.level].iter().sum();
            let words = marker + hangs[line.level];
            out.starts[n] = (!line.text.is_empty() || line.level > 0).then_some((marker, words));
        }
    } else {
        for (n, line) in lines.iter().enumerate() {
            out.starts[n] = line.text.contains('\t').then_some((0.0, 0.0));
        }
    }
    if out.by_hand {
        out.columns = style.tabs.iter().map(|t| t * width).collect();
        out.columns.sort_by(f32::total_cmp);
        return out;
    }
    // Each column starts after the longest words of the one before it.
    let mut rows: Vec<(f32, Vec<f32>)> = Vec::new();
    for (line, start) in lines.iter().zip(&out.starts) {
        let mut from = line.marker;
        let mut cells = Vec::new();
        let ends = line.text[line.marker..]
            .char_indices()
            .filter(|(_, c)| matches!(*c, '\t' | SOFT_BREAK));
        for (at, c) in ends {
            let at = line.marker + at;
            if c == '\t' {
                cells.push(measure(line, from..at, true, unit, window));
            } else {
                rows.push((start.map_or(0.0, |s| s.1), std::mem::take(&mut cells)));
            }
            from = at + c.len_utf8();
        }
        rows.push((start.map_or(0.0, |s| s.1), cells));
    }
    let most = rows.iter().map(|r| r.1.len()).max().unwrap_or(0);
    for nth in 0..most {
        let column = rows
            .iter()
            .filter_map(|(start, cells)| {
                let from = if nth == 0 {
                    *start
                } else {
                    out.columns[nth - 1]
                };
                Some((from + cells.get(nth)?).min(width * 0.75) + gap)
            })
            .fold(0.0, f32::max);
        out.columns.push(column);
    }
    out
}

/// How wide the words of a line in `range` are in one row.
fn measure(
    line: &LineRuns,
    range: Range<usize>,
    trimmed: bool,
    unit: f32,
    window: &mut Window,
) -> f32 {
    let words = &line.text[range.clone()];
    let end = if trimmed {
        range.start + words.trim_end().len()
    } else {
        range.end
    };
    split_by_runs(range.start..end, &line.runs)
        .into_iter()
        .map(|(range, index)| f32::from(piece(line, range, index, unit, window).width))
        .sum()
}

/// Shapes the words of a line in `range`, which are in run `index`.
fn piece(
    line: &LineRuns,
    range: Range<usize>,
    index: usize,
    unit: f32,
    window: &mut Window,
) -> gpui::ShapedLine {
    let run = TextRun {
        len: range.len(),
        ..line.runs[index].clone()
    };
    window.text_system().shape_line(
        line.text[range].to_string().into(),
        px((line.sizes[index] * unit).max(1.0)),
        &[run],
        None,
    )
}

/// Shapes a line whose words have several sizes: each word piece by piece,
/// moving to a new row when the next word doesn't fit.
fn shape_mixed(
    line: &LineRuns,
    unit: f32,
    width: f32,
    spacing: f32,
    flow: &Flow,
    window: &mut Window,
) -> ShapedRows {
    let empty = (line.sizes.last().copied().unwrap_or(line.size) * unit).max(1.0) * spacing;
    let mut rows: Vec<MixedRow> = Vec::new();
    let mut row = MixedRow::new();
    let (marker_x, words_x) = flow.start.unwrap_or_default();
    // Where the next word starts, after the spaces before it, and where the
    // words that don't fit the row go on in the next one.
    let mut x = words_x;
    let mut hang = words_x;
    let mut tabs = 0;
    let mut at = 0;
    if flow.start.is_some() {
        let mut marker = marker_x;
        for (range, index) in split_by_runs(0..line.marker, &line.runs) {
            row.offsets.push(range.start);
            let shaped = piece(line, range, index, unit, window);
            let wide = f32::from(shaped.width);
            row.pieces.push((marker, shaped));
            row.height = row.height.max(line.sizes[index] * unit * spacing);
            marker += wide;
        }
        at = line.marker;
    }
    while at <= line.text.len() {
        let rest = &line.text[at..];
        let end = rest.find(['\t', SOFT_BREAK]).unwrap_or(rest.len());
        for word in words(&rest[..end]) {
            let word = at + word.start..at + word.end;
            let mut pieces = Vec::new();
            let mut offsets = Vec::new();
            let (mut word_w, mut inked, mut tallest) = (0.0_f32, 0.0_f32, 0.0_f32);
            for (range, index) in split_by_runs(word, &line.runs) {
                offsets.push(range.start);
                let bare = line.text[range.clone()].trim_end().len();
                if bare > 0 {
                    let bare = piece(line, range.start..range.start + bare, index, unit, window);
                    inked = word_w + f32::from(bare.width);
                }
                let shaped = piece(line, range, index, unit, window);
                let piece_w = f32::from(shaped.width);
                pieces.push((word_w, shaped));
                word_w += piece_w;
                tallest = tallest.max((line.sizes[index] * unit).max(1.0) * spacing);
            }
            if x + inked > width && x > hang {
                rows.push(std::mem::replace(&mut row, MixedRow::new()));
                x = hang;
            }
            row.offsets.extend(offsets);
            row.pieces
                .extend(pieces.into_iter().map(|(at, piece)| (x + at, piece)));
            row.height = row.height.max(tallest);
            if inked > 0.0 {
                row.width = x + inked;
            }
            x += word_w;
        }
        at += end;
        row.marks.push((at, x));
        match line.text[at..].chars().next() {
            Some('\t') => {
                x = flow.after_tab(tabs, x);
                tabs += 1;
                // A column wraps in itself, unless it is too narrow.
                hang = if width - x > width * 0.2 { x } else { words_x };
                at += 1;
            }
            Some(end) => {
                row.height = if row.height > 0.0 { row.height } else { empty };
                rows.push(std::mem::replace(&mut row, MixedRow::new()));
                (x, hang, tabs) = (words_x, words_x, 0);
                at += end.len_utf8();
            }
            None => break,
        }
    }
    row.height = if row.height > 0.0 { row.height } else { empty };
    rows.push(row);
    ShapedRows {
        height: rows.iter().map(|r| r.height).sum(),
        rows: Rows::Mixed(rows),
    }
}

/// The byte ranges of `text`'s words, each with the spaces after it.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut after_space = false;
    for (at, c) in text.char_indices() {
        if after_space && !c.is_whitespace() {
            out.push(start..at);
            start = at;
        }
        after_space = c.is_whitespace();
    }
    if start < text.len() {
        out.push(start..text.len());
    }
    out
}

/// Splits `range` where the runs change: each part and its run's index.
fn split_by_runs(range: Range<usize>, runs: &[TextRun]) -> Vec<(Range<usize>, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    for (index, run) in runs.iter().enumerate() {
        let end = start + run.len;
        let part = start.max(range.start)..end.min(range.end);
        if part.start < part.end {
            out.push((part, index));
        }
        start = end;
    }
    out
}

/// Each line's words as GPUI runs; `color` replaces every color (for the
/// shadow).
fn line_runs(text: &TextBox, color: Option<Color>) -> Vec<LineRuns> {
    let style = &text.style;
    let mut numbers: Vec<usize> = Vec::new();
    text.lines()
        .into_iter()
        .map(|mut runs| {
            let mut out = LineRuns {
                text: String::new(),
                runs: Vec::new(),
                sizes: Vec::new(),
                size: style.size,
                marker: 0,
                level: 0,
            };
            if runs.is_empty() {
                return out;
            }
            if style.list != ListKind::None {
                // Its level is the tabs at its start.
                for run in &mut runs {
                    let words = run.text.trim_start_matches('\t');
                    out.level += run.text.len() - words.len();
                    run.text = words.to_string();
                    if !run.text.is_empty() {
                        break;
                    }
                }
                out.size = runs[0].format.size.unwrap_or(style.size);
                runs.retain(|r| !r.text.is_empty());
                if runs.is_empty() {
                    return out;
                }
            }
            let marker = match style.list {
                ListKind::None => None,
                ListKind::Bullets => Some(if out.level % 2 == 0 {
                    "\u{2022}  ".to_string()
                } else {
                    "\u{2013}  ".to_string()
                }),
                ListKind::Numbers => {
                    numbers.resize(out.level + 1, 0);
                    numbers[out.level] += 1;
                    Some(format!("{}.  ", numbered(numbers[out.level], out.level)))
                }
            };
            if let Some(marker) = marker {
                out.marker = marker.len();
                push_run(&mut out, &marker, &runs[0], text, color);
            }
            for run in &runs {
                push_run(&mut out, &run.text, run, text, color);
            }
            out
        })
        .collect()
}

/// Item `number` of a list as its level counts: 1, then a, then i.
fn numbered(number: usize, level: usize) -> String {
    match level % 3 {
        1 => {
            let mut left = number;
            let mut out = Vec::new();
            while left > 0 {
                left -= 1;
                out.push(char::from(b'a' + (left % 26) as u8));
                left /= 26;
            }
            out.iter().rev().collect()
        }
        2 => {
            let steps = [
                (100, "c"),
                (90, "xc"),
                (50, "l"),
                (40, "xl"),
                (10, "x"),
                (9, "ix"),
                (5, "v"),
                (4, "iv"),
                (1, "i"),
            ];
            let mut left = number;
            let mut out = String::new();
            for (value, letters) in steps {
                while left >= value {
                    out.push_str(letters);
                    left -= value;
                }
            }
            out
        }
        _ => number.to_string(),
    }
}

fn push_run(line: &mut LineRuns, words: &str, run: &Run, text: &TextBox, color: Option<Color>) {
    let style = &text.style;
    let f = &run.format;
    let family = f
        .font
        .clone()
        .or_else(|| style.font.clone())
        .unwrap_or_else(|| theme::FONT.to_string());
    let mut font = gpui::font(family);
    font.weight = if f.bold.unwrap_or(style.bold) {
        FontWeight::BOLD
    } else {
        FontWeight::NORMAL
    };
    if f.italic.unwrap_or(style.italic) {
        font.style = FontStyle::Italic;
    }
    let color = hsla(color.unwrap_or(f.color.unwrap_or(style.color)));
    line.text.push_str(words);
    line.sizes.push(f.size.unwrap_or(style.size));
    line.runs.push(TextRun {
        len: words.len(),
        font,
        color,
        background_color: None,
        underline: f
            .underline
            .unwrap_or(style.underline)
            .then_some(UnderlineStyle {
                thickness: px(2.0),
                color: Some(color),
                wavy: false,
            }),
        strikethrough: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_count_on_their_own() {
        let mut text = TextBox::plain("One\n\tInside\n\tMore\n\t\tDeep\nTwo\n\tAgain");
        text.style.list = ListKind::Numbers;
        let lines = line_runs(&text, None);
        let markers: Vec<&str> = lines.iter().map(|l| l.text[..l.marker].trim()).collect();
        assert_eq!(markers, ["1.", "a.", "b.", "i.", "2.", "a."]);
        assert_eq!(lines[3].level, 2);
        assert!(lines[3].text.ends_with("Deep"));
        assert_eq!(numbered(28, 1), "ab");
        assert_eq!(numbered(14, 2), "xiv");
        // Without a list, tabs stay for columns.
        text.style.list = ListKind::None;
        assert_eq!(line_runs(&text, None)[1].text, "\tInside");
    }

    #[test]
    fn an_empty_line_of_a_list_has_its_bullet_while_typing() {
        let mut text = TextBox::plain("Youth\u{2028}Room 4\n\t\nEnd");
        assert!(with_marker(&text, 0).is_none());
        text.style.list = ListKind::Bullets;
        let at = text.text().find("\n\t").unwrap() + 2;
        assert!(line_runs(&text, None)[1].text.is_empty());
        let shown = with_marker(&text, at).unwrap();
        let lines = line_runs(&shown, None);
        assert_eq!((lines[1].text.as_str(), lines[1].level), ("\u{2013}   ", 1));
        assert_eq!(lines[2].text, "\u{2022}  End");
        assert!(with_marker(&text, 2).is_none());
    }

    #[test]
    fn words_keep_the_spaces_after_them() {
        let text = "Come,  thou Fount";
        let parts: Vec<&str> = words(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(parts, ["Come,  ", "thou ", "Fount"]);
        assert!(words("").is_empty());
    }

    #[test]
    fn a_word_splits_where_its_format_changes() {
        let run = |len| TextRun {
            len,
            font: gpui::font("Inter"),
            color: gpui::white(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = [run(3), run(2), run(4)];
        assert_eq!(
            split_by_runs(1..7, &runs),
            [(1..3, 0), (3..5, 1), (5..7, 2)]
        );
    }
}
