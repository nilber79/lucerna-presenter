//! The key of an output: its picture again, white where something is and
//! black where nothing is, so a video switcher can lay the picture itself
//! (the fill) over a camera. What is half see-through is gray.
//!
//! While [`while_on`] runs, everything that draws a slide draws its key.

use std::cell::Cell;

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, Pixels, Window,
};
use lucerna_core::{Color, ElementKind};

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static CLEAR: Cell<bool> = const { Cell::new(false) };
}

/// Whether a key is being drawn.
pub fn on() -> bool {
    ON.get()
}

/// Runs `draw` with keys on or off.
pub fn while_on<T>(on: bool, draw: impl FnOnce() -> T) -> T {
    /// Puts it back, also when drawing panics.
    struct Before(bool);
    impl Drop for Before {
        fn drop(&mut self) {
            ON.set(self.0);
        }
    }
    let _before = Before(ON.replace(on));
    draw()
}

/// Runs `draw` with nothing where slides are black for want of a background.
pub fn while_clear<T>(draw: impl FnOnce() -> T) -> T {
    /// Takes it back, also when drawing panics.
    struct Before(bool);
    impl Drop for Before {
        fn drop(&mut self) {
            CLEAR.set(self.0);
        }
    }
    let _before = Before(CLEAR.replace(true));
    draw()
}

/// What is behind a slide without a background.
pub fn ground() -> Hsla {
    if CLEAR.get() {
        gpui::transparent_black()
    } else {
        crate::theme::output_black()
    }
}

/// `color`, or how solid it is in white while a key is drawn.
pub fn ink(color: Hsla) -> Hsla {
    if on() {
        gpui::white().opacity(color.a)
    } else {
        color
    }
}

/// The same for a color of a slide.
pub fn inked(mut color: Color) -> Color {
    if on() {
        whiten(&mut color);
    }
    color
}

fn whiten(color: &mut Color) {
    *color = Color {
        a: color.a,
        ..Color::WHITE
    };
}

/// An element with all its colors white, as solid as they were.
pub fn whitened(element: &lucerna_core::Element) -> lucerna_core::Element {
    let mut out = element.clone();
    match &mut out.kind {
        ElementKind::Text(text) => {
            let style = &mut text.style;
            whiten(&mut style.color);
            let others = [
                &mut style.shadow,
                &mut style.outline,
                &mut style.fill,
                &mut style.border,
            ];
            others.into_iter().flatten().for_each(whiten);
            let runs = text.runs.iter_mut();
            runs.filter_map(|r| r.format.color.as_mut())
                .for_each(whiten);
        }
        ElementKind::Shape(shape) => {
            let colors = [&mut shape.fill, &mut shape.border];
            colors.into_iter().flatten().for_each(whiten);
        }
        // Their pixels turn white where they are read.
        ElementKind::Picture(_) => {}
        ElementKind::Effect(effect) => effect.color = Some(Color::WHITE),
        // Drawn as words and shapes, which turn white one by one.
        ElementKind::Data(_) => {}
    }
    out
}

/// What was made while a key was drawn, painted that way too: much of a
/// slide is only drawn when GPUI paints it.
pub struct Matte(AnyElement);

impl Matte {
    /// Wraps `content`.
    pub fn new(content: impl IntoElement) -> Self {
        Matte(content.into_any_element())
    }
}

impl Element for Matte {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (while_on(true, || self.0.request_layout(window, cx)), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        while_on(true, || self.0.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        while_on(true, || self.0.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lucerna_core::{Rect, Shape, ShapeKind};

    #[test]
    fn colors_turn_white_and_stay_as_solid() {
        let half = Color {
            a: 128,
            ..Color::BLACK
        };
        let shape = Shape::filled(ShapeKind::Rectangle, half);
        let element = lucerna_core::Element::new(ElementKind::Shape(shape), Rect::FULL);
        let ElementKind::Shape(shape) = whitened(&element).kind else {
            panic!("it stays a shape");
        };
        let white = Color {
            a: 128,
            ..Color::WHITE
        };
        assert_eq!((shape.fill, shape.border), (Some(white), None));
    }

    #[test]
    fn words_in_another_color_turn_white_too() {
        let mut element = lucerna_core::Element::text("Red", Rect::FULL);
        let text = element.text_box_mut().unwrap();
        text.runs[0].format.color = Some(Color::rgb(255, 0, 0));
        text.style.color = Color::BLACK;
        let white = whitened(&element);
        let text = white.text_box().unwrap();
        assert_eq!(text.style.color, Color::WHITE);
        assert_eq!(text.runs[0].format.color, Some(Color::WHITE));
    }

    #[test]
    fn it_is_off_again_afterwards() {
        assert!(while_on(true, on));
        assert!(!on());
        assert_eq!(ink(gpui::black()), gpui::black());
        assert_eq!(while_on(true, || ink(gpui::black())), gpui::white());
    }
}
