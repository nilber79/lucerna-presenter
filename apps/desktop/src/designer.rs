//! The designer's screen: the toolbar over the slide, the strip of slides
//! under it, and the panel with the layers, the settings of what is
//! selected, and what happens when the slide starts. Songs, presentations,
//! templates and stage layouts all use it.

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, MouseButton, Render, SharedString, Stateful,
    Window, div, prelude::*, px, size,
};
use lucerna_core::{
    AtEnd, BoxContent, Color, Condition, Cursor, Element, ElementKind, Entrance, EntranceKind,
    Fill, HAlign, ListKind, MediaRef, Picture, PictureFit, REFERENCE, Rect, RunFormat, Scroll,
    Shape, ShapeKind, Slide, Slot, Test, TextBox, TextPick, TextStyle, VAlign, WORDS,
};

use crate::{
    document::Bench,
    icons::icon,
    media_library::MediaDrag,
    operator::OperatorWindow,
    present::tooltip_view,
    run_list::TemplateDrag,
    scrollbar::Scrolls,
    slide,
    slide_editor::{Align, HexTarget, align, space_evenly, zoom_crop},
    theme,
    ui::{Choice, Field, choice, detail, heading, icon_button, switch},
};

/// Width of the panel on the right.
pub(crate) const PANEL: f32 = 290.0;
/// Height of a slide in the strip.
const STRIP: f32 = 60.0;

/// Colors offered everywhere, from grays to brights, eight in a row.
const COLORS: [(u8, u8, u8); 40] = [
    (0xff, 0xff, 0xff),
    (0xe0, 0xe4, 0xea),
    (0xb4, 0xbc, 0xc8),
    (0x8a, 0x94, 0xa3),
    (0x5e, 0x68, 0x78),
    (0x38, 0x40, 0x4c),
    (0x1a, 0x1f, 0x27),
    (0x00, 0x00, 0x00),
    (0xff, 0x5a, 0x5a),
    (0xff, 0x9f, 0x43),
    (0xff, 0xd6, 0x4a),
    (0x6d, 0xd4, 0x7e),
    (0x4e, 0xcd, 0xc4),
    (0x5a, 0xa9, 0xff),
    (0x9b, 0x8c, 0xff),
    (0xf2, 0x7e, 0xc4),
    (0xd6, 0x30, 0x31),
    (0xf5, 0xa6, 0x23),
    (0xe1, 0xb1, 0x2c),
    (0x2e, 0x8b, 0x57),
    (0x15, 0x8f, 0x8a),
    (0x1f, 0x5f, 0xa8),
    (0x5b, 0x4b, 0xc4),
    (0xb8, 0x3b, 0x8a),
    (0x8b, 0x1e, 0x2d),
    (0x9c, 0x52, 0x10),
    (0x7a, 0x62, 0x12),
    (0x1b, 0x5e, 0x3a),
    (0x0d, 0x56, 0x5a),
    (0x12, 0x3c, 0x70),
    (0x35, 0x2a, 0x80),
    (0x6d, 0x1f, 0x55),
    (0x4a, 0x0f, 0x18),
    (0x54, 0x2b, 0x07),
    (0x40, 0x33, 0x08),
    (0x0e, 0x33, 0x1f),
    (0x07, 0x2f, 0x33),
    (0x07, 0x16, 0x29),
    (0x1b, 0x15, 0x46),
    (0x3a, 0x0f, 0x2d),
];

/// Two-color blends to start from.
type Rgb = (u8, u8, u8);
const BLENDS: [(Rgb, Rgb); 8] = [
    ((0x1c, 0x2f, 0x5c), (0x0a, 0x0c, 0x18)),
    ((0xf5, 0xa6, 0x23), (0x8b, 0x1e, 0x2d)),
    ((0x2e, 0x8b, 0x57), (0x0b, 0x24, 0x1a)),
    ((0x3a, 0x4a, 0x5e), (0x0a, 0x0a, 0x0a)),
    ((0x5b, 0x4b, 0xc4), (0x1b, 0x15, 0x46)),
    ((0x4e, 0xcd, 0xc4), (0x12, 0x3c, 0x70)),
    ((0xf2, 0x7e, 0xc4), (0x35, 0x2a, 0x80)),
    ((0xff, 0xff, 0xff), (0xb4, 0xbc, 0xc8)),
];

/// Text sizes offered, for a slide 1080 tall.
const SIZES: [u32; 16] = [
    24, 32, 40, 48, 56, 64, 72, 80, 96, 110, 128, 150, 180, 220, 260, 320,
];

/// A slide of the strip being dragged to a new place.
#[derive(Clone, Copy)]
struct SlideDrag(usize);

/// A layer being dragged to another place in the list.
#[derive(Debug, Clone, Copy)]
struct LayerDrag(usize);

/// What follows the pointer while something is dragged.
struct Ghost(String);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .max_w(px(220.0))
            .truncate()
            .rounded_sm()
            .bg(theme::raised())
            .border_1()
            .border_color(theme::preview_blue())
            .font_family(theme::FONT)
            .text_size(px(12.0))
            .text_color(theme::soft_white())
            .child(self.0.clone())
    }
}

fn rgb((r, g, b): (u8, u8, u8)) -> Color {
    Color::rgb(r, g, b)
}

fn pct(value: f32) -> String {
    format!("{:.0}%", value * 100.0)
}

fn key(name: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("\u{2318}{name}")
    } else {
        format!("Ctrl+{name}")
    }
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What to call a background: a file by its file name, anything else by
/// the name it goes by in Lucerna.
fn background_name(path: &str) -> String {
    if lucerna_core::is_live(path) || path.contains(':') && path.contains("//") {
        crate::background_bar::media_name(path)
    } else {
        file_name(path)
    }
}

/// What a box of a stage layout shows, for the operator.
fn source_name(source: Option<&BoxContent>, this: &OperatorWindow, cx: &gpui::App) -> String {
    match source {
        None => "Your own words".into(),
        Some(BoxContent::Slide) => "What the audience sees".into(),
        Some(BoxContent::CurrentSlide) => "The live slide".into(),
        Some(BoxContent::NextSlide) => "The next slide".into(),
        Some(BoxContent::CurrentText { text_box: None }) => "Live words".into(),
        Some(BoxContent::CurrentText {
            text_box: Some(TextPick::Nth(at)),
        }) => format!("Live words: text box {}", at + 1),
        Some(BoxContent::CurrentText {
            text_box: Some(TextPick::Named(name)),
        }) => format!("Live words: {}", placeholder_name(name)),
        Some(BoxContent::Variable(name)) => name.clone(),
        Some(BoxContent::NextText { text_box: None }) => "Next words".into(),
        Some(BoxContent::NextText {
            text_box: Some(TextPick::Nth(at)),
        }) => format!("Next words: text box {}", at + 1),
        Some(BoxContent::NextText {
            text_box: Some(TextPick::Named(name)),
        }) => format!("Next words: {}", placeholder_name(name)),
        Some(BoxContent::Notes) => "Slide notes".into(),
        Some(BoxContent::Clock) => "Clock".into(),
        Some(BoxContent::ItemName) => "Name and slide number".into(),
        Some(BoxContent::AudienceStatus) => "Whether the screens are clear".into(),
        Some(BoxContent::Timers) => "All running timers".into(),
        Some(BoxContent::ScreenTimers) => "Timers on screen".into(),
        Some(BoxContent::Message) => "Messages to this screen".into(),
        Some(BoxContent::Timer(id)) => this
            .timers
            .read(cx)
            .list()
            .iter()
            .find(|t| t.id == *id)
            .map_or("A deleted timer".into(), |t| format!("Timer: {}", t.name)),
        Some(BoxContent::OutputCopy(id)) => this
            .outputs
            .read(cx)
            .list()
            .iter()
            .find(|o| o.id == *id)
            .map_or("A deleted output".into(), |o| format!("Output: {}", o.name)),
    }
}

/// What a placeholder is filled with, in words.
pub(crate) fn placeholder_name(name: &str) -> &str {
    match name {
        WORDS => "Words or verses",
        REFERENCE => "Bible reference",
        lucerna_core::CREDITS => "Song credits",
        other => other,
    }
}

/// How big a button of the toolbar is: small enough that all of them fit in
/// one row on a laptop.
const TOOL: f32 = 30.0;

fn tool(
    id: impl Into<SharedString>,
    name: &'static str,
    tip: impl Into<SharedString>,
    on: bool,
    enabled: bool,
) -> Stateful<Div> {
    icon_button(id, name, tip, on, enabled).size(px(TOOL))
}

const ENTRANCES: [EntranceKind; 6] = [
    EntranceKind::Fade,
    EntranceKind::Rise,
    EntranceKind::Drop,
    EntranceKind::FromLeft,
    EntranceKind::FromRight,
    EntranceKind::Wipe,
];

fn entrance_name(kind: EntranceKind) -> &'static str {
    match kind {
        EntranceKind::Fade => "Fade in",
        EntranceKind::Rise => "Rise",
        EntranceKind::Drop => "Drop",
        EntranceKind::FromLeft => "From the left",
        EntranceKind::FromRight => "From the right",
        EntranceKind::Wipe => "Wipe",
    }
}

/// A line of the panel: what it is, then its control.
fn line(label: impl Into<SharedString>, control: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .min_h(px(32.0))
        .child(
            div()
                .flex_none()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .child(label.into()),
        )
        .child(control)
}

/// A setting with an explanation behind an icon.
fn info_line(label: &'static str, tip: &'static str, control: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .min_h(px(32.0))
        .text_size(px(12.0))
        .child(div().text_color(theme::mist()).child(label))
        .child(crate::present::info(label, tip))
        .child(div().flex_1())
        .child(control)
}

fn part() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .px_4()
        .py_3()
        .border_t_1()
        .border_color(theme::line())
}

/// A [`tool`] that opens a menu, which its arrow says.
fn menu_tool(
    id: &'static str,
    name: &'static str,
    tip: &'static str,
    (on, open): (bool, bool),
    enabled: bool,
) -> Stateful<Div> {
    // The menu says it all once it is open.
    tool(id, name, if open { "" } else { tip }, on, enabled)
        .w(px(TOOL + 12.0))
        .gap(px(2.0))
        .child(icon(
            "chevron-down",
            11.0,
            if enabled {
                theme::mist()
            } else {
                theme::slate()
            },
        ))
}

/// A line between groups of tools.
fn divider() -> Div {
    div()
        .w(px(1.0))
        .h(px(26.0))
        .mx_1()
        .flex_none()
        .bg(theme::line_strong())
}

/// A tool that adds something: an icon over its name.
fn add_tool(id: &'static str, icon_name: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .gap(px(2.0))
        .px_2()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .text_size(px(11.0))
        .hover(|s| s.bg(theme::line()))
        .child(icon(icon_name, 18.0, theme::soft_white()))
        .child(label)
}

impl OperatorWindow {
    /// Whether a layout or overlay is being designed, whose boxes can show
    /// timers, the clock and so on.
    pub(crate) fn designing_layout(&self, cx: &gpui::App) -> bool {
        self.benching
            && matches!(
                self.work().read(cx).bench(),
                Some(Bench::Layout(_) | Bench::Overlay(_))
            )
    }

    /// Whether an overlay is being designed. It has no background.
    pub(crate) fn designing_overlay(&self, cx: &gpui::App) -> bool {
        self.benching && matches!(self.work().read(cx).bench(), Some(Bench::Overlay(_)))
    }

    /// Whether one design is being edited, without a strip of slides.
    pub(crate) fn designing_one(&self, cx: &gpui::App) -> bool {
        self.benching
            && matches!(
                self.work().read(cx).bench(),
                Some(Bench::Layout(_) | Bench::Template(_) | Bench::Overlay(_))
            )
    }

    /// The designer: toolbar, slide, strip, panel and status line.
    pub(crate) fn designer(&self, cx: &mut Context<Self>) -> Div {
        let (Some(design), Some(slide)) = (self.design.as_ref(), self.typed_slide(cx)) else {
            return div().p_4().child(detail("No slides yet."));
        };
        let one = self.designing_one(cx);
        let left = if one {
            0.0
        } else {
            self.dock_width(crate::docks::Dock::PrepareLeft, cx)
        };
        let room_w = f32::from(self.viewport.width) - left - PANEL - 64.0;
        // The top bar, header, toolbar, strip and status line.
        let taken = 52.0 + 52.0 + 54.0 + 30.0 + if one { 0.0 } else { STRIP + 48.0 };
        let room_h = f32::from(self.viewport.height) - taken - 40.0;
        let fitting = slide::fit(size(px(room_w.max(240.0)), px(room_h.max(135.0))));
        let zoom = self.ui.design_zoom.unwrap_or(1.0);
        let canvas = size(fitting.width * zoom, fitting.height * zoom);
        let (around, at) = self.place_canvas(&slide, canvas, (room_w + 64.0, room_h + 40.0));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.ribbon(&slide, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("design-room")
                                    .flex_1()
                                    .min_h_0()
                                    .bg(theme::midnight_navy())
                                    .overflow_scroll()
                                    .track_scroll(&self.ui.design_scroll)
                                    .child(
                                        div()
                                            .relative()
                                            .flex_none()
                                            .w(around.width)
                                            .h(around.height)
                                            .on_scroll(cx.listener(
                                                |this, e: &gpui::ScrollEvent, _, cx| {
                                                    if let Some(by) =
                                                        crate::slide_views::wheel_zoom(e, cx)
                                                    {
                                                        cx.stop_propagation();
                                                        this.zoom_design(Some(by), cx);
                                                    }
                                                },
                                            ))
                                            .child(
                                                div()
                                                    .absolute()
                                                    .left(at.x)
                                                    .top(at.y)
                                                    .child(self.design_canvas(&slide, canvas, cx)),
                                            )
                                            // What the screens show ends here,
                                            // whatever the colors are.
                                            .child(
                                                div()
                                                    .absolute()
                                                    .left(at.x - px(1.0))
                                                    .top(at.y - px(1.0))
                                                    .w(canvas.width + px(2.0))
                                                    .h(canvas.height + px(2.0))
                                                    .border_1()
                                                    .border_color(theme::mist()),
                                            ),
                                    ),
                            )
                            .children((!one).then(|| self.filmstrip(design.cursor, cx))),
                    )
                    .child(self.panel(&slide, cx)),
            )
            .child(self.status_line(&slide, cx))
    }

    /// Where the slide lies in what can be scrolled, and how large that is:
    /// at least the whole room, with place for what hangs over the slide's
    /// edges or is parked beside it. The middle of the room stays on the
    /// same spot of the slide when any of this changes.
    fn place_canvas(
        &self,
        slide: &Slide,
        canvas: gpui::Size<gpui::Pixels>,
        room: (f32, f32),
    ) -> (gpui::Size<gpui::Pixels>, gpui::Point<gpui::Pixels>) {
        let (width, height) = (f32::from(canvas.width), f32::from(canvas.height));
        let [left, top, right, bottom] = crate::slide_editor::spill(slide);
        let x = (left * width + 32.0).max((room.0 - width) / 2.0);
        let y = (top * height + 20.0).max((room.1 - height) / 2.0);
        let around = size(
            px((x + (1.0 + right) * width + 32.0).max(room.0)),
            px((y + (1.0 + bottom) * height + 20.0).max(room.1)),
        );
        let now = gpui::Bounds::new(gpui::point(px(x), px(y)), canvas);
        if let Some(was) = self.ui.design_place.replace(Some(now))
            && was != now
        {
            let scroll = &self.ui.design_scroll;
            let (at, seen) = (scroll.offset(), scroll.bounds().size);
            let keep = |at: gpui::Pixels, seen: gpui::Pixels, was: [gpui::Pixels; 2], now| {
                let [now_at, now_size]: [gpui::Pixels; 2] = now;
                let spot = (seen / 2.0 - at - was[0]) / was[1].max(px(1.0));
                (seen / 2.0 - now_at - now_size * spot).min(px(0.0))
            };
            scroll.set_offset(gpui::point(
                keep(
                    at.x,
                    seen.width,
                    [was.origin.x, was.size.width],
                    [now.origin.x, now.size.width],
                ),
                keep(
                    at.y,
                    seen.height,
                    [was.origin.y, was.size.height],
                    [now.origin.y, now.size.height],
                ),
            ));
        }
        (around, now.origin)
    }

    /// Makes the slide small enough to see everything that is beside it too.
    fn zoom_to_all(&mut self, cx: &mut Context<Self>) {
        let Some(slide) = self.design_slide(cx) else {
            return;
        };
        let Some(place) = self.ui.design_place.get() else {
            return;
        };
        let [left, top, right, bottom] = crate::slide_editor::spill(&slide);
        let room = self.ui.design_scroll.bounds().size;
        let was = self.ui.design_zoom.unwrap_or(1.0);
        let wide = (f32::from(room.width) - 64.0) / (1.0 + left + right);
        let high = (f32::from(room.height) - 40.0) / (1.0 + top + bottom);
        let by = (wide / f32::from(place.size.width)).min(high / f32::from(place.size.height));
        self.set_design_zoom(was, (was * by).clamp(0.25, 1.0), cx);
    }

    /// Makes the slide being designed larger or smaller around the middle
    /// of the room, or (`None`) as large as fits.
    pub(crate) fn zoom_design(&mut self, by: Option<f32>, cx: &mut Context<Self>) {
        let was = self.ui.design_zoom.unwrap_or(1.0);
        let now = by.map_or(1.0, |by| {
            crate::slide_views::step_zoom(was, by, (0.25, 8.0), &mut self.ui.zoom_turn)
        });
        self.set_design_zoom(was, now, cx);
    }

    fn set_design_zoom(&mut self, was: f32, now: f32, cx: &mut Context<Self>) {
        if now == was {
            return;
        }
        self.ui.design_zoom = (now != 1.0).then_some(now);
        cx.notify();
    }

    /// Makes the slide being designed `to` times as large as fits.
    fn zoom_design_to(&mut self, to: f32, cx: &mut Context<Self>) {
        let was = self.ui.design_zoom.unwrap_or(1.0);
        self.set_design_zoom(was, to, cx);
    }

    // The toolbar.

    fn ribbon(&self, s: &Slide, cx: &mut Context<Self>) -> Div {
        let design = self.design.as_ref().expect("open");
        let selected = design.selected.and_then(|i| s.elements.get(i));
        let text = selected.and_then(Element::text_box).cloned();
        let has_text = text.is_some();
        let look = text
            .as_ref()
            .map(|t| self.chosen_look(t, cx))
            .unwrap_or_default();
        let style = text.map(|t| t.style).unwrap_or_default();
        let picked = self.picked(cx);
        let some = !picked.is_empty();
        let groups: Vec<_> = picked.iter().map(|i| s.elements[*i].group).collect();
        let grouped =
            groups.first().is_some_and(Option::is_some) && groups.iter().all(|g| *g == groups[0]);
        let flag = |id: &'static str,
                    icon_name: &'static str,
                    tip: String,
                    on: bool,
                    run: fn(&mut Self, &mut Context<Self>),
                    cx: &mut Context<Self>| {
            tool(id, icon_name, tip, on && has_text, has_text).when(has_text, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| run(this, cx)))
            })
        };
        let bold = flag(
            "text-bold",
            "bold",
            format!("Bold ({})", key("B")),
            look.bold,
            Self::toggle_bold,
            cx,
        );
        let italic = flag(
            "text-italic",
            "italic",
            format!("Italic ({})", key("I")),
            look.italic,
            Self::toggle_italic,
            cx,
        );
        let underline = flag(
            "text-underline",
            "underline",
            format!("Underline ({})", key("U")),
            look.underline,
            Self::toggle_underline,
            cx,
        );
        let open = |id: &str| self.ui.menu.as_deref() == Some(id);
        let mut across = div().flex();
        for (at, name, tip) in [
            (HAlign::Left, "align-left", "Align left"),
            (HAlign::Center, "align-center", "Center"),
            (HAlign::Right, "align-right", "Align right"),
        ] {
            across = across.child(
                tool(format!("text-{name}"), name, tip, style.align == at, true).on_click(
                    cx.listener(move |this, _, _, cx| this.edit_text(cx, |t| t.style.align = at)),
                ),
            );
        }
        let mut up_down = div().flex();
        for (at, name, tip) in [
            (VAlign::Top, "align-start-horizontal", "Top of its box"),
            (
                VAlign::Middle,
                "align-center-horizontal",
                "Middle of its box",
            ),
            (VAlign::Bottom, "align-end-horizontal", "Bottom of its box"),
        ] {
            up_down = up_down.child(
                tool(format!("text-{name}"), name, tip, style.valign == at, true).on_click(
                    cx.listener(move |this, _, _, cx| this.edit_text(cx, |t| t.style.valign = at)),
                ),
            );
        }
        let text_align = div()
            .p_1()
            .flex()
            .flex_col()
            .gap_1()
            .child(across)
            .child(up_down)
            .into_any_element();
        let lists = [
            (ListKind::None, "No list"),
            (ListKind::Bullets, "Bullets"),
            (ListKind::Numbers, "Numbers"),
        ]
        .into_iter()
        .map(|(kind, name)| {
            choice(name, move |this: &mut Self, _, cx| {
                this.edit_text(cx, |t| t.style.list = kind)
            })
        })
        .collect();
        let arrange = self.arrange_menu(picked.len(), grouped, cx);
        let turns = [
            ("Right 90\u{00b0}", Some(90.0)),
            ("Left 90\u{00b0}", Some(-90.0)),
            ("Right 15\u{00b0}", Some(15.0)),
            ("Left 15\u{00b0}", Some(-15.0)),
            ("Upright", None),
        ]
        .into_iter()
        .map(|(name, by)| choice(name, move |this: &mut Self, _, cx| this.turn_picked(by, cx)))
        .collect();
        let live_picture = picked.iter().any(|i| {
            let source = s.elements[*i].source.as_ref();
            source.is_some_and(BoxContent::is_picture)
        });
        let zoom = self.ui.design_zoom;
        let zooms = std::iter::once(choice("Fit", |this: &mut Self, _, cx| {
            this.zoom_design(None, cx)
        }))
        .chain(std::iter::once(choice(
            "Fit with everything beside the slide",
            |this: &mut Self, _, cx| this.zoom_to_all(cx),
        )))
        .chain([0.5_f32, 0.75, 1.5, 2.0, 3.0, 4.0].map(|to| {
            choice(
                format!("{:.0}%", to * 100.0),
                move |this: &mut Self, _, cx| this.zoom_design_to(to, cx),
            )
        }))
        .collect();
        let shapes = [
            (ShapeKind::Rectangle, "Rectangle"),
            (ShapeKind::RoundedRectangle, "Rounded rectangle"),
            (ShapeKind::Ellipse, "Ellipse"),
            (ShapeKind::Line, "Line"),
        ]
        .into_iter()
        .map(|(kind, name)| choice(name, move |this: &mut Self, _, cx| this.add_shape(kind, cx)))
        .collect();
        div()
            .flex()
            .flex_none()
            .min_h(px(54.0))
            .flex_wrap()
            .items_center()
            .gap(px(2.0))
            .px_3()
            .py_1()
            .bg(theme::deep_navy())
            .border_b_1()
            .border_color(theme::line())
            // Tools don't take the keyboard from words being typed.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(
                tool(
                    "undo",
                    "undo-2",
                    format!("Undo ({})", key("Z")),
                    false,
                    !design.undo.is_empty(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.undo_redo(false, cx))),
            )
            .child(
                tool(
                    "redo",
                    "redo-2",
                    format!("Redo ({})", key("Y")),
                    false,
                    !design.redo.is_empty(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.undo_redo(true, cx))),
            )
            .child(divider())
            .child(add_tool("add-text", "type", "Text").on_click(cx.listener(
                |this, _, window, cx| {
                    this.commit_typing(cx);
                    this.add_element(
                        ElementKind::Text(TextBox::plain("New words")),
                        Rect {
                            x: 0.2,
                            y: 0.4,
                            width: 0.6,
                            height: 0.2,
                        },
                        cx,
                    );
                    if let Some(at) = this.design.as_ref().and_then(|d| d.selected) {
                        this.edit_words(at, None, window, cx);
                    }
                },
            )))
            .child(self.menu_under(
                "pictures",
                add_tool("add-picture", "image", "Picture"),
                vec![
                    choice("Picture file\u{2026}", |this: &mut Self, _, cx| {
                        this.add_picture(cx)
                    }),
                    choice("QR code", |this: &mut Self, window, cx| {
                        this.add_qr_code(window, cx)
                    }),
                ],
                cx,
            ))
            .child(self.menu_under(
                "shapes",
                add_tool("add-shape", "square", "Shape"),
                shapes,
                cx,
            ))
            .child(divider())
            .child(self.font_menu(&look, has_text, cx))
            .child(self.size_menu(&look, has_text, cx))
            .child(bold)
            .child(italic)
            .child(underline)
            .child(self.color_button(
                "words-color",
                HexTarget::Words,
                has_text.then_some(look.color),
                Some("Text color"),
                cx,
            ))
            .child(divider())
            .child(self.drop_under(
                "text-align",
                menu_tool(
                    "text-align-button",
                    match style.align {
                        HAlign::Left => "align-left",
                        HAlign::Center => "align-center",
                        HAlign::Right => "align-right",
                    },
                    "Align text in its box",
                    (false, open("text-align")),
                    has_text,
                ),
                has_text,
                text_align,
                cx,
            ))
            .child(self.menu_under(
                "text-list",
                menu_tool(
                    "text-list-button",
                    "list",
                    "Bullets or numbers. Tab makes a sub-bullet, Ctrl+Enter a new line without one",
                    (has_text && style.list != ListKind::None, open("text-list")),
                    has_text,
                ),
                lists,
                cx,
            ))
            .child(divider())
            .child(self.drop_under(
                "arrange",
                menu_tool(
                    "arrange-button",
                    "layers",
                    "Arrange: align, distribute, order and group",
                    (false, open("arrange")),
                    some,
                ),
                some,
                arrange,
                cx,
            ))
            .child(self.menu_under(
                "rotate",
                menu_tool(
                    "rotate-button",
                    "rotate-cw",
                    if live_picture {
                        "A box with the live screen in it can't be rotated"
                    } else {
                        "Rotate"
                    },
                    (false, open("rotate")),
                    some && !live_picture,
                ),
                if some && !live_picture {
                    turns
                } else {
                    Vec::new()
                },
                cx,
            ))
            .child(div().flex_1())
            .child(divider())
            .child(
                tool(
                    "zoom-out",
                    "zoom-out",
                    "Zoom out (Ctrl and the wheel)",
                    false,
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.zoom_design(Some(1.0 / crate::slide_views::ZOOM_STEP), cx)
                })),
            )
            .child(self.dropdown(
                "design-zoom",
                zoom.map_or("Fit".to_string(), |z| format!("{:.0}%", z * 100.0)),
                90.0,
                zooms,
                cx,
            ))
            .child(
                tool(
                    "zoom-in",
                    "zoom-in",
                    "Zoom in (Ctrl and the wheel)",
                    false,
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.zoom_design(Some(crate::slide_views::ZOOM_STEP), cx)
                })),
            )
    }

    /// Everything that places the `count` selected things: to the slide or
    /// each other, in front of or behind, and as a group.
    fn arrange_menu(&self, count: usize, grouped: bool, cx: &mut Context<Self>) -> AnyElement {
        let mut edges = div().flex();
        for (how, name, tip) in [
            (Align::Left, "align-start-vertical", "Left edges"),
            (Align::Center, "align-center-vertical", "Centers"),
            (Align::Right, "align-end-vertical", "Right edges"),
            (Align::Top, "align-start-horizontal", "Top edges"),
            (Align::Middle, "align-center-horizontal", "Middles"),
            (Align::Bottom, "align-end-horizontal", "Bottom edges"),
        ] {
            edges = edges.child(
                tool(format!("arrange-{name}"), name, tip, false, true).on_click(
                    cx.listener(move |this, _, _, cx| this.arrange(cx, |rects| align(rects, how))),
                ),
            );
        }
        let mut spread = div().flex();
        for (across, name, tip) in [
            (true, "align-horizontal-space-around", "Horizontally"),
            (false, "align-vertical-space-around", "Vertically"),
        ] {
            let can = count >= 3;
            let tip = if can {
                tip
            } else {
                "Select three or more things first (Shift+click)"
            };
            spread = spread.child(tool(format!("arrange-{name}"), name, tip, false, can).when(
                can,
                |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.arrange(cx, |rects| space_evenly(rects, across))
                    }))
                },
            ));
        }
        let order = div()
            .flex()
            .child(
                tool("to-front", "bring-to-front", "Bring to front", false, true)
                    .on_click(cx.listener(|this, _, _, cx| this.restack(None, true, cx))),
            )
            .child(
                tool("to-back", "send-to-back", "Send to back", false, true)
                    .on_click(cx.listener(|this, _, _, cx| this.restack(None, false, cx))),
            );
        let group = if grouped {
            tool("ungroup", "ungroup", "Ungroup", true, true)
                .on_click(cx.listener(|this, _, _, cx| this.ungroup_picked(cx)))
        } else {
            let can = count >= 2;
            tool(
                "group",
                "group",
                if can {
                    "Group"
                } else {
                    "Select two or more things first (Shift+click)"
                },
                false,
                can,
            )
            .when(can, |d| {
                d.on_click(cx.listener(|this, _, _, cx| this.group_picked(cx)))
            })
        };
        let part =
            |name: &'static str, tools: Div| div().child(detail(name)).child(tools.mt(px(2.0)));
        div()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .child(part(
                if count > 1 {
                    "Align to each other"
                } else {
                    "Align to the slide"
                },
                edges,
            ))
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(part("Distribute", spread))
                    .child(part("Order", order))
                    .child(part("Group", div().flex().child(group))),
            )
            .into_any_element()
    }

    /// A button that opens a list under it.
    fn menu_under(
        &self,
        id: &'static str,
        button: Stateful<Div>,
        choices: Vec<Choice>,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut list = div()
            .id(ElementId::Name(format!("list-{id}").into()))
            .min_w(px(150.0))
            .max_h(px(360.0))
            .scrolls_over(format!("list-{id}"));
        let usable = !choices.is_empty();
        for (n, (label, pick)) in choices.into_iter().enumerate() {
            list = list.child(
                div()
                    .id(n)
                    .px_2()
                    .py(px(6.0))
                    .rounded_sm()
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::line()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ui.menu = None;
                        pick(this, window, cx);
                        cx.notify();
                    }))
                    .child(label),
            );
        }
        self.drop_under(id, button, usable, list.into_any_element(), cx)
    }

    /// A button that opens `content` under it.
    fn drop_under(
        &self,
        id: &'static str,
        button: Stateful<Div>,
        usable: bool,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = usable && self.ui.menu.as_deref() == Some(id);
        let button = button.when(usable, |d| {
            d.on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_menu(id, cx);
            }))
        });
        let mut holder = div().relative().flex().flex_col().flex_none().child(button);
        if open {
            holder = holder.child(crate::ui::under(
                div()
                    .mt_1()
                    .p_1()
                    .rounded_md()
                    .bg(theme::raised())
                    .border_1()
                    .border_color(theme::line_strong())
                    .shadow_lg()
                    .occlude()
                    .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                        // The color's code is typed in a box
                        // inside; a click there isn't outside.
                        this.close_menu(cx)
                    }))
                    .child(content),
            ));
        }
        holder
    }

    fn font_menu(&self, look: &TextStyle, usable: bool, cx: &mut Context<Self>) -> Div {
        const APP_FONT: &str = "Inter";
        let shown = look.font.clone().unwrap_or_else(|| APP_FONT.into());
        if !usable {
            return div().w(px(104.0)).opacity(0.4).child(self.dropdown(
                "no-font",
                "Font",
                104.0,
                Vec::new(),
                cx,
            ));
        }
        let choices = std::iter::once(APP_FONT.to_string())
            .chain(self.font_names.iter().filter(|n| *n != APP_FONT).cloned())
            .map(|name| {
                let font = (name != APP_FONT).then(|| name.clone());
                choice(name, move |this: &mut Self, _, cx| {
                    let (whole, part) = (font.clone(), font.clone());
                    this.format_words(
                        cx,
                        move |s| s.font = whole.clone(),
                        move |f, _| f.font = part.clone(),
                    );
                })
            })
            .collect();
        div()
            .mr_1()
            .child(self.dropdown("font", shown, 104.0, choices, cx))
    }

    fn size_menu(&self, look: &TextStyle, usable: bool, cx: &mut Context<Self>) -> Div {
        if !usable {
            return div()
                .opacity(0.4)
                .child(self.dropdown("no-size", "", 76.0, Vec::new(), cx));
        }
        let choices = SIZES
            .into_iter()
            .map(|size| {
                choice(size.to_string(), move |this: &mut Self, _, cx| {
                    this.set_text_size(size as f32, cx)
                })
            })
            .collect();
        div().mr_1().child(self.dropdown(
            "text-size",
            format!("{:.0}", look.size * 1080.0),
            76.0,
            choices,
            cx,
        ))
    }

    pub(crate) fn set_text_size(&mut self, size: f32, cx: &mut Context<Self>) {
        let size = (size / 1080.0).clamp(0.008, 1.0);
        self.format_words(cx, |s| s.size = size, |f, _| f.size = Some(size));
    }

    fn look_now(&self, cx: &gpui::App) -> Option<TextStyle> {
        let at = self.design.as_ref()?.selected?;
        let slide = self.typed_slide(cx)?;
        Some(self.chosen_look(slide.elements.get(at)?.text_box()?, cx))
    }

    pub(crate) fn toggle_bold(&mut self, cx: &mut Context<Self>) {
        let on = !self.look_now(cx).unwrap_or_default().bold;
        self.format_words(cx, |s| s.bold = on, |f, _| f.bold = Some(on));
    }

    pub(crate) fn toggle_italic(&mut self, cx: &mut Context<Self>) {
        let on = !self.look_now(cx).unwrap_or_default().italic;
        self.format_words(cx, |s| s.italic = on, |f, _| f.italic = Some(on));
    }

    pub(crate) fn toggle_underline(&mut self, cx: &mut Context<Self>) {
        let on = !self.look_now(cx).unwrap_or_default().underline;
        self.format_words(cx, |s| s.underline = on, |f, _| f.underline = Some(on));
    }

    fn add_shape(&mut self, kind: ShapeKind, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let (bounds, color) = if kind == ShapeKind::Line {
            (
                Rect {
                    x: 0.3,
                    y: 0.49,
                    width: 0.4,
                    height: 0.02,
                },
                Color::WHITE,
            )
        } else {
            (
                Rect {
                    x: 0.3,
                    y: 0.3,
                    width: 0.4,
                    height: 0.4,
                },
                Color::rgb(0x1f, 0x5f, 0xa8),
            )
        };
        self.add_element(ElementKind::Shape(Shape::filled(kind, color)), bounds, cx);
    }

    /// A button showing a color, with the colors to choose from under it.
    fn color_button(
        &self,
        id: &'static str,
        target: HexTarget,
        current: Option<Color>,
        tip: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> Div {
        let usable = tip.is_none() || current.is_some();
        let shown = current.unwrap_or(Color {
            a: 0,
            ..Color::BLACK
        });
        let button = if let Some(tip) = tip {
            div()
                .id(id)
                .size(px(TOOL))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(1.0))
                .rounded_md()
                .when(self.ui.menu.as_deref() != Some(id), |d| {
                    d.tooltip(move |_, cx| tooltip_view(tip.into(), cx))
                })
                .when(usable, |d| {
                    d.cursor_pointer().hover(|s| s.bg(theme::line()))
                })
                .child(
                    div()
                        .text_size(px(14.0))
                        .line_height(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .when(!usable, |d| d.text_color(theme::slate()))
                        .child("A"),
                )
                .child(
                    div()
                        .w(px(18.0))
                        .h(px(4.0))
                        .rounded_sm()
                        .bg(slide::hsla(shown)),
                )
        } else {
            div()
                .id(id)
                .h(px(30.0))
                .w(px(120.0))
                .px_2()
                .flex()
                .items_center()
                .gap_2()
                .rounded_md()
                .border_1()
                .border_color(theme::line_strong())
                .bg(theme::raised())
                .cursor_pointer()
                .hover(|s| s.border_color(theme::mist()))
                .text_size(px(12.0))
                .child(
                    div()
                        .size(px(16.0))
                        .rounded_sm()
                        .border_1()
                        .border_color(theme::mist())
                        .bg(slide::hsla(shown)),
                )
                .child(match current {
                    Some(c) => c.to_hex(),
                    None => "None".into(),
                })
        };
        let mut grid = div().w(px(232.0)).p_1().flex().flex_wrap().gap(px(4.0));
        for (n, color) in COLORS.into_iter().map(rgb).enumerate() {
            let on = current == Some(color);
            grid = grid.child(
                div()
                    .id(n)
                    .size(px(24.0))
                    .rounded_sm()
                    .border_2()
                    .border_color(if on {
                        theme::preview_blue()
                    } else {
                        theme::line_strong()
                    })
                    .bg(slide::hsla(color))
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme::soft_white()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui.menu = None;
                        this.apply_color(target, Some(color), cx);
                    })),
            );
        }
        let none = matches!(
            target,
            HexTarget::Slide
                | HexTarget::ShapeInside
                | HexTarget::ShapeEdge
                | HexTarget::BoxFill
                | HexTarget::BoxBorder
                | HexTarget::Outline
        );
        let content = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(grid)
            .child(
                div()
                    .px_1()
                    .pb_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.0))
                    .child(div().text_color(theme::mist()).child("Code"))
                    .child(self.boxed_field(
                        Field::ColorCode(target),
                        &current.map(Color::to_hex).unwrap_or_default(),
                        "#ffffff",
                        cx,
                    ))
                    .child(div().flex_1())
                    .children(none.then(|| {
                        crate::ui::pill(format!("{id}-none"), "No color", current.is_none())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.ui.menu = None;
                                this.apply_color(target, None, cx);
                            }))
                    })),
            )
            .into_any_element();
        self.drop_under(id, button, usable, content, cx)
    }

    // The strip of slides.

    fn filmstrip(&self, at: Cursor, cx: &mut Context<Self>) -> Div {
        let Some(item) = self.design_item(cx) else {
            return div();
        };
        let song = item.song.is_some();
        let thumb = size(px(STRIP * slide::ASPECT), px(STRIP));
        let mut row = div()
            .id("slide-strip")
            .flex_1()
            .min_w_0()
            .flex()
            .gap_2()
            .px_3()
            .py_2()
            .overflow_x_scroll()
            .track_scroll(&self.ui.strip_scroll);
        for (n, s) in item.slides.iter().enumerate() {
            let backdrop = self.slide_backdrop(s, cx);
            let cursor = Cursor::new(at.item, n);
            let on = n == at.slide;
            let label = if song {
                item.slide_label(n)
            } else {
                String::new()
            };
            let ghost = format!("Slide {}", n + 1);
            row = row.child(
                div()
                    .id(ElementId::Name(format!("strip-{n}").into()))
                    .flex()
                    .flex_none()
                    .flex_col()
                    .gap(px(2.0))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commit_typing(cx);
                        this.open_design(cursor, cx);
                    }))
                    .drag_over::<MediaDrag>(|s, _, _, _| s.opacity(0.6))
                    .on_drop(cx.listener(move |this, drag: &MediaDrag, _, cx| {
                        this.open_design(cursor, cx);
                        this.drop_media(&drag.path, false, cx);
                    }))
                    .drag_over::<TemplateDrag>(|s, _, _, _| s.opacity(0.6))
                    .on_drop(cx.listener(move |this, drag: &TemplateDrag, _, cx| {
                        this.commit_typing(cx);
                        this.open_design(cursor, cx);
                        this.use_template(&drag.0, false, cx);
                    }))
                    .when(!song, |d| {
                        d.on_drag(SlideDrag(n), move |_, _, _, cx| {
                            let ghost = ghost.clone();
                            cx.new(|_| Ghost(ghost))
                        })
                        .drag_over::<SlideDrag>(|s, _, _, _| s.opacity(0.6))
                        .on_drop(cx.listener(
                            move |this, drag: &SlideDrag, _, cx| {
                                let from = drag.0;
                                let item = at.item;
                                this.undoable(cx, |d, cx| d.move_slide(item, from, n, cx));
                                this.open_design(cursor, cx);
                            },
                        ))
                    })
                    .child(
                        div()
                            .p(px(2.0))
                            .rounded_md()
                            .border_2()
                            .border_color(if on {
                                theme::preview_blue()
                            } else {
                                gpui::transparent_black()
                            })
                            .child(
                                slide::canvas_with_video(&s.elements, s.fill, backdrop, thumb)
                                    .rounded_sm()
                                    .child(
                                        crate::slide_views::slide_marks(s)
                                            .absolute()
                                            .bottom(px(2.0))
                                            .right(px(2.0)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .px_1()
                            .w(px(STRIP * slide::ASPECT))
                            .flex()
                            .gap_1()
                            .text_size(px(11.0))
                            .child(format!("{}", n + 1))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(theme::part_color(&label))
                                    .child(label),
                            ),
                    ),
            );
        }
        let tools = if song {
            div().child(
                icon_button("strip-add", "plus", "Add a part", false, true).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let count = this.design_item(cx).map_or(0, |i| i.slides.len());
                        this.undoable(cx, |d, cx| d.song_add_part(at.item, cx));
                        this.open_design(Cursor::new(at.item, count), cx);
                    },
                )),
            )
        } else {
            let many = item.slides.len() > 1;
            div()
                .child(
                    icon_button(
                        "strip-add",
                        "plus",
                        "Add a slide after this one",
                        false,
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commit_typing(cx);
                        this.undoable(cx, |d, cx| d.add_slide(at, false, cx));
                        this.open_design(Cursor::new(at.item, at.slide + 1), cx);
                    })),
                )
                .child(
                    icon_button("strip-copy", "copy", "Duplicate this slide", false, true)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.commit_typing(cx);
                            this.undoable(cx, |d, cx| d.add_slide(at, true, cx));
                            this.open_design(Cursor::new(at.item, at.slide + 1), cx);
                        })),
                )
                .child(
                    icon_button("strip-delete", "trash-2", "Delete this slide", false, many).when(
                        many,
                        |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                this.undoable(cx, |d, cx| d.delete_slide(at, cx));
                                let last = this.design_item(cx).map_or(1, |i| i.slides.len()) - 1;
                                this.open_design(Cursor::new(at.item, at.slide.min(last)), cx);
                            }))
                        },
                    ),
                )
        };
        div()
            .h(px(STRIP + 48.0))
            .flex_none()
            .flex()
            .items_center()
            .bg(theme::deep_navy())
            .border_t_1()
            .border_color(theme::line())
            .child(self.strip_arrow(false, cx))
            .child(row)
            .child(self.strip_arrow(true, cx))
            .child(
                tools
                    .flex()
                    .flex_none()
                    .px_2()
                    .border_l_1()
                    .border_color(theme::line()),
            )
    }

    /// Moves the strip along by most of its width. It is dim at the end.
    fn strip_arrow(&self, on: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let scroll = &self.ui.strip_scroll;
        let (at, end) = (scroll.offset().x, -scroll.max_offset().x);
        let more = if on { at > end } else { at < px(0.0) };
        let (id, name, tip) = if on {
            ("strip-right", "chevron-right", "More slides")
        } else {
            ("strip-left", "chevron-left", "The slides before")
        };
        icon_button(id, name, tip, false, more)
            .w(px(24.0))
            .h_full()
            .on_click(cx.listener(move |this, _, _, cx| {
                let scroll = &this.ui.strip_scroll;
                let by = scroll.bounds().size.width * 0.8;
                let at = scroll.offset().x + if on { -by } else { by };
                scroll.set_offset(gpui::point(
                    at.clamp(-scroll.max_offset().x, px(0.0)),
                    px(0.0),
                ));
                cx.notify();
            }))
    }

    /// What the operator can do now, and the snapping switch.
    fn status_line(&self, s: &Slide, cx: &mut Context<Self>) -> Div {
        let design = self.design.as_ref().expect("open");
        let one = design.selected.and_then(|i| s.elements.get(i));
        let hint = if design.editing_words.is_some() {
            if self.chosen_words(cx).is_some() {
                "The toolbar changes the selected words."
            } else {
                "The toolbar changes the whole text box. Select words to change only those."
            }
        } else if design.chosen.is_some() {
            "The toolbar changes the selected words. Click the box to change all of it."
        } else {
            match one {
                Some(e) if e.locked => "This layer is locked. Unlock it in the list to move it.",
                Some(e) if e.words().is_some() && e.source.is_none() => {
                    "The toolbar changes the whole text box. Click in it to type, drag to move it."
                }
                Some(_) => {
                    "Drag to move it, a corner to resize it, or the round knob to rotate it. Arrow keys \
                     move it a little."
                }
                None => "Click something on the slide to change it. Click in a text box to type.",
            }
        };
        let snapping = !self.no_snapping;
        div()
            .h(px(30.0))
            .flex_none()
            .flex()
            .items_center()
            .gap_4()
            .px_4()
            .bg(theme::deep_navy())
            .border_t_1()
            .border_color(theme::line())
            .child(detail(hint).flex_1().min_w_0().truncate())
            .child(
                div()
                    .id("snapping")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .tooltip(|_, cx| {
                        tooltip_view(
                            "Things stick to the slide's middle and edges and to each other while \
                             you drag. Hold Alt to do the opposite for one drag."
                                .into(),
                            cx,
                        )
                    })
                    .text_size(px(12.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.no_snapping = !this.no_snapping;
                        cx.notify();
                    }))
                    .child(icon(
                        "magnet",
                        14.0,
                        if snapping {
                            theme::warm_gold()
                        } else {
                            theme::slate()
                        },
                    ))
                    .child(if snapping {
                        "Snapping on"
                    } else {
                        "Snapping off"
                    }),
            )
    }

    // The panel.

    fn panel(&self, s: &Slide, cx: &mut Context<Self>) -> Stateful<Div> {
        let design = self.design.as_ref().expect("open");
        let picked = self.picked(cx);
        let mut panel = div()
            .id("design-panel")
            .w(px(PANEL))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme::deep_navy())
            .border_l_1()
            .border_color(theme::line())
            .scrolls("design-panel")
            .child(self.layers(s, &picked, cx));
        let selected = design
            .selected
            .filter(|_| picked.len() < 2)
            .and_then(|i| s.elements.get(i));
        panel = if picked.len() > 1 {
            panel.child(
                part()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(heading(format!("{} things selected", picked.len())))
                    .child(crate::present::info(
                        "several-info",
                        "Use the toolbar to align, distribute or group them. Drag any of them to \
                         move them all.",
                    )),
            )
        } else if let Some(element) = selected {
            panel.child(self.element_settings(element, cx))
        } else {
            panel.child(self.background_settings(s, cx))
        };
        if !self.designing_one(cx) {
            panel = panel
                .child(self.transition(s, cx))
                .child(self.slide_start(s, cx))
                .child(self.slide_notes(cx));
        }
        panel
    }

    /// Everything on the slide, the front one first, with the background at
    /// the bottom. Click to select, drag to change what is in front.
    fn layers(&self, s: &Slide, picked: &[usize], cx: &mut Context<Self>) -> Div {
        let row = |id: String, on: bool| {
            div()
                .id(ElementId::Name(id.clone().into()))
                .group(id)
                .flex()
                .items_center()
                .gap_2()
                .h(px(30.0))
                .px_1()
                .rounded_md()
                .border_1()
                .border_color(gpui::transparent_black())
                .text_size(px(13.0))
                .cursor_pointer()
                .when(on, |d| d.bg(theme::selected()))
                .when(!on, |d| d.hover(|d| d.bg(theme::raised())))
        };
        let small = |id: String, icon_name: &'static str, tip: &'static str, strong: bool| {
            div()
                .id(ElementId::Name(id.into()))
                .size(px(24.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .hover(|s| s.bg(theme::line()))
                .tooltip(move |_, cx| tooltip_view(tip.into(), cx))
                .child(icon(
                    icon_name,
                    15.0,
                    if strong {
                        theme::soft_white()
                    } else {
                        theme::slate()
                    },
                ))
        };
        let mut list = div().flex().flex_col().gap(px(2.0));
        for (i, e) in s.elements.iter().enumerate().rev() {
            let (icon_name, name) = match &e.kind {
                _ if e.source.is_some() => {
                    let icon = match e.source {
                        Some(BoxContent::Variable(_)) => "variable",
                        _ => "monitor",
                    };
                    (icon, source_name(e.source.as_ref(), self, cx))
                }
                ElementKind::Text(t) => {
                    let words: String = t.text().replace('\n', " ").chars().take(40).collect();
                    let name = match &e.slot {
                        Some(Slot::Placeholder(name)) => placeholder_name(name).to_string(),
                        _ if words.trim().is_empty() => "Empty text box".to_string(),
                        _ => words,
                    };
                    ("type", name)
                }
                ElementKind::Picture(p) => match lucerna_core::qr_text(&p.path) {
                    Some(text) => ("qr-code", format!("QR code: {text}")),
                    None => ("image", file_name(&p.path)),
                },
                ElementKind::Shape(shape) => match shape.kind {
                    ShapeKind::Rectangle => ("square", "Rectangle".to_string()),
                    ShapeKind::RoundedRectangle => ("square", "Rounded rectangle".to_string()),
                    ShapeKind::Ellipse => ("circle", "Ellipse".to_string()),
                    ShapeKind::Line => ("slash", "Line".to_string()),
                },
            };
            // The operator's own name goes first; the tooltip says what it is.
            let (name, full) = match e.name.as_str() {
                "" => (name.clone(), name),
                own => (own.to_string(), format!("{own}: {name}")),
            };
            let full = format!("{full}\nDouble-click to rename it");
            let ghost = name.clone();
            let typing = self.ui.field == Some(Field::LayerName(i));
            let (typed, conditional) = (name.clone(), e.show_when.is_some());
            let id = format!("layer-{i}");
            let locked = e.locked;
            list = list.child(
                row(id.clone(), picked.contains(&i))
                    .tooltip(move |_, cx| tooltip_view(full.clone(), cx))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                        this.commit_typing(cx);
                        this.select(Some(i), cx);
                        if e.click_count() >= 2 {
                            this.edit_field(Field::LayerName(i), &typed, window, cx);
                        }
                    }))
                    .on_drag(LayerDrag(i), move |_, _, _, cx| {
                        let ghost = ghost.clone();
                        cx.new(|_| Ghost(ghost))
                    })
                    .drag_over::<LayerDrag>(|d, _, _, _| d.border_color(theme::preview_blue()))
                    .on_drop(cx.listener(move |this, drag: &LayerDrag, _, cx| {
                        this.move_layer(drag.0, i, cx)
                    }))
                    .child(
                        div()
                            .cursor_grab()
                            .child(icon("grip-vertical", 14.0, theme::slate())),
                    )
                    .child(icon(icon_name, 15.0, theme::mist()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when(e.hidden, |d| d.text_color(theme::slate()))
                            .map(|d| match typing {
                                true => d.child(self.field_editor.clone()),
                                false => d.child(name),
                            }),
                    )
                    .children(conditional.then(|| icon("git-branch", 13.0, theme::soft_gold())))
                    .child(
                        div()
                            .when(!locked, |d| d.invisible().group_hover(id, |s| s.visible()))
                            .child(
                                small(
                                    format!("layer-lock-{i}"),
                                    if locked { "lock" } else { "lock-open" },
                                    if locked {
                                        "Locked: click to unlock"
                                    } else {
                                        "Lock it in place"
                                    },
                                    locked,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.design_edit(cx, |s, _| {
                                            s.elements[i].locked = !s.elements[i].locked
                                        })
                                    },
                                )),
                            ),
                    )
                    .child(
                        small(
                            format!("layer-eye-{i}"),
                            if e.hidden { "eye-off" } else { "eye" },
                            if e.hidden { "Show it" } else { "Hide it" },
                            !e.hidden,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.design_edit(cx, |s, _| {
                                s.elements[i].hidden = !s.elements[i].hidden
                            })
                        })),
                    )
                    .child(
                        small(
                            format!("layer-delete-{i}"),
                            "trash-2",
                            "Delete it (Ctrl+Z brings it back)",
                            false,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.commit_typing(cx);
                            this.select(Some(i), cx);
                            this.delete_selected(cx);
                        })),
                    ),
            );
        }
        if self.designing_overlay(cx) {
            return div()
                .flex()
                .flex_col()
                .gap_2()
                .px_4()
                .py_3()
                .child(heading("Layers"))
                .child(list);
        }
        let (icon_name, about, name) = match (&s.background, s.fill) {
            (Some(media), _) if crate::media::is_image(&media.path) => {
                ("image", "Background picture", file_name(&media.path))
            }
            (Some(media), _) if lucerna_media::is_lyric_video(&media.path) => (
                crate::background_bar::file_icon(&media.path),
                "Background lyric video",
                crate::background_bar::media_name(&media.path),
            ),
            (Some(media), _) => (
                crate::background_bar::file_icon(&media.path),
                "Background",
                background_name(&media.path),
            ),
            (None, Some(Fill::Gradient { .. })) => ("palette", "Background", "Blend".into()),
            (None, Some(Fill::Color(_))) => ("palette", "Background", "Color".into()),
            (None, None) => ("palette", "Background", "Black".into()),
        };
        let full = name.clone();
        list = list.child(
            row("layer-background".into(), picked.is_empty())
                .h(px(40.0))
                .tooltip(move |_, cx| tooltip_view(full.clone(), cx))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.commit_typing(cx);
                    this.select(None, cx)
                }))
                .drag_over::<MediaDrag>(|d, _, _, _| d.border_color(theme::preview_blue()))
                .on_drop(cx.listener(|this, drag: &MediaDrag, _, cx| {
                    this.drop_media(&drag.path, true, cx)
                }))
                .child(div().w(px(14.0)))
                .child(icon(icon_name, 15.0, theme::mist()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme::mist())
                                .child(about),
                        )
                        .child(div().truncate().child(name)),
                )
                .children(s.background.is_some().then(|| {
                    small(
                        "background-remove".into(),
                        "x",
                        "Take the video or picture away",
                        true,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.design_edit(cx, |s, _| s.background = None)
                    }))
                })),
        );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .py_3()
            .child(heading("Layers"))
            .child(list)
    }

    fn element_settings(&self, e: &Element, cx: &mut Context<Self>) -> Div {
        let layout = self.designing_layout(cx);
        let title = match &e.kind {
            ElementKind::Text(_) => "Text box",
            ElementKind::Picture(p) if lucerna_core::qr_text(&p.path).is_some() => "QR code",
            ElementKind::Picture(_) => "Picture",
            ElementKind::Shape(_) => "Shape",
        };
        let mut panel = part().child(
            div()
                .flex()
                .items_center()
                .child(heading(title).flex_1())
                .child(
                    icon_button(
                        "duplicate",
                        "copy",
                        format!("Duplicate ({})", key("D")),
                        false,
                        true,
                    )
                    .size(px(28.0))
                    .on_click(cx.listener(|this, _, _, cx| this.duplicate_selected(cx))),
                )
                .child(
                    icon_button("delete", "trash-2", "Delete (Del)", false, true)
                        .size(px(28.0))
                        .on_click(cx.listener(|this, _, _, cx| this.delete_selected(cx))),
                ),
        );
        // A box that slides fill in with their words can't show others.
        let placeholder = !layout && matches!(e.slot, Some(Slot::Placeholder(_)));
        if e.text_box().is_some() && !placeholder {
            panel = panel.child(line(
                "Shows",
                self.dropdown(
                    "box-source",
                    source_name(e.source.as_ref(), self, cx),
                    168.0,
                    self.source_choices(cx),
                    cx,
                ),
            ));
        }
        if !layout && e.source.is_none() {
            panel = panel.children(self.placeholder_line(e, cx));
        }
        panel = self.condition_settings(panel, e, cx);
        panel = match &e.kind {
            ElementKind::Text(text) if !e.source.as_ref().is_some_and(BoxContent::is_picture) => {
                self.text_settings(panel, text, e.slot.is_none() && e.source.is_none(), cx)
            }
            ElementKind::Text(_) => panel,
            ElementKind::Picture(p) => self.picture_settings(panel, p, cx),
            ElementKind::Shape(shape) => self.shape_settings(panel, shape, cx),
        };
        if !layout {
            panel = panel.child(self.entrance_settings(e, cx));
        }
        let b = e.bounds;
        let turns = !e.source.as_ref().is_some_and(BoxContent::is_picture);
        let place = |label: &'static str,
                     id: &'static str,
                     value: f32,
                     which: fn(&mut Rect, f32),
                     cx: &mut Context<Self>| {
            line(
                label,
                self.stepper(
                    id,
                    (value * 100.0, 1.0),
                    percent_of(value),
                    cx,
                    move |this, to, cx| {
                        this.edit_selected(cx, |e| which(&mut e.bounds, to / 100.0))
                    },
                ),
            )
        };
        panel
            .child(place("Left", "place-left", b.x, |b, to| b.x = to, cx))
            .child(place("Top", "place-top", b.y, |b, to| b.y = to, cx))
            .child(place(
                "Width",
                "place-width",
                b.width,
                |b, to| b.width = to.max(0.01),
                cx,
            ))
            .child(place(
                "Height",
                "place-height",
                b.height,
                |b, to| b.height = to.max(0.01),
                cx,
            ))
            .children(turns.then(|| {
                line(
                    "Rotate",
                    self.stepper(
                        "place-turn",
                        (e.turn, 1.0),
                        format!("{}\u{00b0}", e.turn),
                        cx,
                        |this, to, cx| this.edit_selected(cx, |e| e.set_turn(to)),
                    ),
                )
            }))
    }

    /// The names of the text boxes that slides and templates have, for a
    /// layout to pick one: those every template knows first.
    fn text_box_names(&self, cx: &gpui::App) -> Vec<String> {
        let document = self.document.read(cx);
        let slides = document
            .presentation()
            .items
            .iter()
            .flat_map(|i| &i.slides)
            .chain(document.templates().iter().map(|t| &t.slide));
        let mut found: std::collections::BTreeSet<&str> = slides
            .flat_map(|s| &s.elements)
            .filter(|e| e.text_box().is_some() && e.source.is_none())
            .filter_map(Element::label)
            .collect();
        let known = [WORDS, "Title", REFERENCE, lucerna_core::CREDITS];
        for name in known {
            found.remove(name);
        }
        known.into_iter().chain(found).map(str::to_string).collect()
    }

    /// Every variable: the operator's, then Lucerna's own.
    fn variable_names(&self, cx: &gpui::App) -> Vec<String> {
        let own: Vec<String> = crate::variables::own(self.settings.read(cx).get())
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        let variables = &self.live.read(cx).snapshot().variables;
        let mut names: Vec<String> = variables
            .keys()
            .filter(|n| !own.contains(n))
            .cloned()
            .collect();
        names.extend(own);
        names
    }

    /// What a box can show besides its own words. On a slide that is only a
    /// variable.
    fn sources(&self, cx: &gpui::App) -> Vec<BoxContent> {
        let variables = self
            .variable_names(cx)
            .into_iter()
            .map(BoxContent::Variable);
        if !self.designing_layout(cx) {
            return variables.collect();
        }
        let mut sources = vec![
            BoxContent::CurrentText { text_box: None },
            BoxContent::NextText { text_box: None },
            BoxContent::CurrentSlide,
            BoxContent::NextSlide,
            BoxContent::Slide,
            BoxContent::Notes,
            BoxContent::ItemName,
            BoxContent::AudienceStatus,
            BoxContent::Clock,
            BoxContent::Timers,
            BoxContent::Message,
        ];
        let timers = self.timers.read(cx).list();
        sources.extend(timers.iter().map(|t| BoxContent::Timer(t.id)));
        let outputs = self.outputs.read(cx).list();
        sources.extend(outputs.iter().map(|o| BoxContent::OutputCopy(o.id)));
        let names = self.text_box_names(cx);
        let pick = |name: &String| Some(TextPick::Named(name.clone()));
        sources.extend(
            names
                .iter()
                .map(|n| BoxContent::CurrentText { text_box: pick(n) }),
        );
        sources.extend(
            names
                .iter()
                .map(|n| BoxContent::NextText { text_box: pick(n) }),
        );
        sources.extend(variables);
        sources
    }

    /// The choices for what a box shows.
    fn source_choices(&self, cx: &mut Context<Self>) -> Vec<Choice> {
        std::iter::once(None)
            .chain(self.sources(cx).into_iter().map(Some))
            .map(|source| {
                let name = match &source {
                    Some(BoxContent::Variable(name)) => format!("Variable: {name}"),
                    source => source_name(source.as_ref(), self, cx),
                };
                choice(name, move |this: &mut Self, _, cx| {
                    let source = source.clone();
                    this.edit_selected(cx, |e| e.set_source(source))
                })
            })
            .collect()
    }

    /// When the element shows.
    fn condition_settings(&self, mut panel: Div, e: &Element, cx: &mut Context<Self>) -> Div {
        let set = |to: Option<Condition>| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                let to = to.clone();
                this.edit_selected(cx, |e| e.show_when = to)
            }
        };
        let own = e.text_box().is_some();
        let mut choices = vec![choice("Always", set(None))];
        if own {
            choices.push(choice(
                "When this box isn\u{2019}t empty",
                set(Some(Condition::FILLED)),
            ));
        }
        for of in self.sources(cx) {
            // A picture of a slide or a screen has no words to go by.
            if of.is_picture() || of == BoxContent::Clock {
                continue;
            }
            let name = format!("Depends on: {}", source_name(Some(&of), self, cx));
            let of = Some(of);
            choices.push(choice(
                name,
                set(Some(Condition {
                    of,
                    test: Test::Filled,
                })),
            ));
        }
        let now = match &e.show_when {
            None => "Always".to_string(),
            Some(Condition { of: None, .. }) => "When not empty".into(),
            Some(Condition { of, .. }) => source_name(of.as_ref(), self, cx),
        };
        panel = panel.child(info_line(
            "Visible",
            "When this shows on the screens: always, only while its own words aren\u{2019}t \
                 empty, or depending on something else, such as a variable. Here in the designer \
                 it always shows.",
            self.dropdown("show-when", now, 168.0, choices, cx),
        ));
        let Some(Condition { of: Some(of), test }) = &e.show_when else {
            return panel;
        };
        let name = |test: &Test| match test {
            Test::Filled => "isn\u{2019}t empty",
            Test::Empty => "is empty",
            Test::Is(_) => "is",
            Test::IsNot(_) => "is not",
        };
        let value = match test {
            Test::Is(value) | Test::IsNot(value) => value.clone(),
            _ => String::new(),
        };
        let tests = [
            Test::Filled,
            Test::Empty,
            Test::Is(value.clone()),
            Test::IsNot(value.clone()),
        ];
        let choices = tests
            .into_iter()
            .map(|test| {
                let label = name(&test);
                let of = Some(of.clone());
                choice(label, set(Some(Condition { of, test })))
            })
            .collect();
        panel = panel.child(line(
            "If it",
            self.dropdown("show-test", name(test), 168.0, choices, cx),
        ));
        if matches!(test, Test::Is(_) | Test::IsNot(_)) {
            panel = panel.child(line(
                "",
                div().w(px(168.0)).flex().child(self.boxed_field(
                    Field::ShowValue,
                    &value,
                    "Type the words",
                    cx,
                )),
            ));
        }
        panel
    }

    /// Whether the box is a placeholder, and which.
    fn placeholder_line(&self, e: &Element, cx: &mut Context<Self>) -> Option<Div> {
        let names: &[&'static str] = match &e.kind {
            ElementKind::Text(_) => &[WORDS, "Title", REFERENCE, lucerna_core::CREDITS],
            ElementKind::Picture(_) => &["Picture"],
            ElementKind::Shape(_) => return None,
        };
        let now = match &e.slot {
            Some(Slot::Placeholder(name)) => placeholder_name(name).to_string(),
            _ => "No".to_string(),
        };
        let mut choices = vec![choice("No", |this: &mut Self, _, cx| {
            this.edit_selected(cx, |e| e.slot = None)
        })];
        for name in names {
            choices.push(choice(
                placeholder_name(name),
                move |this: &mut Self, _, cx| {
                    this.edit_selected(cx, |e| e.slot = Some(Slot::Placeholder((*name).into())))
                },
            ));
        }
        Some(info_line(
            "Placeholder",
            "In a template, a placeholder is a box each slide fills with its own words or picture. \
             For Bible verses, make one box Words or verses and another Bible reference. Everything \
             else looks the same on every slide.",
            self.dropdown("placeholder", now, 150.0, choices, cx),
        ))
    }

    /// How the element comes in when the slide is shown.
    fn entrance_settings(&self, element: &Element, cx: &mut Context<Self>) -> Div {
        let shown = element
            .entrance
            .map_or("At once", |e| entrance_name(e.kind));
        let mut choices = vec![choice("At once", |this: &mut Self, _, cx| {
            this.edit_selected(cx, |e| e.entrance = None)
        })];
        choices.extend(ENTRANCES.into_iter().map(|kind| {
            choice(entrance_name(kind), move |this: &mut Self, _, cx| {
                this.edit_selected(cx, |e| {
                    e.entrance = Some(Entrance {
                        kind,
                        ..e.entrance.unwrap_or_default()
                    })
                });
                this.play_entrances(cx);
            })
        }));
        let mut col = div().flex().flex_col().gap_2().child(line(
            "Comes in",
            self.dropdown("entrance", shown, 128.0, choices, cx),
        ));
        if let Some(e) = element.entrance {
            let seconds = |ms: u32| format!("{:.1} s", f64::from(ms) / 1000.0);
            col = col
                .child(line(
                    "Takes",
                    self.stepper(
                        "entrance-ms",
                        secs(e.ms),
                        seconds(e.ms),
                        cx,
                        |this, to, cx| {
                            this.edit_selected(cx, |e| {
                                if let Some(e) = &mut e.entrance {
                                    e.ms = (to * 1000.0).round().clamp(100.0, 10_000.0) as u32;
                                }
                            })
                        },
                    ),
                ))
                .child(line(
                    "Waits",
                    self.stepper(
                        "entrance-delay",
                        secs(e.delay_ms),
                        seconds(e.delay_ms),
                        cx,
                        |this, to, cx| {
                            this.edit_selected(cx, |e| {
                                if let Some(e) = &mut e.entrance {
                                    e.delay_ms = (to * 1000.0).round().clamp(0.0, 60_000.0) as u32;
                                }
                            })
                        },
                    ),
                ))
                .child(
                    crate::ui::push_button("entrance-play", Some("play"), "Try it", false)
                        .on_click(cx.listener(|this, _, _, cx| this.play_entrances(cx))),
                );
        }
        col
    }

    /// Plays how the slide comes in, on the canvas.
    fn play_entrances(&mut self, cx: &mut Context<Self>) {
        let Some(slide) = self.design_slide(cx) else {
            return;
        };
        let end = slide
            .elements
            .iter()
            .filter_map(|e| e.entrance.map(|e| e.end()))
            .max()
            .unwrap_or(0);
        let started = std::time::Instant::now();
        self.ui.trying = Some(started);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(16))
                    .await;
                let going = this.update(cx, |this, cx| {
                    cx.notify();
                    if this.ui.trying != Some(started) {
                        return false;
                    }
                    let going = started.elapsed().as_millis() < u128::from(end);
                    if !going {
                        this.ui.trying = None;
                    }
                    going
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Where the tabs in a text box go.
    fn tab_settings(&self, style: &TextStyle, cx: &mut Context<Self>) -> Div {
        const MOST: usize = 8;
        let by_hand = !style.tabs.is_empty();
        let choices = vec![
            choice("Automatic", |this: &mut Self, _, cx| {
                this.edit_text(cx, |t| t.style.tabs.clear())
            }),
            choice("Set by hand", |this: &mut Self, window, cx| {
                let slide = this.design_slide(cx);
                let at = this.design.as_ref().and_then(|d| d.selected);
                let element = slide.zip(at).and_then(|(s, i)| s.elements.get(i).cloned());
                let Some((element, text)) =
                    element.and_then(|e| e.text_box().cloned().map(|t| (e, t)))
                else {
                    return;
                };
                if !text.style.tabs.is_empty() {
                    return;
                }
                // They start where the columns are now.
                let (width, height) = (1920.0, 1080.0);
                let room = size(
                    px(element.bounds.width * width),
                    px(element.bounds.height * height),
                );
                let mut stops = slide::columns(&text, room, height, window);
                stops.truncate(MOST);
                if stops.is_empty() {
                    stops = vec![0.25, 0.5, 0.75];
                }
                this.edit_text(cx, |t| t.style.tabs = stops.clone())
            }),
        ];
        let shown = if by_hand { "Set by hand" } else { "Automatic" };
        let mut out = div().flex().flex_col().gap_2().child(info_line(
            "Columns",
            "Press Tab between things to put them in columns, such as a date, a time and an \
             event. In a list, Tab at the start of a line makes it a sub-bullet and Shift+Tab \
             takes it back. Ctrl+Enter starts a new line without a new bullet.",
            self.dropdown("tab-stops", shown, 168.0, choices, cx),
        ));
        for (n, stop) in style.tabs.iter().copied().enumerate() {
            out = out.child(line(
                format!("Tab {}", n + 1),
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.stepper(
                        format!("tab-stop-{n}"),
                        (stop * 100.0, 1.0),
                        percent_of(stop),
                        cx,
                        move |this, to, cx| {
                            this.edit_text(cx, |t| {
                                if let Some(stop) = t.style.tabs.get_mut(n) {
                                    *stop = unit(to);
                                }
                            })
                        },
                    ))
                    .child(
                        crate::ui::icon_button(
                            format!("tab-stop-remove-{n}"),
                            "x",
                            "Take this tab stop away",
                            false,
                            true,
                        )
                        .size(px(24.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.edit_text(cx, |t| {
                                if n < t.style.tabs.len() {
                                    t.style.tabs.remove(n);
                                }
                            })
                        })),
                    ),
            ));
        }
        if by_hand && style.tabs.len() < MOST {
            out = out.child(
                crate::ui::push_button("tab-stop-add", Some("plus"), "Add a tab stop", false)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.edit_text(cx, |t| {
                            let last = t.style.tabs.iter().copied().fold(0.0, f32::max);
                            t.style.tabs.push((last + 0.1).min(0.95));
                        })
                    })),
            );
        }
        out
    }

    fn text_settings(
        &self,
        panel: Div,
        text: &TextBox,
        own_words: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let st = &text.style;
        let formatted = text.runs.iter().any(|r| r.format != RunFormat::default());
        let names = self.variable_names(cx);
        let insert = names
            .into_iter()
            .map(|name| {
                choice(name.clone(), move |this: &mut Self, _, cx| {
                    this.insert_words(&format!("{{{name}}}"), cx)
                })
            })
            .collect();
        // What a placeholder or a box with a source says comes from elsewhere.
        let insert_line = own_words.then(|| {
            info_line(
                "Insert",
                "Puts a variable among the words, where the cursor was. The slide shows its value: \
                 your own variables, or the title, artist and other details of the music that plays.",
                self.dropdown("insert-variable", "Variable", 150.0, insert, cx),
            )
        });
        panel
            .children(insert_line)
            .child(line(
                "Background",
                self.color_button("box-fill", HexTarget::BoxFill, st.fill, None, cx),
            ))
            .children(st.fill.map(|fill| {
                line(
                    "Background opacity",
                    self.stepper(
                        "box-opacity",
                        (f32::from(fill.a) / 2.55, 1.0),
                        pct(f32::from(fill.a) / 255.0),
                        cx,
                        |this, to, cx| {
                            this.edit_text(cx, |t| {
                                if let Some(c) = &mut t.style.fill {
                                    c.a = (unit(to) * 255.0).round() as u8;
                                }
                            })
                        },
                    ),
                )
            }))
            .child(line(
                "Border",
                self.color_button("box-border", HexTarget::BoxBorder, st.border, None, cx),
            ))
            .children(st.border.map(|_| {
                line(
                    "Border width",
                    self.stepper(
                        "box-border-width",
                        (st.border_width * 100.0, 0.1),
                        format!("{:.1}", st.border_width * 100.0),
                        cx,
                        |this, to, cx| {
                            this.edit_text(cx, |t| {
                                t.style.border_width = (to / 100.0).clamp(0.001, 0.2)
                            })
                        },
                    ),
                )
            }))
            .children(st.panel().map(|_| {
                line(
                    "Round corners",
                    self.stepper(
                        "box-corners",
                        (st.corner_radius * 100.0, 1.0),
                        format!("{:.0}", st.corner_radius * 100.0),
                        cx,
                        |this, to, cx| {
                            this.edit_text(cx, |t| {
                                t.style.corner_radius = (to / 100.0).clamp(0.0, 0.5)
                            })
                        },
                    ),
                )
            }))
            .child(line(
                "Padding",
                self.stepper(
                    "box-padding",
                    (st.padding * 100.0, 1.0),
                    format!("{:.0}", st.padding * 100.0),
                    cx,
                    |this, to, cx| {
                        this.edit_text(cx, |t| t.style.padding = (to / 100.0).clamp(0.0, 0.3))
                    },
                ),
            ))
            .child(line(
                "Text outline",
                self.color_button("text-outline", HexTarget::Outline, st.outline, None, cx),
            ))
            .children(st.outline.map(|_| {
                line(
                    "Outline width",
                    self.stepper(
                        "outline-width",
                        (st.outline_width * 100.0, 1.0),
                        format!("{:.0}", st.outline_width * 100.0),
                        cx,
                        |this, to, cx| {
                            this.edit_text(cx, |t| {
                                t.style.outline_width = (to / 100.0).clamp(0.01, 0.2)
                            })
                        },
                    ),
                )
            }))
            .child(
                switch("text-shadow", "Shadow", st.shadow).on_click(cx.listener(
                    |this, _, _, cx| this.edit_text(cx, |t| t.style.shadow = !t.style.shadow),
                )),
            )
            .child(
                switch("text-shrink", "Shrink text to fit", st.shrink_to_fit).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.edit_text(cx, |t| t.style.shrink_to_fit = !t.style.shrink_to_fit)
                    }),
                ),
            )
            .child(line(
                "Scroll",
                self.dropdown(
                    "text-scroll",
                    match st.scroll {
                        None => "No",
                        Some(s) if s.up => "Up",
                        Some(_) => "To the left",
                    },
                    128.0,
                    [
                        ("No", None),
                        ("To the left", Some(false)),
                        ("Up", Some(true)),
                    ]
                    .into_iter()
                    .map(|(name, up)| {
                        choice(name, move |this: &mut Self, _, cx| {
                            this.edit_text(cx, |t| {
                                let speed = t.style.scroll.map_or(0.1, |s| s.speed);
                                t.style.scroll = up.map(|up| Scroll { up, speed });
                            })
                        })
                    })
                    .collect(),
                    cx,
                ),
            ))
            .children(st.scroll.map(|scroll| {
                line(
                    "Speed",
                    self.stepper(
                        "scroll-speed",
                        (scroll.speed * 50.0, 1.0),
                        format!("{:.0}", scroll.speed * 50.0),
                        cx,
                        |this, to, cx| {
                            this.edit_text(cx, |t| {
                                if let Some(s) = &mut t.style.scroll {
                                    s.speed = (to / 50.0).clamp(0.02, 1.0);
                                }
                            })
                        },
                    ),
                )
            }))
            .child(self.tab_settings(st, cx))
            .child(line(
                "Line spacing",
                self.stepper(
                    "line-spacing",
                    (st.line_spacing, 0.05),
                    format!("{:.2}", st.line_spacing),
                    cx,
                    |this, to, cx| {
                        this.edit_text(cx, |t| t.style.line_spacing = to.clamp(0.6, 3.0))
                    },
                ),
            ))
            .children(formatted.then(|| {
                crate::ui::push_button("text-plain", None, "Clear formatting", false)
                    .tooltip(|_, cx| {
                        tooltip_view(
                            "Some words here have a font, size or color of their own. This \
                             gives them the look of the rest of the box. Undo brings it back."
                                .into(),
                            cx,
                        )
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.edit_text(cx, |t| {
                            for run in &mut t.runs {
                                run.format = RunFormat::default();
                            }
                            t.tidy();
                        })
                    }))
            }))
    }

    fn picture_settings(&self, panel: Div, p: &Picture, cx: &mut Context<Self>) -> Div {
        if let Some(text) = lucerna_core::qr_text(&p.path) {
            return self.qr_settings(panel, p, text, cx);
        }
        let zoom = 1.0 / p.crop.width.max(0.01);
        let path = p.path.clone();
        panel
            .child(line(
                "Fit",
                self.dropdown(
                    "picture-fit",
                    fit_name(p.fit),
                    128.0,
                    fit_choices(|this, fit, cx| this.edit_picture(cx, |p| p.fit = fit)),
                    cx,
                ),
            ))
            .child(line(
                "Opacity",
                self.stepper(
                    "picture-opacity",
                    (p.opacity * 100.0, 1.0),
                    pct(p.opacity),
                    cx,
                    |this, to, cx| this.edit_picture(cx, |p| p.opacity = unit(to)),
                ),
            ))
            .child(line(
                "Round corners",
                self.stepper(
                    "picture-corners",
                    (p.corner_radius * 100.0, 1.0),
                    format!("{:.0}", p.corner_radius * 100.0),
                    cx,
                    |this, to, cx| {
                        this.edit_picture(cx, |p| p.corner_radius = (to / 100.0).clamp(0.0, 0.5))
                    },
                ),
            ))
            .child(line(
                "Zoom in",
                self.stepper(
                    "picture-zoom",
                    (zoom, 0.1),
                    format!("{zoom:.1}\u{00d7}"),
                    cx,
                    move |this, to, cx| this.edit_picture(cx, |p| zoom_crop(p, to.max(1.0) / zoom)),
                ),
            ))
            .child(
                crate::ui::push_button("picture-behind", None, "Make it the background", false)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let path = path.clone();
                        this.design_edit(cx, |s, at| {
                            if let Some(at) = at {
                                s.elements.remove(at);
                            }
                            s.background = Some(MediaRef::looping(path));
                        });
                        this.select(None, cx);
                    })),
            )
    }

    fn qr_settings(&self, panel: Div, p: &Picture, text: &str, cx: &mut Context<Self>) -> Div {
        panel
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(detail("Opens"))
                            .child(crate::present::info(
                                "qr-about",
                                "A web address, or any text. Phones that scan the code open it. \
                                 Try it with your phone before the event: a code needs about a \
                                 fifth of the screen to scan from far back.",
                            )),
                    )
                    .child(div().flex().child(self.field(
                        Field::QrText,
                        text,
                        "https://example.com",
                        cx,
                    ))),
            )
            .child(line(
                "Opacity",
                self.stepper(
                    "picture-opacity",
                    (p.opacity * 100.0, 1.0),
                    pct(p.opacity),
                    cx,
                    |this, to, cx| this.edit_picture(cx, |p| p.opacity = unit(to)),
                ),
            ))
            .child(line(
                "Round corners",
                self.stepper(
                    "picture-corners",
                    (p.corner_radius * 100.0, 1.0),
                    format!("{:.0}", p.corner_radius * 100.0),
                    cx,
                    |this, to, cx| {
                        this.edit_picture(cx, |p| p.corner_radius = (to / 100.0).clamp(0.0, 0.5))
                    },
                ),
            ))
    }

    fn shape_settings(&self, panel: Div, s: &Shape, cx: &mut Context<Self>) -> Div {
        let is_line = s.kind == ShapeKind::Line;
        panel
            .children((!is_line).then(|| {
                line(
                    "Inside",
                    self.color_button("shape-inside", HexTarget::ShapeInside, s.fill, None, cx),
                )
            }))
            .child(line(
                if is_line { "Color" } else { "Edge" },
                self.color_button("shape-edge", HexTarget::ShapeEdge, s.border, None, cx),
            ))
            .child(line(
                if is_line { "Thickness" } else { "Edge width" },
                self.stepper(
                    "shape-width",
                    (s.border_width * 100.0, 0.1),
                    format!("{:.1}", s.border_width * 100.0),
                    cx,
                    |this, to, cx| {
                        this.edit_shape(cx, |s| s.border_width = (to / 100.0).clamp(0.001, 0.2))
                    },
                ),
            ))
            .children((s.kind == ShapeKind::RoundedRectangle).then(|| {
                line(
                    "Round corners",
                    self.stepper(
                        "shape-corners",
                        (s.corner_radius * 100.0, 1.0),
                        format!("{:.0}", s.corner_radius * 100.0),
                        cx,
                        |this, to, cx| {
                            this.edit_shape(cx, |s| s.corner_radius = (to / 100.0).clamp(0.0, 0.5))
                        },
                    ),
                )
            }))
            .child(line(
                "Opacity",
                self.stepper(
                    "shape-opacity",
                    (s.opacity * 100.0, 1.0),
                    pct(s.opacity),
                    cx,
                    |this, to, cx| this.edit_shape(cx, |s| s.opacity = unit(to)),
                ),
            ))
    }

    /// What is behind everything: a color or blend, and a video or picture.
    fn background_settings(&self, s: &Slide, cx: &mut Context<Self>) -> Div {
        if self.designing_overlay(cx) {
            return part().child(detail(
                "What is under the overlay shows wherever it has nothing. Click a box to change it, \
                 or add one from the toolbar.",
            ));
        }
        let color = match s.fill {
            Some(Fill::Color(c)) => Some(c),
            _ => None,
        };
        let mut blends = div().flex().flex_wrap().gap_1();
        for (n, (from, to)) in BLENDS.into_iter().enumerate() {
            let (from, to) = (rgb(from), rgb(to));
            blends = blends.child(
                div()
                    .id(ElementId::Name(format!("blend-{n}").into()))
                    .w(px(52.0))
                    .h(px(28.0))
                    .rounded_sm()
                    .cursor_pointer()
                    .border_1()
                    .border_color(theme::line_strong())
                    .hover(|s| s.border_color(theme::soft_white()))
                    .bg(gpui::linear_gradient(
                        180.0,
                        gpui::linear_color_stop(slide::hsla(from), 0.0),
                        gpui::linear_color_stop(slide::hsla(to), 1.0),
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.design_edit(cx, |s, _| {
                            s.fill = Some(Fill::Gradient {
                                from,
                                to,
                                angle: 180.0,
                            })
                        })
                    })),
            );
        }
        let mut panel = part().child(heading("Background"));
        if self.design_item(cx).is_some_and(|i| i.song.is_some()) {
            let credits = self.on_credits_design(cx);
            panel = panel.child(detail(if credits {
                "Only behind the credits."
            } else {
                "The same behind the whole song."
            }));
        }
        panel = panel
            .child(line(
                "Color",
                self.color_button("slide-color", HexTarget::Slide, color, None, cx),
            ))
            .child(line("Blend", div()))
            .child(blends);
        if let Some(Fill::Gradient { from, to, angle }) = s.fill {
            panel = panel
                .child(line(
                    "From",
                    self.color_button("blend-from", HexTarget::BlendFrom, Some(from), None, cx),
                ))
                .child(line(
                    "To",
                    self.color_button("blend-to", HexTarget::BlendTo, Some(to), None, cx),
                ))
                .child(line(
                    "Direction",
                    self.stepper(
                        "blend-angle",
                        (angle, 15.0),
                        format!("{angle:.0}\u{00b0}"),
                        cx,
                        |this, to, cx| {
                            this.design_edit(cx, |s, _| {
                                if let Some(Fill::Gradient { angle, .. }) = &mut s.fill {
                                    *angle = to.rem_euclid(360.0);
                                }
                            })
                        },
                    ),
                ));
        }
        if self.designing_layout(cx) {
            return panel;
        }
        match &s.background {
            None => panel.child(
                crate::ui::push_button(
                    "background-choose",
                    Some("image"),
                    "Video or picture\u{2026}",
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| this.choose_background(cx))),
            ),
            Some(media) => self.media_settings(panel, media, cx),
        }
    }

    /// How a slide's video or picture plays.
    fn media_settings(&self, panel: Div, media: &MediaRef, cx: &mut Context<Self>) -> Div {
        let image = crate::media::is_image(&media.path);
        let set = |this: &mut Self, cx: &mut Context<Self>, change: &dyn Fn(&mut MediaRef)| {
            this.design_edit(cx, |s, _| {
                if let Some(media) = &mut s.background {
                    change(media);
                }
            })
        };
        let light = if media.dim > 0 {
            -(media.dim as i8)
        } else {
            media.filter.brightness
        };
        let time = |ms: u32| {
            if ms == 0 {
                String::new()
            } else {
                crate::background_bar::clock(std::time::Duration::from_millis(u64::from(ms)))
            }
        };
        let mut panel = panel
            .child(
                div()
                    .pt_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(13.0))
                    .child(icon(
                        crate::background_bar::file_icon(&media.path),
                        15.0,
                        theme::mist(),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(background_name(&media.path)),
                    )
                    .child(
                        icon_button(
                            "background-other",
                            "folder-open",
                            "Choose another file",
                            false,
                            true,
                        )
                        .size(px(28.0))
                        .on_click(cx.listener(|this, _, _, cx| this.choose_background(cx))),
                    ),
            )
            .child(line(
                "Fit",
                self.dropdown(
                    "media-fit",
                    fit_name(media.fit),
                    128.0,
                    fit_choices(move |this, fit, cx| set(this, cx, &|m| m.fit = fit)),
                    cx,
                ),
            ))
            .child(line(
                "Brightness",
                self.stepper(
                    "media-brightness",
                    (f32::from(light), 1.0),
                    percent(light),
                    cx,
                    // Darker is drawn over the picture, which costs nothing;
                    // only brighter changes the picture itself.
                    move |this, to, cx| {
                        set(this, cx, &|m| {
                            let to = to.round().clamp(-90.0, 100.0);
                            m.dim = (-to).max(0.0) as u8;
                            m.filter.brightness = to.max(0.0) as i8;
                        })
                    },
                ),
            ))
            .child(line(
                "Contrast",
                self.stepper(
                    "media-contrast",
                    (f32::from(media.filter.contrast), 1.0),
                    percent(media.filter.contrast),
                    cx,
                    move |this, to, cx| {
                        set(this, cx, &|m| {
                            m.filter.contrast = to.round().clamp(-100.0, 100.0) as i8
                        })
                    },
                ),
            ))
            .child(line(
                "Saturation",
                self.stepper(
                    "media-saturation",
                    (f32::from(media.filter.saturation), 1.0),
                    percent(media.filter.saturation),
                    cx,
                    move |this, to, cx| {
                        set(this, cx, &|m| {
                            m.filter.saturation = to.round().clamp(-100.0, 100.0) as i8
                        })
                    },
                ),
            ))
            .child(line(
                "Blur",
                self.stepper(
                    "media-blur",
                    (f32::from(media.filter.blur), 1.0),
                    format!("{}%", media.filter.blur),
                    cx,
                    move |this, to, cx| {
                        set(this, cx, &|m| {
                            m.filter.blur = to.round().clamp(0.0, 100.0) as u8
                        })
                    },
                ),
            ));
        if media.dim > 0 || !media.filter.is_none() {
            panel = panel.child(
                crate::ui::push_button(
                    "media-plain",
                    Some("undo-2"),
                    "Back to the original",
                    false,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    set(this, cx, &|m| {
                        m.dim = 0;
                        m.filter = Default::default();
                    })
                })),
            );
        }
        if image || media.is_live() {
            return panel;
        }
        let at_end = |end: AtEnd| match end {
            AtEnd::Hold => "Keep the last picture",
            AtEnd::Next => "Go to the next slide",
            AtEnd::Clear => "Clear it",
        };
        panel = panel.child(switch("media-loop", "Loop", media.looping).on_click(
            cx.listener(move |this, _, _, cx| set(this, cx, &|m| m.looping = !m.looping)),
        ));
        if !media.looping {
            panel = panel.child(line(
                "At the end",
                self.dropdown(
                    "media-end",
                    at_end(media.at_end),
                    158.0,
                    [AtEnd::Hold, AtEnd::Next, AtEnd::Clear]
                        .into_iter()
                        .map(|end| {
                            choice(at_end(end), move |this: &mut Self, _, cx| {
                                set(this, cx, &|m| m.at_end = end)
                            })
                        })
                        .collect(),
                    cx,
                ),
            ));
        }
        panel
            .child(line(
                "Start at",
                self.boxed_field(Field::MediaTime(false), &time(media.start_ms), "0:00", cx),
            ))
            .child(line(
                "End at",
                self.boxed_field(Field::MediaTime(true), &time(media.end_ms), "Its end", cx),
            ))
            .child(line(
                "Sound level",
                self.stepper(
                    "media-trim",
                    (media.trim_db as f32, 1.0),
                    format!("{:+} dB", media.trim_db),
                    cx,
                    move |this, to, cx| {
                        set(this, cx, &|m| {
                            m.trim_db = (to.round() as i32)
                                .clamp(MediaRef::TRIM_MIN_DB, MediaRef::TRIM_MAX_DB)
                        })
                    },
                ),
            ))
    }

    /// How the slide takes over from the one before, for it alone or for
    /// the whole presentation.
    fn transition(&self, s: &Slide, cx: &mut Context<Self>) -> Div {
        use crate::outputs_screen::{FADES, fade_label};
        let whole = self.design_item(cx).and_then(|i| i.fade_ms);
        let item = self.design.as_ref().map_or(0, |d| d.cursor.item);
        let default = "Output\u{2019}s own";
        let mut for_slide = vec![choice("As the presentation", |this: &mut Self, _, cx| {
            this.design_edit(cx, |s, _| s.cue.fade_ms = None)
        })];
        let mut for_all = vec![choice(default, move |this: &mut Self, _, cx| {
            this.undoable(cx, |d, cx| d.set_item_fade(item, None, cx))
        })];
        for ms in FADES {
            for_slide.push(choice(fade_label(ms), move |this: &mut Self, _, cx| {
                this.design_edit(cx, |s, _| s.cue.fade_ms = Some(ms))
            }));
            for_all.push(choice(fade_label(ms), move |this: &mut Self, _, cx| {
                this.undoable(cx, |d, cx| d.set_item_fade(item, Some(ms), cx))
            }));
        }
        part()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(heading("Transition"))
                    .child(crate::present::info(
                        "transition",
                        "How a slide takes over from the one before it. Set it for the whole \
                         presentation, and differently for single slides. Left alone, each \
                         output uses the one set on the Outputs screen.",
                    )),
            )
            .child(line(
                "This slide",
                self.dropdown(
                    "slide-fade",
                    s.cue
                        .fade_ms
                        .map_or("As the presentation".into(), fade_label),
                    148.0,
                    for_slide,
                    cx,
                ),
            ))
            .child(line(
                "Every slide",
                self.dropdown(
                    "item-fade",
                    whole.map_or(default.into(), fade_label),
                    148.0,
                    for_all,
                    cx,
                ),
            ))
    }

    /// What happens by itself when the slide goes on screen.
    fn slide_start(&self, s: &Slide, cx: &mut Context<Self>) -> Div {
        let list = self.sequences.read(cx).list();
        let action = match s.cue.action {
            None => "None".to_string(),
            Some(id) => list
                .iter()
                .find(|a| a.id == id)
                .map_or("A deleted action".into(), |a| a.name.clone()),
        };
        let mut actions = vec![choice("None", |this: &mut Self, _, cx| {
            this.design_edit(cx, |s, _| s.cue.action = None)
        })];
        actions.extend(list.iter().map(|a| {
            let id = a.id;
            choice(a.name.clone(), move |this: &mut Self, _, cx| {
                this.design_edit(cx, |s, _| s.cue.action = Some(id))
            })
        }));
        let sound = s.cue.audio.clone();
        part()
            .child(heading("When this slide starts"))
            .child(line(
                "Run action",
                self.dropdown("slide-action", action, 148.0, actions, cx),
            ))
            .child(line(
                "Next slide after",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w(px(148.0))
                    .child(self.boxed_field(
                        Field::NextAfter(None),
                        &crate::slide_menu::next_after_text(s.cue.next_after_ms),
                        "Off",
                        cx,
                    ))
                    .child(detail("seconds")),
            ))
            .child(line(
                "Play sound",
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .child(
                        crate::ui::push_button(
                            "slide-sound",
                            Some("music"),
                            sound.as_deref().map_or("Choose\u{2026}".to_string(), |p| {
                                file_name(p).chars().take(12).collect()
                            }),
                            false,
                        )
                        .h(px(30.0))
                        .text_size(px(12.0))
                        .on_click(cx.listener(|this, _, _, cx| this.choose_sound(cx))),
                    )
                    .children(sound.is_some().then(|| {
                        icon_button("slide-sound-remove", "x", "No sound", false, true)
                            .size(px(28.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.design_edit(cx, |s, _| {
                                    s.cue.audio = None;
                                    s.cue.next_after_sound = false;
                                })
                            }))
                    })),
            ))
            .children(s.cue.audio.is_some().then(|| {
                let on = s.cue.next_after_sound;
                switch("slide-sound-next", "Next slide when the sound ends", on).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.design_edit(cx, |s, _| s.cue.next_after_sound = !on)
                    }),
                )
            }))
    }

    fn slide_notes(&self, _: &mut Context<Self>) -> Div {
        part()
            .child(heading("Notes for the stage"))
            .child(self.notes_editor.clone())
    }

    /// Puts the notes box on the slide.
    pub(crate) fn commit_notes(&mut self, cx: &mut Context<Self>) {
        let Some((cursor, item)) = self.notes_of else {
            return;
        };
        let same = self.design.as_ref().is_some_and(|d| d.cursor == cursor)
            && self.design_item(cx).is_some_and(|i| i.id == item);
        if same {
            let notes = self.notes_editor.read(cx).text().to_string();
            self.design_edit(cx, |s, _| s.stage_notes = notes);
        }
    }

    /// A file dropped on the slide: a video goes behind it, a sound plays
    /// with it, a picture becomes a layer, or the background if dropped on
    /// that.
    pub(crate) fn drop_media(
        &mut self,
        path: &std::path::Path,
        behind: bool,
        cx: &mut Context<Self>,
    ) {
        let path = path.to_string_lossy().into_owned();
        self.commit_typing(cx);
        if crate::music::is_audio(&path) {
            self.design_edit(cx, |s, _| s.cue.audio = Some(path));
        } else if crate::media::is_image(&path) && !behind {
            self.add_element(
                ElementKind::Picture(Picture {
                    fit: PictureFit::Fit,
                    ..Picture::new(path)
                }),
                Rect {
                    x: 0.25,
                    y: 0.25,
                    width: 0.5,
                    height: 0.5,
                },
                cx,
            );
        } else {
            self.design_edit(cx, |s, _| s.background = Some(MediaRef::looping(path)));
            self.select(None, cx);
        }
    }

    fn choose_background(&mut self, cx: &mut Context<Self>) {
        self.choose_file("Put behind the slide", cx, |this, path, cx| {
            this.design_edit(cx, |s, _| s.background = Some(MediaRef::looping(path)))
        });
    }

    fn choose_sound(&mut self, cx: &mut Context<Self>) {
        self.choose_file("Play with the slide", cx, |this, path, cx| {
            this.design_edit(cx, |s, _| s.cue.audio = Some(path))
        });
    }

    /// Asks for one file.
    pub(crate) fn choose_file(
        &mut self,
        prompt: &'static str,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, String, &mut Context<Self>) + 'static,
    ) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let path = path.to_string_lossy().into_owned();
                let _ = this.update(cx, |this, cx| then(this, path, cx));
            }
        })
        .detach();
    }

    /// Takes a value typed in the designer.
    pub(crate) fn design_field_typed(&mut self, field: Field, text: &str, cx: &mut Context<Self>) {
        match field {
            Field::ColorCode(target) => {
                if let Some(color) = Color::from_hex(text) {
                    self.apply_color(target, Some(color), cx);
                }
                self.ui.menu = None;
            }
            Field::LayerName(at) => {
                let text = text.to_string();
                self.design_edit(cx, |s, _| {
                    if let Some(e) = s.elements.get_mut(at) {
                        e.name = text;
                    }
                });
            }
            Field::ShowValue => {
                let text = text.to_string();
                self.edit_selected(cx, |e| {
                    if let Some(Condition { test, .. }) = &mut e.show_when
                        && let Test::Is(value) | Test::IsNot(value) = test
                    {
                        *value = text;
                    }
                });
            }
            Field::NextAfter(_) => {
                if let Some(ms) = crate::slide_menu::parse_next_after(text) {
                    self.design_edit(cx, |s, _| s.cue.next_after_ms = ms);
                }
            }
            Field::MediaTime(end) => {
                let ms = if text.is_empty() {
                    Some(0)
                } else {
                    crate::library_lists::parse_seconds(text).map(|s| (s * 1000.0) as u32)
                };
                if let Some(ms) = ms {
                    self.design_edit(cx, |s, _| {
                        if let Some(media) = &mut s.background {
                            *(if end {
                                &mut media.end_ms
                            } else {
                                &mut media.start_ms
                            }) = ms;
                        }
                    });
                }
            }
            _ => {}
        }
    }
}

/// "+10%", "-10%" or "0%".
fn percent(value: i8) -> String {
    if value > 0 {
        format!("+{value}%")
    } else {
        format!("{value}%")
    }
}

/// A part of the slide's size as a percentage, with a tenth if it has one.
fn percent_of(value: f32) -> String {
    let tenths = (value * 1000.0).round() / 10.0;
    format!("{tenths}%")
}

/// A percentage as a part of 1.
fn unit(percent: f32) -> f32 {
    (percent / 100.0).clamp(0.0, 1.0)
}

/// Milliseconds as a stepper takes them: seconds, in tenths.
fn secs(ms: u32) -> (f32, f32) {
    (ms as f32 / 1000.0, 0.1)
}

fn fit_name(fit: PictureFit) -> &'static str {
    match fit {
        PictureFit::Fill => "Fill",
        PictureFit::Fit => "Show it all",
        PictureFit::Stretch => "Stretch",
    }
}

fn fit_choices(
    set: impl Fn(&mut OperatorWindow, PictureFit, &mut Context<OperatorWindow>) + Copy + 'static,
) -> Vec<Choice> {
    [PictureFit::Fill, PictureFit::Fit, PictureFit::Stretch]
        .into_iter()
        .map(|fit| choice(fit_name(fit), move |this, _, cx| set(this, fit, cx)))
        .collect()
}
