//! Draws a slide description from core. The same code draws the audience
//! output, the stage display and the operator's thumbnails, so what the
//! operator sees is what the audience gets.

use std::sync::Arc;

use gpui::{
    Div, FontWeight, ImageSource, ObjectFit, Pixels, RenderImage, Size, div, img, prelude::*, px,
    relative, size,
};
use lucerna_core::Element;

use crate::theme;

/// Slides are designed on a 16:9 canvas.
pub const ASPECT: f32 = 16.0 / 9.0;

/// Text height as a share of the slide height.
const TEXT_SCALE: f32 = 0.075;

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

/// A slide of the given size, black behind its elements.
pub fn canvas(elements: &[Element], canvas: Size<Pixels>) -> Div {
    canvas_with_video(elements, None, canvas)
}

/// A slide of the given size with a video frame, filling the slide, under
/// its elements.
pub fn canvas_with_video(
    elements: &[Element],
    backdrop: Option<Backdrop>,
    canvas: Size<Pixels>,
) -> Div {
    let width = f32::from(canvas.width);
    let height = f32::from(canvas.height);
    div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .overflow_hidden()
        .bg(theme::output_black())
        .children(backdrop.map(|backdrop| {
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
        .children(elements.iter().map(|element| draw(element, width, height)))
}

fn draw(element: &Element, width: f32, height: f32) -> Div {
    match element {
        Element::Text { text, bounds } => div()
            .absolute()
            .left(px(bounds.x * width))
            .top(px(bounds.y * height))
            .w(px(bounds.width * width))
            .h(px(bounds.height * height))
            .px(px(width * 0.04))
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .text_center()
            .font_family(theme::FONT)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(height * TEXT_SCALE))
            .line_height(relative(1.25))
            .text_color(gpui::white())
            .children(text.lines().map(|line| div().child(line.to_string()))),
    }
}
