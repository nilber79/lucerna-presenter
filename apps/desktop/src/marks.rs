//! What the operator draws over the live slide, the pointer, and how far
//! the slide is zoomed in. It shows on every output that shows slides, and
//! goes with the slide.

use std::time::{Duration, Instant};

use gpui::{Bounds, Div, Hsla, PathBuilder, Pixels, Point, Size, div, point, prelude::*, px};

/// How long a zoom takes.
const GLIDE: Duration = Duration::from_millis(280);

/// The closest a slide can be looked at.
const CLOSEST: f32 = 8.0;

/// The part of the slide that shows: how much larger, and the place of its
/// top left corner, as shares of the slide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub scale: f32,
    pub x: f32,
    pub y: f32,
}

impl View {
    /// The whole slide.
    pub const WHOLE: View = View {
        scale: 1.0,
        x: 0.0,
        y: 0.0,
    };

    /// The same without going past the slide's edges.
    fn within(self) -> Self {
        let scale = self.scale.clamp(1.0, CLOSEST);
        let most = 1.0 - 1.0 / scale;
        View {
            scale,
            x: self.x.clamp(0.0, most),
            y: self.y.clamp(0.0, most),
        }
    }

    /// The place on the slide under `at`, a place on the screen.
    pub fn on_slide(self, at: (f32, f32)) -> (f32, f32) {
        (self.x + at.0 / self.scale, self.y + at.1 / self.scale)
    }

    /// Larger or smaller by `times`, with what is under `at` staying there.
    fn zoomed(self, times: f32, at: (f32, f32)) -> Self {
        let scale = (self.scale * times).clamp(1.0, CLOSEST);
        let (x, y) = self.on_slide(at);
        View {
            scale,
            x: x - at.0 / scale,
            y: y - at.1 / scale,
        }
        .within()
    }

    fn between(self, to: View, share: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * share;
        View {
            scale: mix(self.scale, to.scale),
            x: mix(self.x, to.x),
            y: mix(self.y, to.y),
        }
    }
}

/// A line the operator drew, in shares of the slide.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub points: Vec<(f32, f32)>,
    pub color: Hsla,
    /// How thick it is, as a share of the slide's height.
    pub width: f32,
    /// Who draws it: 0 is the operator, others are phones.
    pub pen: u32,
}

impl Stroke {
    /// Whether it comes within `reach` of `at`.
    fn touches(&self, at: (f32, f32), reach: f32) -> bool {
        // Heights count less than widths: slides are wider than they are
        // high.
        let far = |a: (f32, f32), b: (f32, f32)| {
            let (dx, dy) = (a.0 - b.0, (a.1 - b.1) / crate::slide::ASPECT);
            (dx * dx + dy * dy).sqrt()
        };
        let reach = reach + self.width / 2.0 / crate::slide::ASPECT;
        let one = self.points.first().is_some_and(|p| far(*p, at) <= reach);
        one || self.points.windows(2).any(|pair| {
            let (a, b) = (pair[0], pair[1]);
            let (dx, dy) = (b.0 - a.0, (b.1 - a.1) / crate::slide::ASPECT);
            let long = dx * dx + dy * dy;
            let along = if long == 0.0 {
                0.0
            } else {
                ((at.0 - a.0) * dx + (at.1 - a.1) / crate::slide::ASPECT * dy) / long
            }
            .clamp(0.0, 1.0);
            let near = (a.0 + (b.0 - a.0) * along, a.1 + (b.1 - a.1) * along);
            far(near, at) <= reach
        })
    }
}

/// Everything the operator put over the live slide.
#[derive(Debug, Clone)]
pub struct Marks {
    strokes: Vec<Stroke>,
    /// Where the pointer is, on the slide.
    pointer: Option<(f32, f32)>,
    view: View,
    /// Where the zoom comes from, and since when.
    from: Option<(View, Instant)>,
}

impl Default for Marks {
    fn default() -> Self {
        Marks {
            strokes: Vec::new(),
            pointer: None,
            view: View::WHOLE,
            from: None,
        }
    }
}

impl Marks {
    /// Whether there is nothing over the slide and it isn't zoomed.
    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty() && self.pointer.is_none() && self.view == View::WHOLE
    }

    pub fn has_strokes(&self) -> bool {
        !self.strokes.is_empty()
    }

    /// Where the zoom is going.
    pub fn view(&self) -> View {
        self.view
    }

    /// What shows now, on the way there.
    pub fn view_now(&self) -> View {
        let Some((from, since)) = self.from else {
            return self.view;
        };
        let share = since.elapsed().as_secs_f32() / GLIDE.as_secs_f32();
        if share >= 1.0 {
            return self.view;
        }
        // Fast at first, then slower.
        from.between(self.view, 1.0 - (1.0 - share).powi(3))
    }

    /// Whether the zoom is still going.
    pub fn is_moving(&self) -> bool {
        self.from.is_some_and(|(_, since)| since.elapsed() < GLIDE)
    }

    /// Starts a line at `at` on the slide.
    pub fn start(&mut self, pen: u32, at: (f32, f32), color: Hsla, width: f32) {
        self.strokes.push(Stroke {
            pen,
            points: vec![at],
            color,
            width,
        });
    }

    /// Draws `pen`'s line on to `at`. Returns whether that changed anything.
    pub fn draw_to(&mut self, pen: u32, at: (f32, f32)) -> bool {
        let line = self.strokes.iter_mut().rfind(|s| s.pen == pen);
        let Some(points) = line.map(|s| &mut s.points) else {
            return false;
        };
        let far = points
            .last()
            .is_none_or(|p| (p.0 - at.0).abs().max((p.1 - at.1).abs()) > 0.0015);
        if far {
            points.push(at);
        }
        far
    }

    /// Takes the lines near `at` away. Returns whether there were any.
    pub fn erase(&mut self, at: (f32, f32)) -> bool {
        let before = self.strokes.len();
        let reach = 0.008 / self.view.scale;
        self.strokes.retain(|s| !s.touches(at, reach));
        self.strokes.len() != before
    }

    /// Takes the last line away.
    pub fn undo(&mut self) {
        self.strokes.pop();
    }

    /// Takes the last line of `pen` away.
    pub fn undo_of(&mut self, pen: u32) {
        if let Some(last) = self.strokes.iter().rposition(|s| s.pen == pen) {
            self.strokes.remove(last);
        }
    }

    pub fn clear_strokes(&mut self) {
        self.strokes.clear();
    }

    /// Puts the pointer at `at`, or takes it off. Returns whether that
    /// changed anything.
    pub fn point(&mut self, at: Option<(f32, f32)>) -> bool {
        let moved = self.pointer != at;
        self.pointer = at;
        moved
    }

    fn go(&mut self, view: View) {
        self.from = Some((self.view_now(), Instant::now()));
        self.view = view;
    }

    /// Zooms by `times` around `at`, a place on the screen.
    pub fn zoom(&mut self, times: f32, at: (f32, f32)) {
        let view = self.view.zoomed(times, at);
        if view != self.view {
            self.go(view);
        }
    }

    /// Shows the whole slide.
    pub fn whole(&mut self) {
        if self.view != View::WHOLE {
            self.go(View::WHOLE);
        }
    }

    /// Moves the slide by this much of the screen, at once.
    pub fn drag(&mut self, by: (f32, f32)) {
        self.from = None;
        self.view = View {
            x: self.view.x - by.0 / self.view.scale,
            y: self.view.y - by.1 / self.view.scale,
            ..self.view
        }
        .within();
    }
}

/// The part of `slide`, drawn at `scale` times `screen`'s size, that shows,
/// with the lines and the pointer over it.
pub fn over(marks: &Marks, screen: Size<Pixels>, slide: impl FnOnce(Size<Pixels>) -> Div) -> Div {
    let view = marks.view_now();
    let whole = screen.map(|side| side * view.scale);
    let strokes = marks.strokes.clone();
    let shown = div()
        .absolute()
        .left(-whole.width * view.x)
        .top(-whole.height * view.y)
        .w(whole.width)
        .h(whole.height)
        .child(slide(whole))
        .when(!strokes.is_empty(), |d| {
            d.child(
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| {
                        for stroke in &strokes {
                            paint(stroke, bounds, window);
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
        });
    div()
        .relative()
        .w(screen.width)
        .h(screen.height)
        .overflow_hidden()
        .child(shown)
        .children(marks.pointer.map(|at| {
            let size = f32::from(screen.height) * 0.03;
            let at = ((at.0 - view.x) * view.scale, (at.1 - view.y) * view.scale);
            let place =
                |share: f32, side: Pixels, size: f32| px(share * f32::from(side) - size / 2.0);
            let dot = |size: f32, color: Hsla| {
                let color = crate::matte::ink(color);
                div()
                    .absolute()
                    .left(place(at.0, screen.width, size))
                    .top(place(at.1, screen.height, size))
                    .size(px(size))
                    .rounded_full()
                    .bg(color)
            };
            let red = gpui::hsla(0.0, 1.0, 0.5, 1.0);
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dot(size * 1.9, red.opacity(0.25)))
                .child(dot(size, red.opacity(0.9)))
                .child(dot(size * 0.4, gpui::white()))
        }))
}

fn paint(stroke: &Stroke, bounds: Bounds<Pixels>, window: &mut gpui::Window) {
    let at = |p: (f32, f32)| -> Point<Pixels> {
        bounds.origin + point(bounds.size.width * p.0, bounds.size.height * p.1)
    };
    let width = (bounds.size.height * stroke.width).max(px(1.0));
    let Some(first) = stroke.points.first() else {
        return;
    };
    let mut path =
        PathBuilder::stroke(width).with_style(gpui::PathStyle::Stroke(gpui::StrokeOptions {
            line_width: f32::from(width),
            line_cap: gpui::LineCap::Round,
            line_join: gpui::LineJoin::Round,
            ..Default::default()
        }));
    path.move_to(at(*first));
    // Through the middles, bent by the points, so it has no corners.
    let points = &stroke.points;
    for pair in points.windows(2).skip(1) {
        let middle = ((pair[0].0 + pair[1].0) / 2.0, (pair[0].1 + pair[1].1) / 2.0);
        path.curve_to(at(middle), at(pair[0]));
    }
    // A single click is a dot.
    let last = points[points.len() - 1];
    path.line_to(at(last) + point(px(0.01), px(0.0)));
    if let Ok(path) = path.build() {
        window.paint_path(path, crate::matte::ink(stroke.color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4
    }

    #[test]
    fn what_is_under_the_pointer_stays_there() {
        let mut marks = Marks::default();
        marks.zoom(2.0, (0.5, 0.25));
        let view = marks.view();
        assert_eq!(view.scale, 2.0);
        assert!(near(view.on_slide((0.5, 0.25)), (0.5, 0.25)));
        marks.zoom(0.1, (0.9, 0.9));
        assert_eq!(marks.view(), View::WHOLE);
        assert!(marks.is_empty());
    }

    #[test]
    fn dragging_stops_at_the_edges() {
        let mut marks = Marks::default();
        marks.drag((0.5, 0.5));
        assert_eq!(marks.view(), View::WHOLE);
        marks.zoom(2.0, (0.0, 0.0));
        marks.drag((-0.5, 0.5));
        assert!(near((marks.view().x, marks.view().y), (0.25, 0.0)));
        marks.drag((-9.0, -9.0));
        assert!(near((marks.view().x, marks.view().y), (0.5, 0.5)));
    }

    #[test]
    fn the_eraser_takes_only_what_it_touches() {
        let mut marks = Marks::default();
        let color = gpui::white();
        marks.start(0, (0.1, 0.1), color, 0.01);
        assert!(marks.draw_to(0, (0.9, 0.1)));
        assert!(!marks.draw_to(0, (0.9, 0.1)));
        marks.start(0, (0.1, 0.8), color, 0.01);
        assert!(!marks.erase((0.5, 0.5)));
        assert!(marks.erase((0.5, 0.1)));
        assert!(marks.has_strokes());
        assert!(marks.erase((0.1, 0.8)));
        assert!(!marks.has_strokes());
    }
}
