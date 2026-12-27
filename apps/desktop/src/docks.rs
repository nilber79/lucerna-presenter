//! The docks at the sides of Present and Prepare: each has an edge to drag
//! that makes it wider or narrower. Widths are kept in the settings, and a
//! double-click on an edge puts the usual width back.

use gpui::{
    Context, Div, ElementId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Stateful,
    div, prelude::*, px,
};
use lucerna_storage::settings::Settings;

use crate::{operator::OperatorWindow, theme};

/// The room kept for the middle of the window.
const MIDDLE: f32 = 350.0;

/// How wide the edge is that a dock is resized by.
pub(crate) const GRIP: f32 = 5.0;

/// A dock that can be resized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dock {
    /// Present's run of show.
    PresentLeft,
    /// Present's outputs.
    PresentRight,
    /// Prepare's run of show, library, media and templates.
    PrepareLeft,
}

/// A drag of a dock's edge.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DockDrag {
    dock: Dock,
    /// Where the pointer went down, and the width then.
    start: (f32, f32),
    width: f32,
}

impl Dock {
    /// The narrowest and widest it goes.
    fn limits(self) -> (f32, f32) {
        match self {
            Dock::PresentLeft => (180.0, 520.0),
            Dock::PresentRight => (300.0, 900.0),
            Dock::PrepareLeft => (290.0, 640.0),
        }
    }

    fn setting(self, settings: &Settings) -> f32 {
        match self {
            Dock::PresentLeft => settings.present_left_width,
            Dock::PresentRight => settings.present_right_width,
            Dock::PrepareLeft => settings.prepare_left_width,
        }
    }

    fn set(self, settings: &mut Settings, width: f32) {
        match self {
            Dock::PresentLeft => settings.present_left_width = width,
            Dock::PresentRight => settings.present_right_width = width,
            Dock::PrepareLeft => settings.prepare_left_width = width,
        }
    }

    /// The width after the pointer moved by `dx`: a dock on the right grows
    /// as its edge moves left.
    fn dragged(self, from: f32, dx: f32) -> f32 {
        let (low, high) = self.limits();
        let dx = if self == Dock::PresentRight { -dx } else { dx };
        (from + dx).clamp(low, high)
    }
}

impl OperatorWindow {
    /// How wide a dock is now. On a small window the docks give way, so the
    /// middle always keeps some room.
    pub(crate) fn dock_width(&self, dock: Dock, cx: &Context<Self>) -> f32 {
        let settings = self.settings.read(cx).get();
        let wanted = |dock: Dock| {
            let (low, high) = dock.limits();
            match self.dock_drag {
                Some(drag) if drag.dock == dock => drag.width,
                _ => dock.setting(settings).clamp(low, high),
            }
        };
        let both = match dock {
            Dock::PresentLeft | Dock::PresentRight => {
                wanted(Dock::PresentLeft) + wanted(Dock::PresentRight)
            }
            Dock::PrepareLeft => wanted(dock),
        };
        let room = f32::from(self.viewport.width) - MIDDLE;
        let share = if room > 0.0 {
            (room / both).min(1.0)
        } else {
            1.0
        };
        (wanted(dock) * share).max(dock.limits().0)
    }

    /// The edge to drag, between a dock and the middle.
    pub(crate) fn dock_edge(&self, dock: Dock, cx: &mut Context<Self>) -> Stateful<Div> {
        let dragging = self.dock_drag.is_some_and(|d| d.dock == dock);
        let me = cx.entity().downgrade();
        div()
            .id(ElementId::Name(format!("dock-edge-{dock:?}").into()))
            .w(px(GRIP))
            .h_full()
            .flex_none()
            .cursor_col_resize()
            .hover(|d| d.bg(theme::warm_gold()))
            .when(dragging, |d| d.bg(theme::warm_gold()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if e.click_count >= 2 {
                        let usual = dock.setting(&Settings::default());
                        this.dock_drag = None;
                        this.settings
                            .update(cx, |s, cx| s.update(|s| dock.set(s, usual), cx));
                    } else {
                        let width = this.dock_width(dock, cx);
                        this.dock_drag = Some(DockDrag {
                            dock,
                            start: (f32::from(e.position.x), width),
                            width,
                        });
                    }
                    cx.notify();
                }),
            )
            // Follows the pointer wherever it goes while dragging.
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    move |_, (), window, _| {
                        if !dragging {
                            return;
                        }
                        let up = me.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Bubble {
                                let _ = me.update(cx, |this, cx| {
                                    if e.pressed_button == Some(MouseButton::Left) {
                                        this.drag_dock(f32::from(e.position.x), cx)
                                    } else {
                                        this.end_dock_drag(cx)
                                    }
                                });
                            }
                        });
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Bubble {
                                let _ = up.update(cx, |this, cx| this.end_dock_drag(cx));
                            }
                        });
                    },
                )
                .size_full(),
            )
    }

    fn drag_dock(&mut self, x: f32, cx: &mut Context<Self>) {
        if let Some(drag) = self.dock_drag.as_mut() {
            drag.width = drag.dock.dragged(drag.start.1, x - drag.start.0);
            cx.notify();
        }
    }

    fn end_dock_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.dock_drag.take() {
            self.settings
                .update(cx, |s, cx| s.update(|s| drag.dock.set(s, drag.width), cx));
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docks_grow_away_from_their_side_and_stop_at_their_limits() {
        assert_eq!(Dock::PresentLeft.dragged(260.0, 40.0), 300.0);
        assert_eq!(Dock::PresentRight.dragged(330.0, 40.0), 300.0);
        assert_eq!(Dock::PresentLeft.dragged(260.0, -900.0), 180.0);
        assert_eq!(Dock::PrepareLeft.dragged(400.0, 900.0), 640.0);
    }
}
