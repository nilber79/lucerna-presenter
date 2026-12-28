//! Scroll bars. Everything that scrolls shows one at its right edge while
//! there is more than fits, and it can be dragged.
//!
//! [`Scrolls::scrolls`] is for the pages, whose bars are drawn over them in
//! one go by [`bars`]. [`Scrolls::scrolls_over`] is for menus and lists that
//! lie over a page, which draw their own.

use std::{cell::Cell, cell::RefCell, collections::HashMap, rc::Rc};

use gpui::{
    Along, Axis, Bounds, Div, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, ScrollHandle, Stateful, canvas, div, fill, point, prelude::*, px, size,
};

use crate::theme;

/// How wide the part is that takes the mouse, and how wide the bar looks.
const REACH: f32 = 12.0;
const BAR: f32 = 6.0;
/// The bar is never shorter than this, so it can be grabbed.
const SHORTEST: f32 = 28.0;

/// Something that scrolls, from one picture to the next.
#[derive(Clone)]
struct Scroller {
    handle: ScrollHandle,
    /// Whether it goes from side to side.
    across: bool,
    /// Where the bar was grabbed: the mouse, and the offset then.
    grabbed: Rc<Cell<Option<(Pixels, Pixels)>>>,
    /// The picture it was last in.
    seen: u64,
}

thread_local! {
    static KNOWN: RefCell<HashMap<String, Scroller>> = RefCell::default();
    /// The pages of the picture being made.
    static PAGES: RefCell<Vec<Scroller>> = const { RefCell::new(Vec::new()) };
    static PICTURE: Cell<u64> = const { Cell::new(0) };
}

/// Starts a new picture of the window. What wasn't in the last one starts
/// at its top again.
pub(crate) fn begin() {
    let picture = PICTURE.get() + 1;
    PICTURE.set(picture);
    PAGES.with_borrow_mut(Vec::clear);
    KNOWN.with_borrow_mut(|known| known.retain(|_, s| s.seen + 1 >= picture));
}

fn scroller(id: String) -> Scroller {
    KNOWN.with_borrow_mut(|known| {
        let scroller = known.entry(id).or_insert_with(|| Scroller {
            handle: ScrollHandle::new(),
            across: false,
            grabbed: Rc::default(),
            seen: 0,
        });
        scroller.seen = PICTURE.get();
        scroller.clone()
    })
}

/// Scrolls the list called `id` to its part `index`.
pub(crate) fn show(id: &str, index: usize) {
    KNOWN.with_borrow(|known| {
        if let Some(scroller) = known.get(id) {
            scroller.handle.scroll_to_item(index);
        }
    });
}

/// Scrolling up and down with a bar that shows it.
pub(crate) trait Scrolls {
    /// For a page or a part of one.
    fn scrolls(self, id: impl Into<String>) -> Self;
    /// For something that lies over the page.
    fn scrolls_over(self, id: impl Into<String>) -> Self;
}

impl Scrolls for Stateful<Div> {
    fn scrolls(self, id: impl Into<String>) -> Self {
        let scroller = scroller(id.into());
        PAGES.with_borrow_mut(|pages| pages.push(scroller.clone()));
        self.overflow_y_scroll().track_scroll(&scroller.handle)
    }

    fn scrolls_over(self, id: impl Into<String>) -> Self {
        let scroller = scroller(id.into());
        self.overflow_y_scroll()
            .track_scroll(&scroller.handle)
            .child(bar(scroller))
    }
}

/// Bars for a part of a page that keeps its own `handle`: at the bottom, and
/// at the right too if it scrolls both ways.
pub(crate) fn bars_for(id: &str, handle: &ScrollHandle, both: bool) {
    let add = |id: String, across| {
        let mut scroller = scroller(id);
        (scroller.handle, scroller.across) = (handle.clone(), across);
        PAGES.with_borrow_mut(|pages| pages.push(scroller));
    };
    add(format!("{id}-across"), true);
    if both {
        add(id.to_string(), false);
    }
}

/// The bars of the pages, to lie over them.
pub(crate) fn bars() -> Div {
    div()
        .absolute()
        .size_0()
        .children(PAGES.take().into_iter().map(bar))
}

/// Where the bar is in what scrolls: its top and its height.
fn place(view: f32, more: f32, scrolled: f32) -> Option<(f32, f32)> {
    // A line or two at an edge isn't worth a bar.
    if more < 4.0 || view < SHORTEST * 1.5 {
        return None;
    }
    let height = (view * view / (view + more)).max(SHORTEST);
    let top = (view - height) * (scrolled / more).clamp(0.0, 1.0);
    Some((top, height))
}

/// Draws at the edge of what scrolls, wherever it is itself.
fn bar(scroller: Scroller) -> impl IntoElement {
    let Scroller {
        handle,
        across,
        grabbed,
        ..
    } = scroller;
    let along = if across {
        Axis::Horizontal
    } else {
        Axis::Vertical
    };
    let look = handle.clone();
    canvas(
        move |_, window, _| {
            let view = look.bounds();
            // The corner belongs to the bar at the right.
            let long = f32::from(view.size.along(along)) - if across { REACH } else { 0.0 };
            let (at, long) = place(
                long,
                look.max_offset().along(along).abs().into(),
                (-look.offset().along(along)).into(),
            )?;
            let bar = if across {
                Bounds::new(
                    point(view.left() + px(at), view.bottom() - px(REACH)),
                    size(px(long), px(REACH)),
                )
            } else {
                Bounds::new(
                    point(view.right() - px(REACH), view.top() + px(at)),
                    size(px(REACH), px(long)),
                )
            };
            Some((bar, window.insert_hitbox(bar, HitboxBehavior::Normal)))
        },
        move |_, found, window, _| {
            let Some((bar, hitbox)) = found else {
                return;
            };
            let on = grabbed.get().is_some() || hitbox.is_hovered(window);
            let line = if across {
                Bounds::new(
                    point(bar.left() + px(2.0), bar.bottom() - px(BAR + 2.0)),
                    size(bar.size.width - px(4.0), px(BAR)),
                )
            } else {
                Bounds::new(
                    point(bar.right() - px(BAR + 2.0), bar.top() + px(2.0)),
                    size(px(BAR), bar.size.height - px(4.0)),
                )
            };
            let color = if on {
                theme::mist()
            } else {
                theme::slate().opacity(0.7)
            };
            // Seen over a bright slide too.
            let round = line.dilate(px(1.0));
            let dark = theme::midnight_navy().opacity(0.6);
            window.paint_quad(fill(round, dark).corner_radii(px(BAR / 2.0 + 1.0)));
            window.paint_quad(fill(line, color).corner_radii(px(BAR / 2.0)));

            // Before anything under it gets the click.
            let (scroll, grab) = (handle.clone(), grabbed.clone());
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase.capture() && e.button == MouseButton::Left && hitbox.is_hovered(window) {
                    grab.set(Some((
                        e.position.along(along),
                        scroll.offset().along(along),
                    )));
                    window.prevent_default();
                    cx.stop_propagation();
                    window.refresh();
                }
            });
            let (scroll, grab) = (handle.clone(), grabbed.clone());
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                let Some((from, offset)) = grab.get().filter(|_| phase.capture()) else {
                    return;
                };
                if e.pressed_button != Some(MouseButton::Left) {
                    grab.set(None);
                    return;
                }
                let more = scroll.max_offset().along(along).abs();
                let free = scroll.bounds().size.along(along) - bar.size.along(along);
                if free > px(0.0) {
                    let to = offset - (e.position.along(along) - from) * (more / free);
                    let to = to.clamp(-more, px(0.0));
                    scroll.set_offset(scroll.offset().apply_along(along, |_| to));
                }
                cx.stop_propagation();
                window.refresh();
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                if phase.capture() && grabbed.take().is_some() {
                    cx.stop_propagation();
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .size_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_shows_where_the_view_is() {
        // Everything fits.
        assert_eq!(place(400.0, 0.0, 0.0), None);
        // Half of it does.
        assert_eq!(place(400.0, 400.0, 0.0), Some((0.0, 200.0)));
        assert_eq!(place(400.0, 400.0, 400.0), Some((200.0, 200.0)));
        // A very long list still has a bar to grab.
        let (top, height) = place(400.0, 40000.0, 40000.0).unwrap();
        assert_eq!((top, height), (400.0 - SHORTEST, SHORTEST));
    }
}
