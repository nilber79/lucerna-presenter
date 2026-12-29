//! Drawing on the live slide and zooming into it, in the middle of
//! Present: the slide as the audience sees it, with a toolbar over it.

use crate::language::{t, tr};
use gpui::{Context, Div, Hsla, MouseButton, Pixels, Point, div, prelude::*, px, size};

use crate::{
    docks::Dock,
    live::Live,
    marks::Marks,
    operator::OperatorWindow,
    outputs_screen::Page,
    present::{info, tooltip_view},
    slide, theme,
    ui::{icon_button, push_button},
};

/// What the mouse does on the slide.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tool {
    #[default]
    Pen,
    Highlighter,
    Eraser,
    Pointer,
    Zoom,
}

/// How the operator draws. It stays when drawing is closed.
pub(crate) struct Drawing {
    pub(crate) open: bool,
    tool: Tool,
    color: usize,
    width: usize,
    /// Where the button went down or the mouse was last, while it is down.
    held: Option<Point<Pixels>>,
    /// The mouse moved since the button went down.
    dragged: bool,
}

impl Default for Drawing {
    fn default() -> Self {
        Drawing {
            open: false,
            tool: Tool::Pen,
            color: 0,
            width: 1,
            held: None,
            dragged: false,
        }
    }
}

impl Drawing {
    /// Takes the pen, unless something that draws is in hand: who picks a
    /// color or a width wants to draw.
    fn draws(&mut self) {
        if !matches!(self.tool, Tool::Pen | Tool::Highlighter) {
            self.tool = Tool::Pen;
        }
    }
}

/// The colors to draw in, by hue, saturation and lightness. The page for
/// phones, draw.html, has them and the widths too.
pub(crate) const COLORS: [(&str, f32, f32, f32); 6] = [
    (tr!("Yellow"), 0.14, 1.0, 0.55),
    (tr!("Red"), 0.0, 0.85, 0.55),
    (tr!("Blue"), 0.58, 0.9, 0.6),
    (tr!("Green"), 0.37, 0.7, 0.5),
    (tr!("White"), 0.0, 0.0, 1.0),
    (tr!("Black"), 0.0, 0.0, 0.0),
];

/// How thick lines are, as shares of the slide's height.
pub(crate) const WIDTHS: [(&str, f32); 3] = [
    (tr!("Thin"), 0.005),
    (tr!("Medium"), 0.01),
    (tr!("Thick"), 0.02),
];

/// How much one click on a zoom button zooms.
const STEP: f32 = 1.5;

/// The highlighter is wider than the pen, and lets the words through.
pub(crate) const HIGHLIGHTER: (f32, f32) = (5.0, 0.4);

/// What the slide's place is kept under.
const PLACE: &str = "draw-slide";

impl OperatorWindow {
    fn change_marks(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Marks)) {
        self.live
            .update(cx, |live, cx| live.change_marks(change, cx));
    }

    pub(crate) fn toggle_drawing(&mut self, cx: &mut Context<Self>) {
        self.ui.drawing.open = !self.ui.drawing.open;
        self.ui.drawing.held = None;
        self.change_marks(cx, |m| {
            m.point(None);
        });
        cx.notify();
    }

    /// The place on the slide's picture, in shares of it.
    fn draw_place(&self, at: Point<Pixels>) -> Option<(f32, f32)> {
        let bounds = *self.seek_lines.borrow().get(PLACE)?;
        Some((
            (at.x - bounds.origin.x) / bounds.size.width.max(px(1.0)),
            (at.y - bounds.origin.y) / bounds.size.height.max(px(1.0)),
        ))
    }

    fn draw_down(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(place) = self.draw_place(at) else {
            return;
        };
        let drawing = &mut self.ui.drawing;
        drawing.held = Some(at);
        drawing.dragged = false;
        let (_, h, s, l) = COLORS[drawing.color.min(COLORS.len() - 1)];
        let color: Hsla = gpui::hsla(h, s, l, 1.0);
        let width = WIDTHS[drawing.width.min(WIDTHS.len() - 1)].1;
        let tool = drawing.tool;
        self.change_marks(cx, |m| {
            let view = m.view();
            // Lines are as thick as they look, however near the slide is.
            let (on, width) = (view.on_slide(place), width / view.scale);
            match tool {
                Tool::Pen => m.start(0, on, color, width),
                Tool::Highlighter => {
                    m.start(0, on, color.opacity(HIGHLIGHTER.1), width * HIGHLIGHTER.0)
                }
                Tool::Eraser => {
                    m.erase(on);
                }
                Tool::Pointer | Tool::Zoom => {}
            }
        });
    }

    fn draw_move(&mut self, at: Point<Pixels>, down: bool, cx: &mut Context<Self>) {
        // The button can come up outside the window.
        if !down {
            self.ui.drawing.held = None;
        }
        let Some(place) = self.draw_place(at) else {
            return;
        };
        let inside = (0.0..=1.0).contains(&place.0) && (0.0..=1.0).contains(&place.1);
        let held = self.ui.drawing.held;
        if held.is_some() {
            self.ui.drawing.held = Some(at);
        }
        match (self.ui.drawing.tool, held) {
            (Tool::Pointer, _) => self.change_marks(cx, |m| {
                let on = m.view().on_slide(place);
                m.point(inside.then_some(on));
            }),
            (Tool::Pen | Tool::Highlighter, Some(_)) => self.change_marks(cx, |m| {
                m.draw_to(0, m.view().on_slide(place));
            }),
            (Tool::Eraser, Some(_)) => self.change_marks(cx, |m| {
                m.erase(m.view().on_slide(place));
            }),
            (Tool::Zoom, Some(from)) => {
                let by = at - from;
                if !self.ui.drawing.dragged && by.x.abs().max(by.y.abs()) < px(3.0) {
                    self.ui.drawing.held = Some(from);
                    return;
                }
                self.ui.drawing.dragged = true;
                if let Some(old) = self.draw_place(from) {
                    self.change_marks(cx, |m| m.drag((place.0 - old.0, place.1 - old.1)));
                }
            }
            _ => {}
        }
    }

    fn draw_up(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let held = self.ui.drawing.held.take();
        let clicked = held.is_some() && !self.ui.drawing.dragged;
        if clicked
            && self.ui.drawing.tool == Tool::Zoom
            && let Some(place) = self.draw_place(at)
        {
            self.change_marks(cx, |m| m.zoom(2.0, place));
        }
    }

    /// Drawing on the live slide, instead of the slides to pick.
    pub(crate) fn draw_page(&self, cx: &mut Context<Self>) -> Div {
        let room = f32::from(self.viewport.width)
            - self.dock_width(Dock::PresentLeft, cx)
            - self.dock_width(Dock::PresentRight, cx)
            - 60.0;
        let high = f32::from(self.viewport.height) - 230.0;
        let area = slide::fit(size(px(room.max(200.0)), px(high.max(120.0))));
        let canvas = self.output_canvas(None, area, cx);
        let live: &Live = self.live.read(cx);
        let shows = live.snapshot().shows_slide() || live.snapshot().background.is_some();
        let marks = live.marks().clone();
        if marks.is_moving() {
            self.previews_moving.set(true);
        }
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .px_4()
            .py_4()
            .child(self.draw_tools(&marks, cx))
            .child(
                div()
                    .id("draw-slide")
                    .relative()
                    .flex_none()
                    .cursor(match self.ui.drawing.tool {
                        Tool::Zoom => gpui::CursorStyle::OpenHand,
                        _ => gpui::CursorStyle::Crosshair,
                    })
                    .child(canvas)
                    .child(div().absolute().inset_0().child(self.seek_bounds(PLACE)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                            this.draw_down(e.position, cx);
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, _, cx| {
                        this.draw_move(e.position, e.dragging(), cx);
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, e: &gpui::MouseUpEvent, _, cx| {
                            this.draw_up(e.position, cx);
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.ui.drawing.held = None),
                    )
                    .on_hover(cx.listener(|this, over: &bool, _, cx| {
                        if !over {
                            this.change_marks(cx, |m| {
                                m.point(None);
                            });
                        }
                    }))
                    .on_scroll(cx.listener(|this, e: &gpui::ScrollEvent, _, cx| {
                        cx.stop_propagation();
                        let by = f32::from(e.delta.pixel_delta(px(40.0)).y);
                        if let Some(place) = this.draw_place(e.position) {
                            this.change_marks(cx, |m| m.zoom((by / 200.0).exp(), place));
                        }
                    })),
            )
            .when(!shows, |d| {
                d.child(crate::ui::detail(t(
                    "Nothing is on the screens. Click a slide first, then draw on it here.",
                )))
            })
    }

    fn draw_tools(&self, marks: &Marks, cx: &mut Context<Self>) -> Div {
        let drawing = &self.ui.drawing;
        let mut tools = div().flex().items_center().gap_1();
        for (tool, id, picture, tip) in [
            (Tool::Pen, "draw-pen", "signature", t("Pen")),
            (
                Tool::Highlighter,
                "draw-highlighter",
                "highlighter",
                t("Highlighter"),
            ),
            (
                Tool::Eraser,
                "draw-eraser",
                "eraser",
                t("Eraser: takes away the lines it touches"),
            ),
            (
                Tool::Pointer,
                "draw-pointer",
                "pointer",
                t("Pointer: a red dot follows the mouse"),
            ),
            (
                Tool::Zoom,
                "draw-zoom",
                "zoom-in",
                t("Zoom: click to come closer, drag to move the slide"),
            ),
        ] {
            tools = tools.child(
                icon_button(id, picture, tip, drawing.tool == tool, true).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.ui.drawing.tool = tool;
                        this.change_marks(cx, |m| {
                            m.point(None);
                        });
                        cx.notify();
                    },
                )),
            );
        }
        let line = || div().w(px(1.0)).h(px(22.0)).mx_1().bg(theme::line_strong());
        let row = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap_2()
            .child(tools)
            .child(line());
        let mut colors = div().flex().items_center().gap_1();
        for (n, (name, h, s, l)) in COLORS.into_iter().enumerate() {
            let name = t(name);
            colors = colors.child(
                div()
                    .id(("draw-color", n))
                    .size(px(22.0))
                    .rounded_full()
                    .border_2()
                    .border_color(if n == drawing.color {
                        theme::preview_blue()
                    } else {
                        theme::line_strong()
                    })
                    .bg(gpui::hsla(h, s, l, 1.0))
                    .cursor_pointer()
                    .tooltip(move |_, cx| tooltip_view(name.into(), cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui.drawing.color = n;
                        this.ui.drawing.draws();
                        cx.notify();
                    })),
            );
        }
        let mut widths = div().flex().items_center();
        for (n, (name, _)) in WIDTHS.into_iter().enumerate() {
            let name = t(name);
            let dot = px(4.0 + 4.0 * n as f32);
            widths = widths.child(
                div()
                    .id(("draw-width", n))
                    .size(px(28.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .cursor_pointer()
                    .when(n == drawing.width, |d| d.bg(theme::selected()))
                    .hover(|s| s.bg(theme::line()))
                    .tooltip(move |_, cx| tooltip_view(name.into(), cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui.drawing.width = n;
                        this.ui.drawing.draws();
                        cx.notify();
                    }))
                    .child(div().size(dot).rounded_full().bg(theme::soft_white())),
            );
        }
        let strokes = marks.has_strokes();
        let scale = marks.view().scale;
        row.child(colors)
            .child(widths)
            .child(line())
            .child(
                icon_button(
                    "draw-undo",
                    "undo-2",
                    t("Take the last line away"),
                    false,
                    strokes,
                )
                .on_click(cx.listener(|this, _, _, cx| this.change_marks(cx, Marks::undo))),
            )
            .child(
                icon_button(
                    "draw-clear",
                    "trash-2",
                    t("Take all lines away"),
                    false,
                    strokes,
                )
                .on_click(
                    cx.listener(|this, _, _, cx| this.change_marks(cx, Marks::clear_strokes)),
                ),
            )
            .child(line())
            .child(
                icon_button("draw-out", "zoom-out", t("Zoom out"), false, scale > 1.0).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.change_marks(cx, |m| m.zoom(1.0 / STEP, (0.5, 0.5)))
                    }),
                ),
            )
            .child(
                push_button("draw-whole", None, format!("{:.0}%", scale * 100.0), false)
                    .tooltip(|_, cx| tooltip_view(t("Show the whole slide").into(), cx))
                    .on_click(cx.listener(|this, _, _, cx| this.change_marks(cx, Marks::whole))),
            )
            .child(
                icon_button("draw-in", "zoom-in", t("Zoom in"), false, true).on_click(cx.listener(
                    |this, _, _, cx| this.change_marks(cx, |m| m.zoom(STEP, (0.5, 0.5))),
                )),
            )
            .child(line())
            .child(self.code_button(Page::Draw, cx))
            .child(
                push_button("draw-done", Some("check"), t("Done"), true)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_drawing(cx))),
            )
            .child(info(
                "draw-info",
                t("What you draw shows at once on every screen that shows slides. The mouse wheel \
             zooms too. Lines and zoom go away when another slide comes up or the slide is \
             cleared, and nothing is saved in the presentation."),
            ))
    }
}
