//! Draws a slide description from core. The same code draws the audience
//! output, the stage display and the operator's thumbnails, so what the
//! operator sees is what the audience gets.

use std::sync::Arc;

use gpui::{
    App, Bounds, Div, FontStyle, FontWeight, Hsla, ImageSource, ObjectFit, PathBuilder, Pixels,
    RenderImage, Size, TextAlign, TextRun, UnderlineStyle, Window, div, img, linear_color_stop,
    linear_gradient, point, prelude::*, px, size,
};
use lucerna_core::{
    Color, Element, ElementKind, Fill, HAlign, ListKind, Picture, PictureFit, Run, Shape,
    ShapeKind, TextBox, VAlign,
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
pub enum Backdrop {
    /// The newest frame of a video or web page.
    Frame(Arc<RenderImage>),
    /// A still image file.
    Image(std::path::PathBuf),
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
    let base = match fill {
        None => base.bg(theme::output_black()),
        Some(Fill::Color(c)) => base.bg(hsla(c)),
        Some(Fill::Gradient { from, to, angle }) => base.bg(linear_gradient(
            angle,
            linear_color_stop(hsla(from), 0.0),
            linear_color_stop(hsla(to), 1.0),
        )),
    };
    base.children(backdrop.map(|backdrop| {
        let source = match backdrop {
            Backdrop::Frame(frame) => ImageSource::Render(frame),
            Backdrop::Image(path) => ImageSource::from(path),
        };
        img(source)
            .absolute()
            .top_0()
            .left_0()
            .w(px(width))
            .h(px(height))
            .object_fit(ObjectFit::Cover)
    }))
    .children(
        elements
            .iter()
            .filter(|e| !e.hidden)
            .map(|element| draw(element, width, height)),
    )
}

/// A core colour for GPUI.
pub fn hsla(c: Color) -> Hsla {
    gpui::Rgba {
        r: f32::from(c.r) / 255.0,
        g: f32::from(c.g) / 255.0,
        b: f32::from(c.b) / 255.0,
        a: f32::from(c.a) / 255.0,
    }
    .into()
}

fn draw(element: &Element, width: f32, height: f32) -> Div {
    let b = element.bounds;
    let frame = div()
        .absolute()
        .left(px(b.x * width))
        .top(px(b.y * height))
        .w(px(b.width * width))
        .h(px(b.height * height));
    match &element.kind {
        ElementKind::Text(text) => {
            let text = text.clone();
            frame.child(
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| paint_text(&text, bounds, height, window, cx),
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
    }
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
            img(ImageSource::from(std::path::PathBuf::from(&picture.path)))
                .absolute()
                .left(px(-crop.x * inner_w))
                .top(px(-crop.y * inner_h))
                .w(px(inner_w))
                .h(px(inner_h))
                .object_fit(match picture.fit {
                    PictureFit::Fill => ObjectFit::Cover,
                    PictureFit::Fit => ObjectFit::Contain,
                    PictureFit::Stretch => ObjectFit::Fill,
                }),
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
        ShapeKind::Ellipse => {
            let fill = shape.fill;
            let border = shape.border;
            frame.child(
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, (), window: &mut Window, _: &mut App| {
                        let points = ellipse_points(bounds);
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
    /// The largest words' size, as a share of the slide's height.
    size: f32,
}

/// The smallest a box's words shrink to fit: a fifth of their size.
const SMALLEST_SHRINK: f32 = 0.2;

/// Draws a text box: lines take the size of their largest words, wrap at
/// the box's width, and shrink together when they don't fit and the box
/// asks for that.
fn paint_text(
    text: &TextBox,
    bounds: Bounds<Pixels>,
    slide_h: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let style = &text.style;
    let pad = slide_h * 0.02;
    let width = (f32::from(bounds.size.width) - pad * 2.0).max(1.0);
    let room = (f32::from(bounds.size.height) - pad * 2.0).max(1.0);
    let lines = line_runs(text, None);
    let mut scale = 1.0;
    let mut shaped = shape_lines(&lines, scale, slide_h, width, style.line_spacing, window);
    if style.shrink_to_fit {
        for _ in 0..6 {
            let used: f32 = shaped.iter().map(|(h, _, _)| *h).sum();
            if used <= room || scale <= SMALLEST_SHRINK {
                break;
            }
            scale = (scale * (room / used) * 0.98).max(SMALLEST_SHRINK);
            shaped = shape_lines(&lines, scale, slide_h, width, style.line_spacing, window);
        }
    }
    let used: f32 = shaped.iter().map(|(h, _, _)| *h).sum();
    let top = f32::from(bounds.origin.y)
        + pad
        + match style.valign {
            VAlign::Top => 0.0,
            VAlign::Middle => (room - used) / 2.0,
            VAlign::Bottom => room - used,
        };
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
    if style.shadow {
        let shade = Color {
            r: 0,
            g: 0,
            b: 0,
            a: 170,
        };
        let dark = line_runs(text, Some(shade));
        let shadow = shape_lines(&dark, scale, slide_h, width, style.line_spacing, window);
        let mut y = top;
        for (h, line_height, wrapped) in &shadow {
            let offset = f32::from(*line_height) * 0.05;
            for line in wrapped {
                let _ = line.paint(
                    point(left + px(offset), px(y + offset)),
                    *line_height,
                    align,
                    Some(area(y + offset)),
                    window,
                    cx,
                );
            }
            y += h;
        }
    }
    let mut y = top;
    for (h, line_height, wrapped) in &shaped {
        for line in wrapped {
            let _ = line.paint(
                point(left, px(y)),
                *line_height,
                align,
                Some(area(y)),
                window,
                cx,
            );
        }
        y += h;
    }
}

/// Shapes each line at `scale`: its height, line height and shaped text.
fn shape_lines(
    lines: &[LineRuns],
    scale: f32,
    slide_h: f32,
    width: f32,
    spacing: f32,
    window: &mut Window,
) -> Vec<(f32, Pixels, Vec<gpui::WrappedLine>)> {
    lines
        .iter()
        .map(|line| {
            let font_size = (line.size * slide_h * scale).max(1.0);
            let line_height = px(font_size * spacing);
            if line.text.is_empty() {
                return (f32::from(line_height), line_height, Vec::new());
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
            (
                f32::from(line_height) * rows.max(1) as f32,
                line_height,
                shaped,
            )
        })
        .collect()
}

/// Each line's words as GPUI runs; `color` replaces every colour (for the
/// shadow).
fn line_runs(text: &TextBox, color: Option<Color>) -> Vec<LineRuns> {
    let style = &text.style;
    let mut number = 0;
    text.lines()
        .into_iter()
        .map(|runs| {
            let mut out = LineRuns {
                text: String::new(),
                runs: Vec::new(),
                size: style.size,
            };
            if runs.is_empty() {
                return out;
            }
            out.size = runs
                .iter()
                .map(|r| r.format.size.unwrap_or(style.size))
                .fold(0.0, f32::max);
            let marker = match style.list {
                ListKind::None => None,
                ListKind::Bullets => Some("\u{2022}  ".to_string()),
                ListKind::Numbers => {
                    number += 1;
                    Some(format!("{number}.  "))
                }
            };
            if let Some(marker) = marker {
                push_run(&mut out, &marker, &runs[0], text, color);
            }
            for run in &runs {
                push_run(&mut out, &run.text, run, text, color);
            }
            out
        })
        .collect()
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
