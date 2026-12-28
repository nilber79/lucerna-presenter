//! The designer's rulers and guides: lines dragged out of the rulers that
//! things snap to. Each slide has its own, and those of its template. Only
//! the operator sees them.

use crate::language::{t, tf};
use gpui::{
    Bounds, Context, Div, ElementId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Stateful, TextAlign, TextRun, Window, div, fill, point, prelude::*, px, size,
};

use lucerna_core::Guide;

use crate::{
    operator::OperatorWindow,
    present::tooltip_view,
    slide_editor::{edges_x, edges_y, reach, snap_axis},
    theme,
};

/// How thick the rulers are.
pub(crate) const RULER: f32 = 24.0;

/// The size that places are given in, whatever an output's own size is.
pub(crate) const FULL: (f32, f32) = (1920.0, 1080.0);

/// How close a click on a ruler has to be to a guide's mark to take it.
const CLOSE: f32 = 5.0;

/// How far guides reach past the slide, where nothing lies over them.
const PAST: f32 = 14.0;

/// A guide being dragged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GuideDrag {
    /// The guide it was, or `None` for a new one.
    from: Option<usize>,
    upright: bool,
    /// Where it is, as a share of the slide; off the slide it goes away.
    at: f32,
    /// The pointer left the room the slide lies in: it goes away too.
    out: bool,
}

impl GuideDrag {
    /// Whether it is on the slide, so it stays when it is let go.
    fn stays(&self) -> bool {
        !self.out && (0.0..=1.0).contains(&self.at)
    }
}

/// The numbers on a ruler with this many screen pixels for one of the
/// slide: how far apart they are, and the ticks between them.
fn spacing(scale: f32) -> (f32, f32) {
    let step = [10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0]
        .into_iter()
        .find(|step| step * scale >= 46.0)
        .unwrap_or(2000.0);
    (
        step,
        step / if step == 20.0 || step == 200.0 {
            4.0
        } else {
            5.0
        },
    )
}

/// `at` on the nearest whole pixel.
fn whole(at: f32, upright: bool) -> f32 {
    let full = if upright { FULL.0 } else { FULL.1 };
    (at * full).round() / full
}

/// Puts a guide on a slide, unless there is one already.
fn add(guides: &mut Vec<Guide>, upright: bool, at: f32) {
    if !guides.iter().any(|g| (g.upright, g.at) == (upright, at)) {
        guides.push(Guide {
            upright,
            at,
            design: false,
        });
    }
}

impl OperatorWindow {
    /// The guides of the slide being designed, unless they are hidden.
    pub(crate) fn guides(&self, cx: &gpui::App) -> Vec<Guide> {
        if self.settings.read(cx).get().hide_rulers {
            return Vec::new();
        }
        self.design_slide(cx).map_or_else(Vec::new, |s| s.guides)
    }

    fn change_guides(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Vec<Guide>)) {
        if self.settings.read(cx).get().hide_rulers {
            self.toggle_rulers(cx);
        }
        self.design_edit(cx, |slide, _| change(&mut slide.guides));
        cx.notify();
    }

    /// Puts a guide in the middle of the slide.
    pub(crate) fn add_middle_guide(&mut self, upright: bool, cx: &mut Context<Self>) {
        self.change_guides(cx, |guides| {
            add(guides, upright, 0.5);
        });
    }

    pub(crate) fn clear_guides(&mut self, cx: &mut Context<Self>) {
        self.change_guides(cx, Vec::clear);
    }

    pub(crate) fn toggle_rulers(&mut self, cx: &mut Context<Self>) {
        self.settings.update(cx, |s, cx| {
            s.update(|s| s.hide_rulers = !s.hide_rulers, cx);
        });
        cx.notify();
    }

    /// Where a place in the window is on the slide, as shares of it.
    fn on_slide(&self, at: Point<Pixels>) -> Option<(f32, f32)> {
        let canvas = self.design.as_ref()?.canvas_bounds();
        let away = at - canvas.origin;
        Some((
            f32::from(away.x) / f32::from(canvas.size.width).max(1.0),
            f32::from(away.y) / f32::from(canvas.size.height).max(1.0),
        ))
    }

    fn start_guide(
        &mut self,
        from: Option<usize>,
        upright: bool,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some((x, y)) = self.on_slide(at) else {
            return;
        };
        self.commit_typing(cx);
        self.ui.guide_drag = Some(GuideDrag {
            from,
            upright,
            at: if upright { x } else { y },
            out: false,
        });
        cx.notify();
    }

    /// A press on a ruler: takes the guide whose mark is there, or a new
    /// one along the ruler.
    fn press_ruler(&mut self, top: bool, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((x, y)) = self.on_slide(at) else {
            return;
        };
        let canvas = self.design.as_ref().map(|d| d.canvas_bounds().size);
        let long = canvas.map_or(1.0, |c| f32::from(if top { c.width } else { c.height }));
        let here = if top { x } else { y };
        // The top ruler has the marks of the upright guides.
        let taken = self
            .guides(cx)
            .iter()
            .position(|g| g.upright == top && (g.at - here).abs() * long <= CLOSE);
        match taken {
            Some(index) => self.start_guide(Some(index), top, at, cx),
            None => self.start_guide(None, !top, at, cx),
        }
    }

    fn drag_guide(&mut self, position: Point<Pixels>, free: bool, cx: &mut Context<Self>) {
        let Some((x, y)) = self.on_slide(position) else {
            return;
        };
        let Some(drag) = self.ui.guide_drag else {
            return;
        };
        let room = self.ui.design_scroll.bounds().dilate(px(RULER));
        let out = !room.contains(&position);
        let mut at = whole(if drag.upright { x } else { y }, drag.upright);
        if free == self.no_snapping
            && let Some(slide) = self.design_slide(cx)
            && let Some(design) = &self.design
        {
            let canvas = design.canvas_bounds().size;
            let mut targets = vec![0.5];
            for e in slide.elements.iter().filter(|e| !e.hidden) {
                targets.extend(if drag.upright {
                    edges_x(reach(e))
                } else {
                    edges_y(reach(e))
                });
            }
            let long = f32::from(if drag.upright {
                canvas.width
            } else {
                canvas.height
            });
            if let Some((_, line)) = snap_axis([at; 3], &targets, 5.0 / long.max(1.0)) {
                at = line;
            }
        }
        if let Some(drag) = &mut self.ui.guide_drag {
            drag.at = at;
            drag.out = out;
        }
        cx.notify();
    }

    fn end_guide(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.ui.guide_drag.take() else {
            return;
        };
        let kept = drag.stays();
        self.change_guides(cx, |guides| {
            if let Some(from) = drag.from.filter(|from| *from < guides.len()) {
                guides.remove(from);
            }
            if kept {
                add(guides, drag.upright, drag.at);
            }
        });
    }

    /// The room the slide lies in, with the rulers above and beside it.
    pub(crate) fn with_rulers(&self, room: Stateful<Div>, cx: &mut Context<Self>) -> Div {
        let whole = div().flex_1().min_h_0().flex().flex_col();
        if self.settings.read(cx).get().hide_rulers {
            return whole.child(room);
        }
        whole
            .child(
                div()
                    .flex()
                    .flex_none()
                    .h(px(RULER))
                    .child(
                        div()
                            .w(px(RULER))
                            .flex_none()
                            .bg(theme::deep_navy())
                            .border_b_1()
                            .border_r_1()
                            .border_color(theme::line_strong()),
                    )
                    .child(self.ruler(true, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.ruler(false, cx))
                    .child(room),
            )
    }

    fn ruler(&self, top: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let canvas = self.design.as_ref().map(|d| d.canvas_cell());
        let marks: Vec<f32> = self
            .guides(cx)
            .into_iter()
            .filter(|g| g.upright == top)
            .map(|g| g.at)
            .collect();
        // One of the two follows the drag, wherever the pointer is.
        let follows = top && self.ui.guide_drag.is_some();
        let me = cx.entity().downgrade();
        div()
            .id(if top { "ruler-top" } else { "ruler-left" })
            .relative()
            .overflow_hidden()
            .bg(theme::deep_navy())
            .border_color(theme::line_strong())
            .when(top, |d| {
                d.flex_1()
                    .min_w_0()
                    .h_full()
                    .border_b_1()
                    .cursor_row_resize()
            })
            .when(!top, |d| {
                d.w(px(RULER))
                    .flex_none()
                    .h_full()
                    .border_r_1()
                    .cursor_col_resize()
            })
            .when(self.ui.guide_drag.is_none(), |d| {
                d.tooltip(move |_, cx| {
                    tooltip_view(
                        if top {
                            t("Drag down from here for a guide across the slide. Things snap to it.")
                        } else {
                            t("Drag to the right from here for a guide down the slide. Things snap \
                             to it.")
                        }
                        .into(),
                        cx,
                    )
                })
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    this.press_ruler(top, e.position, cx);
                }),
            )
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        if let Some(canvas) = &canvas {
                            paint_ruler(top, bounds, *canvas.borrow(), &marks, window, cx);
                        }
                        if !follows {
                            return;
                        }
                        let (moves, ends) = (me.clone(), me.clone());
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Bubble {
                                let _ = moves.update(cx, |this, cx| {
                                    // A release Lucerna didn't see ends it.
                                    if e.pressed_button == Some(MouseButton::Left) {
                                        this.drag_guide(e.position, e.modifiers.alt, cx)
                                    } else {
                                        this.end_guide(cx)
                                    }
                                });
                            }
                        });
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Bubble {
                                let _ = ends.update(cx, |this, cx| this.end_guide(cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
    }

    /// Where the guides can be taken on the slide. They lie under what is on
    /// it, so a box on a guide can still be dragged.
    pub(crate) fn guide_grips(
        &self,
        canvas: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        const WIDE: f32 = 7.0;
        let (width, height) = (f32::from(canvas.width), f32::from(canvas.height));
        self.guides(cx)
            .into_iter()
            .enumerate()
            .map(|(index, Guide { upright, at, .. })| {
                let grip = div()
                    .id(ElementId::Name(format!("guide-{index}").into()))
                    .absolute();
                let grip = if upright {
                    grip.left(px(at * width - WIDE / 2.0))
                        .top(px(-PAST))
                        .w(px(WIDE))
                        .h(px(height + PAST * 2.0))
                        .cursor_col_resize()
                } else {
                    grip.top(px(at * height - WIDE / 2.0))
                        .left(px(-PAST))
                        .h(px(WIDE))
                        .w(px(width + PAST * 2.0))
                        .cursor_row_resize()
                };
                grip.when(self.ui.guide_drag.is_none(), |d| {
                    d.tooltip(|_, cx| {
                        tooltip_view(
                            t("Drag it, or drag it off the slide to remove it").into(),
                            cx,
                        )
                    })
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.focus(&this.focus, cx);
                        this.start_guide(Some(index), upright, e.position, cx);
                    }),
                )
            })
            .collect()
    }

    /// The guides as lines over the slide, with the place of the one being
    /// dragged.
    pub(crate) fn guide_lines(&self, canvas: gpui::Size<Pixels>, cx: &gpui::App) -> Vec<Div> {
        let (width, height) = (f32::from(canvas.width), f32::from(canvas.height));
        let line = |upright: bool, at: f32| {
            let line = div().absolute().bg(theme::meter_green());
            if upright {
                line.left(px(at * width))
                    .top(px(-PAST))
                    .w(px(1.0))
                    .h(px(height + PAST * 2.0))
            } else {
                line.top(px(at * height))
                    .left(px(-PAST))
                    .h(px(1.0))
                    .w(px(width + PAST * 2.0))
            }
        };
        let drag = self.ui.guide_drag;
        let mut lines: Vec<Div> = self
            .guides(cx)
            .into_iter()
            .enumerate()
            .filter(|(index, _)| drag.and_then(|d| d.from) != Some(*index))
            .map(|(_, g)| line(g.upright, g.at))
            .collect();
        if let Some(drag) = drag.filter(GuideDrag::stays) {
            let full = if drag.upright { FULL.0 } else { FULL.1 };
            lines.push(line(drag.upright, drag.at));
            lines.push(
                div()
                    .absolute()
                    .when(drag.upright, |d| d.left(px(drag.at * width + 6.0)).top_1())
                    .when(!drag.upright, |d| {
                        d.top(px(drag.at * height + 6.0)).left_1()
                    })
                    .px_2()
                    .py(px(2.0))
                    .rounded_md()
                    .bg(theme::raised())
                    .border_1()
                    .border_color(theme::line_strong())
                    .text_size(px(12.0))
                    .child(tf("{} px", &[&format!("{:.0}", drag.at * full)])),
            );
        }
        lines
    }
}

/// The numbers and ticks of a ruler, along the slide as it lies now, and the
/// marks of the guides.
fn paint_ruler(
    top: bool,
    bounds: Bounds<Pixels>,
    canvas: Bounds<Pixels>,
    marks: &[f32],
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let along = |p: Point<Pixels>| f32::from(if top { p.x } else { p.y });
    let long = |s: gpui::Size<Pixels>| f32::from(if top { s.width } else { s.height });
    let full = if top { FULL.0 } else { FULL.1 };
    let scale = long(canvas.size) / full;
    if scale <= 0.0 {
        return;
    }
    let start = along(canvas.origin) - along(bounds.origin);
    let (step, tick) = spacing(scale);
    // A piece of the ruler, from its inner edge.
    let piece = |at: f32, wide: f32, high: f32| {
        if top {
            Bounds::new(
                bounds.origin + point(px(at), px(RULER - 1.0 - high)),
                size(px(wide), px(high)),
            )
        } else {
            Bounds::new(
                bounds.origin + point(px(RULER - 1.0 - high), px(at)),
                size(px(high), px(wide)),
            )
        }
    };
    let first = (-start / scale / tick).floor() as i32;
    let last = ((long(bounds.size) - start) / scale / tick).ceil() as i32;
    let per_number = (step / tick).round() as i32;
    for n in first..=last {
        let value = n as f32 * tick;
        let at = start + value * scale;
        let on = (0.0..=full).contains(&value);
        let color = if on { theme::mist() } else { theme::slate() };
        let numbered = n % per_number == 0;
        window.paint_quad(fill(
            piece(at, 1.0, if numbered { 6.0 } else { 3.0 }),
            color,
        ));
        if !numbered {
            continue;
        }
        let words = format!("{value:.0}");
        let run = TextRun {
            len: words.len(),
            font: gpui::font("Inter"),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(
            words.into(),
            px(if top { 9.0 } else { 8.0 }),
            &[run],
            None,
        );
        let origin = if top {
            bounds.origin + point(px(at + 3.0), px(1.0))
        } else {
            bounds.origin + point(px(1.0), px(at + 1.0))
        };
        let _ = shaped.paint(origin, px(11.0), TextAlign::Left, None, window, cx);
    }
    for mark in marks {
        let at = start + mark * long(canvas.size);
        window.paint_quad(fill(piece(at - 3.0, 7.0, 9.0), theme::meter_green()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rulers_count_in_round_numbers_at_every_zoom() {
        assert_eq!(spacing(0.3), (200.0, 50.0));
        assert_eq!(spacing(0.5), (100.0, 20.0));
        assert_eq!(spacing(3.0), (20.0, 5.0));
        assert_eq!(spacing(0.01), (2000.0, 400.0));
    }

    #[test]
    fn guides_lie_on_whole_pixels() {
        assert_eq!(whole(0.50001, true) * FULL.0, 960.0);
        assert_eq!((whole(0.3334, false) * FULL.1).round(), 360.0);
    }
}
