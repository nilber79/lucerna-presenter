//! Draws the slices of an output on their displays, with the edges that
//! overlap faded, and the grid that helps to line them up.

use gpui::{
    AnyElement, Bounds, Div, FontWeight, Pixels, Size, canvas, div, fill, hsla, point, prelude::*,
    px, relative, size,
};
use lucerna_storage::settings::{BlendSetting, SliceSetting};

use crate::{outputs::OutputInfo, slices, theme::output as theme};

/// More strips than this don't make a fade any smoother.
const STRIPS: f32 = 1024.0;

/// The slices of `output` that are on `display`. `picture` is the size of
/// its picture, `scale` the display's own, and `draw` draws the whole
/// picture at a size.
pub(crate) fn on_display(
    output: &OutputInfo,
    picture: (u32, u32),
    display: &str,
    scale: f32,
    mut draw: impl FnMut(Size<Pixels>) -> Div,
) -> Vec<AnyElement> {
    let mut out = Vec::new();
    for (index, slice) in output.slices.iter().enumerate() {
        if slice.display.as_deref() != Some(display) {
            continue;
        }
        let [x, y, w, _] = slice.from;
        // From the picture's pixels to those GPUI counts in.
        let by = slice.width as f32 / w.max(1) as f32 / scale.max(0.1);
        let whole = size(px(picture.0 as f32 * by), px(picture.1 as f32 * by));
        let fades = if output.blend.on {
            slices::overlaps(&output.slices, index)
        } else {
            [0; 4]
        };
        out.push(
            div()
                .id(("slice", index))
                .absolute()
                .left(px(slice.at[0] as f32 / scale))
                .top(px(slice.at[1] as f32 / scale))
                .w(px(slice.width as f32 / scale))
                .h(px(slices::height(slice) as f32 / scale))
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .left(px(-(x as f32) * by))
                        .top(px(-(y as f32) * by))
                        .w(whole.width)
                        .h(whole.height)
                        .child(draw(whole)),
                )
                .children(
                    (fades != [0; 4])
                        .then(|| faded(fades.map(|f| f as f32 * by), output.blend.clone())),
                )
                .into_any_element(),
        );
    }
    out
}

/// Black over the edges of a slice, as far in as `fades` says (left, top,
/// right and bottom), thinner and thinner.
fn faded(fades: [f32; 4], blend: BlendSetting) -> Div {
    let paint = canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            let pixel = 1.0 / window.scale_factor();
            for (side, depth) in fades.into_iter().enumerate() {
                // One strip for each pixel of the display.
                let strips = (depth / pixel).round().min(STRIPS);
                let thick = depth / strips.max(1.0);
                for i in 0..strips as u32 {
                    let shade = slices::shade((i as f32 + 0.5) / strips, &blend);
                    let from = i as f32 * thick;
                    let (w, h) = (bounds.size.width, bounds.size.height);
                    let strip = match side {
                        0 => Bounds::new(point(px(from), px(0.0)), size(px(thick), h)),
                        1 => Bounds::new(point(px(0.0), px(from)), size(w, px(thick))),
                        2 => Bounds::new(point(w - px(from + thick), px(0.0)), size(px(thick), h)),
                        _ => Bounds::new(point(px(0.0), h - px(from + thick)), size(w, px(thick))),
                    };
                    let strip = Bounds::new(bounds.origin + strip.origin, strip.size);
                    window.paint_quad(fill(strip, hsla(0.0, 0.0, 0.0, shade)));
                }
            }
        },
    );
    div().absolute().inset_0().child(paint.size_full())
}

/// A grid over the whole picture, with the name and size of each slice.
pub(crate) fn grid(all: &[SliceSetting], (w, h): (u32, u32), screen: Size<Pixels>) -> Div {
    let by = f32::from(screen.width) / w.max(1) as f32;
    // About ten squares from top to bottom, on an even number of pixels.
    let square = ((h as f32 / 10.0 / 10.0).round() * 10.0).max(20.0);
    let line = (h as f32 / 540.0).max(1.0).round();
    let lines = canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            let mut draw = |x: f32, y: f32, w: f32, h: f32| {
                let at = bounds.origin + point(px(x * by), px(y * by));
                let area = Bounds::new(at, size(px(w * by), px(h * by)));
                window.paint_quad(fill(area, theme::soft_white()));
            };
            let (w, h) = (w as f32, h as f32);
            for i in 0..=(w / square) as u32 {
                draw(i as f32 * square, 0.0, line, h);
            }
            for i in 0..=(h / square) as u32 {
                draw(0.0, i as f32 * square, w, line);
            }
            draw(w - line, 0.0, line, h);
            draw(0.0, h - line, w, line);
        },
    );
    let names = all.iter().map(|slice| {
        let [x, y, fw, fh] = slice.from.map(|v| v as f32 * by);
        let short = fw.min(fh);
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(fw))
            .h(px(fh))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .px(px(short * 0.05))
                    .py(px(short * 0.03))
                    .bg(theme::output_black())
                    .border(px((line * by).max(1.0)))
                    .border_color(theme::warm_gold())
                    .text_color(theme::soft_white())
                    .text_size(px(short * 0.09))
                    .line_height(relative(1.2))
                    .text_center()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(slice.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(short * 0.05))
                            .child(format!("{} \u{00d7} {}", slice.from[2], slice.from[3])),
                    ),
            )
    });
    div()
        .relative()
        .w(screen.width)
        .h(screen.height)
        .bg(theme::output_black())
        .font_family(theme::FONT)
        .child(div().absolute().inset_0().child(lines.size_full()))
        .children(names)
}
