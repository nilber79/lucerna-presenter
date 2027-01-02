//! The designer's screen: the toolbar over the slide, the strip of slides
//! under it, and the panel with the layers, the settings of what is
//! selected, and what happens when the slide starts. Songs, presentations,
//! templates and stage layouts all use it.

use crate::language::{t, tf, tr};
use gpui::{
    Context, Div, ElementId, Render, SharedString, Stateful, Window, div, prelude::*, px, size,
};
use lucerna_core::{
    AtEnd, BoxContent, ClockFormat, Color, Condition, Cursor, Element, ElementKind, Entrance,
    EntranceKind, Fill, MediaRef, Picture, PictureFit, REFERENCE, Rect, Scroll, ShapeKind, Slide,
    Slot, Test, TextBox, TextPick, TextStyle, WORDS,
};

use crate::{
    data_page::look_of,
    document::Bench,
    guides::{FULL, RULER},
    icons::icon,
    media_library::MediaDrag,
    operator::OperatorWindow,
    present::tooltip_view,
    run_list::TemplateDrag,
    scrollbar::Scrolls,
    slide,
    slide_editor::{HexTarget, zoom_crop},
    theme,
    toolbar::RIBBON,
    ui::{Choice, Field, choice, detail, heading, icon_button, switch},
};

/// Width of the panel on the right.
pub(crate) const PANEL: f32 = 290.0;
/// Height of a slide in the strip.
const STRIP: f32 = 60.0;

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

pub(crate) fn rgb((r, g, b): (u8, u8, u8)) -> Color {
    Color::rgb(r, g, b)
}

pub(crate) fn pct(value: f32) -> String {
    format!("{:.0}%", value * 100.0)
}

pub(crate) fn key(name: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("\u{2318}{name}")
    } else {
        tf("Ctrl+{name}", &[&name])
    }
}

pub(crate) fn file_name(path: &str) -> String {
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

/// The kinds of things a box can show besides its own words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shows {
    LiveWords,
    NextWords,
    LiveChords,
    NextChords,
    LiveSlide,
    NextSlide,
    Audience,
    Notes,
    ItemName,
    AudienceStatus,
    Clock,
    Timers,
    Timer,
    Messages,
    Output,
    Variable,
}

impl Shows {
    const ALL: [Shows; 16] = [
        Shows::LiveWords,
        Shows::NextWords,
        Shows::LiveChords,
        Shows::NextChords,
        Shows::LiveSlide,
        Shows::NextSlide,
        Shows::Audience,
        Shows::Notes,
        Shows::ItemName,
        Shows::AudienceStatus,
        Shows::Clock,
        Shows::Timers,
        Shows::Timer,
        Shows::Messages,
        Shows::Output,
        Shows::Variable,
    ];

    fn of(source: &BoxContent) -> Self {
        match source {
            BoxContent::CurrentText { .. } => Shows::LiveWords,
            BoxContent::NextText { .. } => Shows::NextWords,
            BoxContent::CurrentChords => Shows::LiveChords,
            BoxContent::NextChords => Shows::NextChords,
            BoxContent::CurrentSlide => Shows::LiveSlide,
            BoxContent::NextSlide => Shows::NextSlide,
            BoxContent::Slide => Shows::Audience,
            BoxContent::Notes => Shows::Notes,
            BoxContent::ItemName => Shows::ItemName,
            BoxContent::AudienceStatus => Shows::AudienceStatus,
            BoxContent::Clock(_) => Shows::Clock,
            BoxContent::Timers | BoxContent::ScreenTimers => Shows::Timers,
            BoxContent::Timer(_) => Shows::Timer,
            BoxContent::Message => Shows::Messages,
            BoxContent::OutputCopy(_) => Shows::Output,
            BoxContent::Variable(_) => Shows::Variable,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Shows::LiveWords => t("Live words"),
            Shows::NextWords => t("Next words"),
            Shows::LiveChords => t("Live words with chords"),
            Shows::NextChords => t("Next words with chords"),
            Shows::LiveSlide => t("The live slide"),
            Shows::NextSlide => t("The next slide"),
            Shows::Audience => t("What the audience sees"),
            Shows::Notes => t("Slide notes"),
            Shows::ItemName => t("Name and slide number"),
            Shows::AudienceStatus => t("Whether the screens are clear"),
            Shows::Clock => t("Clock or date"),
            Shows::Timers => t("Timers"),
            Shows::Timer => t("One timer"),
            Shows::Messages => t("Messages to this screen"),
            Shows::Output => t("Another output"),
            Shows::Variable => t("Variable"),
        }
    }

    /// What to call the list that tells several of a kind apart, if there
    /// can be several.
    fn which(self) -> Option<&'static str> {
        match self {
            Shows::LiveWords | Shows::NextWords => Some(t("Text from")),
            Shows::Clock => Some(t("Format")),
            Shows::Timers | Shows::Timer => Some(t("Which")),
            Shows::Output => Some(t("Output")),
            Shows::Variable => Some(t("Name")),
            _ => None,
        }
    }
}

/// What a box of a stage layout shows, for the operator.
fn source_name(source: Option<&BoxContent>, this: &OperatorWindow, cx: &gpui::App) -> String {
    match source {
        None => t("Your own words").into(),
        Some(BoxContent::Slide) => t("What the audience sees").into(),
        Some(BoxContent::CurrentSlide) => t("The live slide").into(),
        Some(BoxContent::NextSlide) => t("The next slide").into(),
        Some(BoxContent::CurrentText { text_box: None }) => t("Live words").into(),
        Some(BoxContent::CurrentText {
            text_box: Some(TextPick::Nth(at)),
        }) => tf("Live words: text box {}", &[&(at + 1)]),
        Some(BoxContent::CurrentText {
            text_box: Some(TextPick::Named(name)),
        }) => tf("Live words: {}", &[&placeholder_name(name)]),
        Some(BoxContent::Variable(name)) => name.clone(),
        Some(BoxContent::NextText { text_box: None }) => t("Next words").into(),
        Some(BoxContent::NextText {
            text_box: Some(TextPick::Nth(at)),
        }) => tf("Next words: text box {}", &[&(at + 1)]),
        Some(BoxContent::NextText {
            text_box: Some(TextPick::Named(name)),
        }) => tf("Next words: {}", &[&placeholder_name(name)]),
        Some(BoxContent::CurrentChords) => t("Live words with chords").into(),
        Some(BoxContent::NextChords) => t("Next words with chords").into(),
        Some(BoxContent::Notes) => t("Slide notes").into(),
        Some(BoxContent::Clock(ClockFormat::Day | ClockFormat::Date)) => t("Date").into(),
        Some(BoxContent::Clock(_)) => t("Clock").into(),
        Some(BoxContent::ItemName) => t("Name and slide number").into(),
        Some(BoxContent::AudienceStatus) => t("Whether the screens are clear").into(),
        Some(BoxContent::Timers) => t("All running timers").into(),
        Some(BoxContent::ScreenTimers) => t("Timers on screen").into(),
        Some(BoxContent::Message) => t("Messages to this screen").into(),
        Some(BoxContent::Timer(id)) => this
            .timers
            .read(cx)
            .list()
            .iter()
            .find(|t| t.id == *id)
            .map_or(t("A deleted timer").into(), |t| tf("Timer: {}", &[&t.name])),
        Some(BoxContent::OutputCopy(id)) => this
            .outputs
            .read(cx)
            .list()
            .iter()
            .find(|o| o.id == *id)
            .map_or(t("A deleted output").into(), |o| {
                tf("Output: {}", &[&o.name])
            }),
    }
}

/// What a placeholder is filled with, in words.
pub(crate) fn placeholder_name(name: &str) -> &str {
    match name {
        lucerna_core::MESSAGE => t("Message"),
        "Title" => t("Title"),
        "Picture" => t("Picture"),
        lucerna_core::template::WORDS => t("Main text"),
        lucerna_core::template::REFERENCE => t("Bible reference"),
        lucerna_core::CREDITS => t("Song credits"),
        other => lucerna_core::shown_name(other),
    }
}

/// The choice that shows the words of every text box of the slide.
const ALL_BOXES: &str = tr!("All text boxes");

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
        EntranceKind::Fade => t("Fade in"),
        EntranceKind::Rise => t("Rise"),
        EntranceKind::Drop => t("Drop"),
        EntranceKind::FromLeft => t("From the left"),
        EntranceKind::FromRight => t("From the right"),
        EntranceKind::Wipe => t("Wipe"),
    }
}

/// A line of the panel: what it is, then its control.
pub(crate) fn line(label: impl Into<SharedString>, control: impl IntoElement) -> Div {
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
            return div().p_4().child(detail(t("No slides yet.")));
        };
        let one = self.designing_one(cx);
        // The list on the left, when there is one, and the edge it is
        // dragged by.
        let folded = one || self.settings.read(cx).get().prepare_left_hidden;
        let left = if folded {
            0.0
        } else {
            self.dock_width(crate::docks::Dock::PrepareLeft, cx) + crate::docks::GRIP
        };
        // The top bar, header, toolbar, strip and status line.
        let rulers = if self.settings.read(cx).get().hide_rulers {
            0.0
        } else {
            RULER
        };
        let taken = 52.0 + 52.0 + RIBBON + 36.0 + rulers + if one { 0.0 } else { STRIP + 48.0 };
        let room_w = f32::from(self.viewport.width) - left - PANEL - rulers - 64.0;
        let room_h = f32::from(self.viewport.height) - taken - 40.0;
        let fitting = slide::fit(size(px(room_w.max(240.0)), px(room_h.max(135.0))));
        let zoom = self.ui.design_zoom.unwrap_or(1.0);
        let canvas = size(fitting.width * zoom, fitting.height * zoom);
        let (around, at) = self.place_canvas(&slide, canvas, (room_w + 64.0, room_h + 40.0));
        crate::scrollbar::bars_for("design-room", &self.ui.design_scroll, true);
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
                                self.with_rulers(
                                    div()
                                        .id("design-room")
                                        .flex_1()
                                        .min_w_0()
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
                                                    div().absolute().left(at.x).top(at.y).child(
                                                        self.design_canvas(&slide, canvas, cx),
                                                    ),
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
                                    cx,
                                ),
                            )
                            .children((!one).then(|| self.filmstrip(design.cursor, cx))),
                    )
                    .child(self.panel(&slide, cx)),
            )
            .child(self.status_line(&slide, cx))
            .children(self.variable_list_layer(cx))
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
    pub(crate) fn zoom_to_all(&mut self, cx: &mut Context<Self>) {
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
    pub(crate) fn zoom_design_to(&mut self, to: f32, cx: &mut Context<Self>) {
        let was = self.ui.design_zoom.unwrap_or(1.0);
        self.set_design_zoom(was, to, cx);
    }

    // The strip of slides.

    fn filmstrip(&self, at: Cursor, cx: &mut Context<Self>) -> Div {
        let Some(item) = self.design_item(cx) else {
            return div();
        };
        let song = item.song.is_some();
        let thumb = size(px(STRIP * slide::ASPECT), px(STRIP));
        crate::scrollbar::bars_for("slide-strip", &self.ui.strip_scroll, false);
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
            let ghost = tf("Slide {}", &[&(n + 1)]);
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
                                        self.slide_marks(s, cx)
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
                icon_button("strip-add", "plus", t("Add a part"), false, true).on_click(
                    cx.listener(move |this, _, _, cx| {
                        let count = this.design_item(cx).map_or(0, |i| i.slides.len());
                        this.undoable(cx, |d, cx| d.song_add_part(at.item, cx));
                        this.open_design(Cursor::new(at.item, count), cx);
                    }),
                ),
            )
        } else {
            let many = item.slides.len() > 1;
            div()
                .child(
                    icon_button(
                        "strip-add",
                        "plus",
                        t("Add a slide after this one"),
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
                    icon_button("strip-copy", "copy", t("Duplicate this slide"), false, true)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.commit_typing(cx);
                            this.undoable(cx, |d, cx| d.add_slide(at, true, cx));
                            this.open_design(Cursor::new(at.item, at.slide + 1), cx);
                        })),
                )
                .child(
                    icon_button(
                        "strip-delete",
                        "trash-2",
                        t("Delete this slide"),
                        false,
                        many,
                    )
                    .when(many, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            this.undoable(cx, |d, cx| d.delete_slide(at, cx));
                            let last = this.design_item(cx).map_or(1, |i| i.slides.len()) - 1;
                            this.open_design(Cursor::new(at.item, at.slide.min(last)), cx);
                        }))
                    }),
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
            ("strip-right", "chevron-right", t("More slides"))
        } else {
            ("strip-left", "chevron-left", t("The slides before"))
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

    /// What the operator can do now.
    fn status_line(&self, s: &Slide, cx: &mut Context<Self>) -> Div {
        let design = self.design.as_ref().expect("open");
        let one = design.selected.and_then(|i| s.elements.get(i));
        let cells = self.picked_cells(cx).map(|(_, range)| range);
        let hint = if let Some(range) = cells {
            if self.chosen_words(cx).is_some() {
                t("Home changes the selected words.")
            } else if range.is_one() || self.one_cell(cx).is_some() {
                t(
                    "Tab goes to the next cell, Enter to the one below. Drag over cells, or Shift+click, to select more. Esc selects \
                 the whole table.",
                )
            } else {
                t(
                    "Home changes the words of the selected cells, and Table their color, borders and size.",
                )
            }
        } else if design.editing_words.is_some() {
            if self.chosen_words(cx).is_some() {
                t("The toolbar changes the selected words.")
            } else {
                t("The toolbar changes the whole text box. Select words to change only those.")
            }
        } else if design.chosen.is_some() {
            t("The toolbar changes the selected words. Click the box to change all of it.")
        } else {
            match one {
                Some(e) if e.locked => t("This layer is locked. Unlock it in the list to move it."),
                Some(e) if matches!(&e.kind, ElementKind::Data(d) if d.look != lucerna_core::DataLook::Table) => {
                    t(
                        "Click it again to edit the cells, drag to move it. Its words get their font, size \
                     and color in Home.",
                    )
                }
                Some(e) if matches!(e.kind, ElementKind::Data(_)) => t(
                    "Click a cell to type in it. Drag a line between cells to resize a row or column, or \
                     double-click it to fit the words.",
                ),
                Some(e) if e.words().is_some() && e.source.is_none() => t(
                    "The toolbar changes the whole text box. Click in it to type, drag to move it.",
                ),
                Some(e) if matches!(e.kind, ElementKind::Effect(_)) => {
                    t("Drag to move it or a corner to resize it. What it does is set at the right.")
                }
                Some(_) => t(
                    "Drag to move it, a corner to resize it, or the round knob to rotate it. Arrow keys \
                     move it one pixel, with Shift ten.",
                ),
                None => {
                    t("Click something on the slide to change it. Click in a text box to type.")
                }
            }
        };
        div()
            .h(px(36.0))
            .flex_none()
            .flex()
            .items_center()
            .gap_4()
            .px_4()
            .bg(theme::deep_navy())
            .border_t_1()
            .border_color(theme::line())
            .child(detail(hint).flex_1().min_w_0().truncate())
            .child(self.zoom_tools(cx))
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
                    .child(heading(tf("{} things selected", &[&picked.len()])))
                    .child(crate::present::info(
                        "several-info",
                        t("Use the toolbar to align, distribute or group them. Drag any of them to \
                         move them all."),
                    )),
            )
        } else if let Some(element) = selected {
            panel.child(self.element_settings(element, cx))
        } else {
            panel.child(self.background_settings(s, cx))
        };
        if !self.designing_one(cx) {
            panel = panel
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
        let layout = self.designing_layout(cx);
        let mut boxes = lucerna_core::box_names(s);
        if layout {
            boxes.fill(None);
        }
        for (i, e) in s.elements.iter().enumerate().rev() {
            let (icon_name, name) = match &e.kind {
                _ if e.source.is_some() => {
                    let icon = match e.source {
                        Some(BoxContent::Variable(_)) => "variable",
                        _ => "monitor",
                    };
                    (icon, source_name(e.source.as_ref(), self, cx))
                }
                ElementKind::Text(own) => {
                    let words: String = own.text().replace('\n', " ").chars().take(40).collect();
                    let name = match &e.slot {
                        Some(Slot::Placeholder(name)) => placeholder_name(name).to_string(),
                        _ if words.trim().is_empty() => t("Empty text box").to_string(),
                        _ => words,
                    };
                    ("type", name)
                }
                ElementKind::Picture(p) => match lucerna_core::qr_text(&p.path) {
                    Some(text) => ("qr-code", tf("QR code: {text}", &[&text])),
                    None => ("image", file_name(&p.path)),
                },
                ElementKind::Shape(shape) => match shape.kind {
                    ShapeKind::Rectangle => ("square", t("Rectangle").to_string()),
                    ShapeKind::RoundedRectangle => ("square", t("Rounded rectangle").to_string()),
                    ShapeKind::Ellipse | ShapeKind::Slice(..) => {
                        ("circle", t("Ellipse").to_string())
                    }
                    ShapeKind::Line => ("slash", t("Line").to_string()),
                },
                ElementKind::Effect(effect) => (
                    "sparkles",
                    crate::visual_effects::name(effect.kind).to_string(),
                ),
                ElementKind::Data(data) => {
                    let (icon, name) = look_of(data.look);
                    (icon, name.to_string())
                }
            };
            // The operator's own name goes first; the tooltip says what it is.
            // A text box has a name always; what it says comes after that.
            let own = match &boxes[i] {
                Some(name) => placeholder_name(name),
                None => e.name.as_str(),
            };
            let said = boxes[i].is_some().then(|| match &e.kind {
                ElementKind::Text(t) => t.text().replace('\n', " ").chars().take(40).collect(),
                _ => String::new(),
            });
            let (name, full) = match (own, &said) {
                ("", _) => (name.clone(), name),
                (own, Some(said)) if said.trim().is_empty() => {
                    (own.to_string(), tf("{own}, empty", &[&own]))
                }
                (own, Some(said)) => (own.to_string(), tf("{own}: {said}", &[&own, &said])),
                (own, None) => (own.to_string(), tf("{own}: {name}", &[&own, &name])),
            };
            let full = tf("{full}\nDouble-click to rename it", &[&full]);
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
                            .flex()
                            .gap_2()
                            .overflow_hidden()
                            .when(e.hidden, |d| d.text_color(theme::slate()))
                            .map(|d| match typing {
                                true => d.child(self.field_editor.clone()),
                                false => d
                                    .child(div().max_w_full().flex_none().truncate().child(name))
                                    .children(said.map(|said| {
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_color(theme::mist())
                                            .child(said)
                                    })),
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
                                        t("Locked: click to unlock")
                                    } else {
                                        t("Lock it in place")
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
                            if e.hidden { t("Show it") } else { t("Hide it") },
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
                            t("Delete it (Ctrl+Z brings it back)"),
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
                .child(heading(t("Layers")))
                .child(list);
        }
        let (icon_name, about, name) = match (&s.background, s.fill) {
            (Some(media), _) if crate::media::is_image(&media.path) => {
                ("image", t("Background picture"), file_name(&media.path))
            }
            (Some(media), _) if lucerna_media::is_lyric_video(&media.path) => (
                crate::background_bar::file_icon(&media.path),
                t("Background lyric video"),
                crate::background_bar::media_name(&media.path),
            ),
            (Some(media), _) => (
                crate::background_bar::file_icon(&media.path),
                t("Background"),
                background_name(&media.path),
            ),
            (None, Some(Fill::Gradient { .. })) => {
                ("palette", t("Background"), t("Gradient").into())
            }
            (None, Some(Fill::Color(_))) => ("palette", t("Background"), t("Color").into()),
            (None, None) => ("palette", t("Background"), t("Black").into()),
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
                        t("Take the video or picture away"),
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
            .child(heading(t("Layers")))
            .child(list)
    }

    fn element_settings(&self, e: &Element, cx: &mut Context<Self>) -> Div {
        let layout = self.designing_layout(cx);
        let title = match &e.kind {
            ElementKind::Text(_) => t("Text box"),
            ElementKind::Picture(p) if lucerna_core::qr_text(&p.path).is_some() => t("QR code"),
            ElementKind::Picture(_) => t("Picture"),
            ElementKind::Shape(_) => t("Shape"),
            ElementKind::Data(data) => look_of(data.look).1,
            ElementKind::Effect(_) => t("Effect"),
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
                        tf("Duplicate ({})", &[&key("D")]),
                        false,
                        true,
                    )
                    .size(px(28.0))
                    .on_click(cx.listener(|this, _, _, cx| this.duplicate_selected(cx))),
                )
                .child(
                    icon_button("delete", "trash-2", t("Delete (Del)"), false, true)
                        .size(px(28.0))
                        .on_click(cx.listener(|this, _, _, cx| this.delete_selected(cx))),
                ),
        );
        if e.text_box().is_some() && !layout {
            let name = self.selected_box_name(cx).unwrap_or_default();
            panel = panel.children((!name.is_empty()).then(|| {
                info_line(
                    t("Name"),
                    t(
                        "Layouts find a text box by its name. The \u{201c}Current and next \
                     words\u{201d} layout, for example, shows the box called Main text. If you \
                     change the name, pick the new one in the layout too: Outputs, Layouts, Text \
                     from.",
                    ),
                    div().w(px(150.0)).flex().child(self.boxed_field(
                        Field::BoxName,
                        placeholder_name(&name),
                        t("Name"),
                        cx,
                    )),
                )
            }));
        }
        // A box that slides fill in with their words can't show others.
        let placeholder = !layout && matches!(e.slot, Some(Slot::Placeholder(_)));
        if e.text_box().is_some() && !placeholder {
            panel = panel.child(line(
                t("Shows"),
                self.dropdown(
                    "box-source",
                    e.source
                        .as_ref()
                        .map_or(t("Your own words"), |s| Shows::of(s).name()),
                    150.0,
                    self.source_choices(cx),
                    cx,
                ),
            ));
            if let Some(source) = &e.source {
                let set = |e: &mut Element, source| e.set_source(Some(source));
                panel = panel.children(self.which_line("box-which", source, set, cx));
            }
        }
        if !layout && e.source.is_none() {
            panel = panel.children(self.placeholder_line(e, cx));
        }
        panel = self.condition_settings(panel, e, cx);
        panel = match &e.kind {
            ElementKind::Text(text) if !e.source.as_ref().is_some_and(BoxContent::is_picture) => {
                self.text_settings(panel, text, e.bounds.width, cx)
            }
            ElementKind::Text(_) => panel,
            ElementKind::Picture(p) => self.picture_settings(panel, p, cx),
            // Its colors, lines and corners are in the toolbar.
            ElementKind::Shape(_) => panel,
            ElementKind::Data(data) => self.data_settings(panel, data, cx),
            ElementKind::Effect(effect) => self.effect_settings(panel, *effect, cx),
        };
        panel
    }

    /// The names of the text boxes that slides and templates have, for a
    /// layout to pick one: those every template knows first.
    fn text_box_names(&self, cx: &gpui::App) -> Vec<String> {
        let document = self.document.read(cx);
        let names: Vec<String> = document
            .presentation()
            .items
            .iter()
            .flat_map(|i| &i.slides)
            .chain(
                document
                    .templates()
                    .iter()
                    .filter(|t| !crate::design_pages::for_messages(t))
                    .map(|t| &t.slide),
            )
            .flat_map(lucerna_core::box_names)
            .flatten()
            .collect();
        let known = [WORDS, "Title", REFERENCE, lucerna_core::CREDITS];
        let mut found = std::collections::BTreeMap::new();
        for name in names {
            found.entry(name.to_lowercase()).or_insert(name);
        }
        for name in known {
            found.remove(&name.to_lowercase());
        }
        let known = known.map(str::to_string).into_iter();
        known.chain(found.into_values()).collect()
    }

    /// Every variable: the operator's, then Lucerna's own.
    pub(crate) fn variable_names(&self, cx: &gpui::App) -> Vec<String> {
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

    /// The kinds of things a box can show besides its own words.
    pub(crate) fn source_kinds(&self, cx: &gpui::App) -> Vec<Shows> {
        if !self.designing_layout(cx) {
            return vec![Shows::Clock, Shows::Variable];
        }
        let mut kinds = Shows::ALL.to_vec();
        kinds.retain(|kind| !self.sources_of(*kind, cx).is_empty());
        kinds
    }

    /// The things of one kind that a box can show, with what tells them
    /// apart.
    pub(crate) fn sources_of(&self, kind: Shows, cx: &gpui::App) -> Vec<(String, BoxContent)> {
        let one = |source| vec![(String::new(), source)];
        let boxes = |make: fn(Option<TextPick>) -> BoxContent| {
            let named = self
                .text_box_names(cx)
                .into_iter()
                .map(|n| (placeholder_name(&n).into(), make(Some(TextPick::Named(n)))));
            named
                .chain(std::iter::once((t(ALL_BOXES).into(), make(None))))
                .collect()
        };
        match kind {
            Shows::LiveWords => boxes(|text_box| BoxContent::CurrentText { text_box }),
            Shows::NextWords => boxes(|text_box| BoxContent::NextText { text_box }),
            // Without the add-on there is nothing to pick.
            Shows::LiveChords | Shows::NextChords if !self.settings.read(cx).get().chords.on => {
                Vec::new()
            }
            Shows::LiveChords => one(BoxContent::CurrentChords),
            Shows::NextChords => one(BoxContent::NextChords),
            Shows::LiveSlide => one(BoxContent::CurrentSlide),
            Shows::NextSlide => one(BoxContent::NextSlide),
            Shows::Audience => one(BoxContent::Slide),
            Shows::Notes => one(BoxContent::Notes),
            Shows::ItemName => one(BoxContent::ItemName),
            Shows::AudienceStatus => one(BoxContent::AudienceStatus),
            Shows::Clock => ClockFormat::ALL
                .into_iter()
                .map(|f| (slide::clock(f), BoxContent::Clock(f)))
                .collect(),
            Shows::Timers => vec![
                (t("All that run").into(), BoxContent::Timers),
                (t("Those on screen").into(), BoxContent::ScreenTimers),
            ],
            Shows::Timer => {
                let timers = self.timers.read(cx).list();
                let timers = timers.iter();
                timers
                    .map(|t| (t.name.clone(), BoxContent::Timer(t.id)))
                    .collect()
            }
            Shows::Messages => one(BoxContent::Message),
            Shows::Output => {
                let outputs = self.outputs.read(cx).list();
                let outputs = outputs.iter();
                outputs
                    .map(|o| (o.name.clone(), BoxContent::OutputCopy(o.id)))
                    .collect()
            }
            Shows::Variable => self
                .variable_names(cx)
                .into_iter()
                .map(|n| (n.clone(), BoxContent::Variable(n)))
                .collect(),
        }
    }

    /// The choices for what a box shows, by kind.
    fn source_choices(&self, cx: &mut Context<Self>) -> Vec<Choice> {
        let mut choices = vec![choice(t("Your own words"), |this: &mut Self, _, cx| {
            this.edit_selected(cx, |e| e.set_source(None))
        })];
        for kind in self.source_kinds(cx) {
            let Some((_, first)) = self.sources_of(kind, cx).into_iter().next() else {
                continue;
            };
            choices.push(choice(kind.name(), move |this: &mut Self, _, cx| {
                let first = first.clone();
                this.edit_selected(cx, |e| {
                    if e.source.as_ref().map(Shows::of) != Some(kind) {
                        e.set_source(Some(first))
                    }
                })
            }));
        }
        choices
    }

    /// The line that picks which one of its kind `source` is, for kinds
    /// with more than one.
    fn which_line(
        &self,
        id: &'static str,
        source: &BoxContent,
        set: impl Fn(&mut Element, BoxContent) + Copy + 'static,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let kind = Shows::of(source);
        let label = kind.which()?;
        let all = self.sources_of(kind, cx);
        let now = all.iter().find(|(_, s)| s == source).map(|(n, _)| n);
        let now = match (now, source) {
            (Some(name), _) => name.clone(),
            // One that no slide or template has now.
            (
                None,
                BoxContent::CurrentText {
                    text_box: Some(pick),
                }
                | BoxContent::NextText {
                    text_box: Some(pick),
                },
            ) => match pick {
                TextPick::Nth(at) => tf("Text box {}", &[&(at + 1)]),
                TextPick::Named(name) => placeholder_name(name).to_string(),
            },
            (None, BoxContent::Variable(name)) => name.clone(),
            _ => t("It was deleted").into(),
        };
        let choices = all
            .into_iter()
            .map(|(name, source)| {
                choice(name, move |this: &mut Self, _, cx| {
                    let source = source.clone();
                    this.edit_selected(cx, |e| set(e, source))
                })
            })
            .collect();
        let informed = matches!(kind, Shows::LiveWords | Shows::NextWords);
        // The information icon takes some of the line.
        let width = if informed { 124.0 } else { 150.0 };
        let list = self.dropdown(id, now, width, choices, cx);
        Some(if informed {
            info_line(
                label,
                t(
                    "Every text box on a slide has a name. This shows the words of the box with the \
                 name you pick, and stays empty on slides without one.\n\
                 Main text is the verse, or the first text box of a slide. To give a box another \
                 name, select it in Prepare and type the name on the right. Then pick that name \
                 here.",
                ),
                list,
            )
        } else {
            line(label, list)
        })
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
        let mut choices = vec![choice(t("Always"), set(None))];
        if own {
            choices.push(choice(
                t("When this box isn\u{2019}t empty"),
                set(Some(Condition::FILLED)),
            ));
        }
        for kind in self.source_kinds(cx) {
            // Neither a picture of a slide nor the time is ever empty.
            let first = self.sources_of(kind, cx).into_iter().next();
            let Some((_, of)) = first.filter(|(_, of)| !of.is_picture()) else {
                continue;
            };
            if kind == Shows::Clock {
                continue;
            }
            let of = Some(of);
            choices.push(choice(
                tf("Depends on: {}", &[&kind.name()]),
                set(Some(Condition {
                    of,
                    test: Test::Filled,
                })),
            ));
        }
        let now = match &e.show_when {
            None => t("Always").to_string(),
            Some(Condition { of: None, .. }) => t("When not empty").into(),
            Some(Condition { of: Some(of), .. }) => Shows::of(of).name().into(),
        };
        panel = panel.child(info_line(
            t("Visible"),
            t(
                "When this shows on the screens: always, only while its own words aren\u{2019}t \
                 empty, or depending on something else, such as a variable. Here in the designer \
                 it always shows.",
            ),
            self.dropdown("show-when", now, 150.0, choices, cx),
        ));
        let Some(Condition { of: Some(of), test }) = &e.show_when else {
            return panel;
        };
        let which = |e: &mut Element, source| {
            if let Some(condition) = &mut e.show_when {
                condition.of = Some(source);
            }
        };
        panel = panel.children(self.which_line("show-which", of, which, cx));
        let name = |test: &Test| match test {
            Test::Filled => t("isn\u{2019}t empty"),
            Test::Empty => t("is empty"),
            Test::Is(_) => "is",
            Test::IsNot(_) => t("is not"),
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
            t("If it"),
            self.dropdown("show-test", name(test), 150.0, choices, cx),
        ));
        if matches!(test, Test::Is(_) | Test::IsNot(_)) {
            panel = panel.child(line(
                "",
                div().w(px(150.0)).flex().child(self.boxed_field(
                    Field::ShowValue,
                    &value,
                    t("Type the words"),
                    cx,
                )),
            ));
        }
        panel
    }

    /// Whether the box is a placeholder, and which.
    fn placeholder_line(&self, e: &Element, cx: &mut Context<Self>) -> Option<Div> {
        let names: &[&'static str] = match &e.kind {
            ElementKind::Text(_) => &[
                WORDS,
                "Title",
                REFERENCE,
                lucerna_core::CREDITS,
                lucerna_core::MESSAGE,
            ],
            ElementKind::Picture(_) => &["Picture"],
            ElementKind::Shape(_) | ElementKind::Data(_) | ElementKind::Effect(_) => return None,
        };
        let now = match &e.slot {
            Some(Slot::Placeholder(name)) => placeholder_name(name).to_string(),
            _ => t("No").to_string(),
        };
        let mut choices = vec![choice(t("No"), |this: &mut Self, _, cx| {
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
            t("Placeholder"),
            t(
                "In a template, a placeholder is a box each slide fills with its own words or picture. \
             For Bible verses, make one box Main text and another Bible reference. \
             A template with a Message box is listed as a look for messages. Everything \
             else looks the same on every slide.",
            ),
            self.dropdown("placeholder", now, 150.0, choices, cx),
        ))
    }

    /// How the element comes in when the slide is shown.
    /// How the selected thing comes in, for the ribbon.
    pub(crate) fn animation_tools(&self, one: Option<&Element>, cx: &mut Context<Self>) -> Div {
        let group = |tools| crate::ribbon::tall(t("Animations"), tools);
        let Some(element) = one else {
            return group(
                div()
                    .px_3()
                    .child(detail(t("Select one thing on the slide to animate it."))),
            );
        };
        let shown = element
            .entrance
            .map_or(t("None"), |e| entrance_name(e.kind));
        let mut choices = vec![choice(t("None"), |this: &mut Self, _, cx| {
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
        let labeled = |name: &'static str, control: Div| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(detail(name))
                .child(control)
        };
        let mut row = div().flex().items_end().gap_4().px_2().child(labeled(
            t("Comes in with"),
            self.dropdown("entrance", shown, 150.0, choices, cx),
        ));
        if let Some(e) = element.entrance {
            let seconds = |ms: u32| format!("{:.1} s", f64::from(ms) / 1000.0);
            row = row
                .child(labeled(
                    t("Duration"),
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
                .child(labeled(
                    t("Delay"),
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
                    crate::ui::push_button("entrance-play", Some("play"), t("Preview"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.play_entrances(cx))),
                );
        }
        group(row)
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
    fn tab_settings(&self, style: &TextStyle, room: f32, cx: &mut Context<Self>) -> Div {
        const MOST: usize = 8;
        let by_hand = !style.tabs.is_empty();
        let choices = vec![
            choice(t("Automatic"), |this: &mut Self, _, cx| {
                this.edit_text(cx, |t| t.style.tabs.clear())
            }),
            choice(t("Set by hand"), |this: &mut Self, window, cx| {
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
        let shown = if by_hand {
            t("Set by hand")
        } else {
            t("Automatic")
        };
        let mut out = div().flex().flex_col().gap_2().child(info_line(
            t("Columns"),
            t(
                "Press Tab between things to put them in columns, such as a date, a time and an \
             event. In a list, Tab at the start of a line makes it a sub-bullet and Shift+Tab \
             takes it back. Ctrl+Enter starts a new line without a new bullet.",
            ),
            self.dropdown("tab-stops", shown, 150.0, choices, cx),
        ));
        for (n, stop) in style.tabs.iter().copied().enumerate() {
            out = out.child(line(
                tf("Tab {}", &[&(n + 1)]),
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.stepper(
                        format!("tab-stop-{n}"),
                        (stop * room, 5.0),
                        tf("{} px", &[&format!("{:.0}", stop * room)]),
                        cx,
                        move |this, to, cx| {
                            this.edit_text(cx, |t| {
                                if let Some(stop) = t.style.tabs.get_mut(n) {
                                    *stop = (to / room).clamp(0.0, 1.0);
                                }
                            })
                        },
                    ))
                    .child(
                        crate::ui::icon_button(
                            format!("tab-stop-remove-{n}"),
                            "x",
                            t("Take this tab stop away"),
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
                crate::ui::push_button("tab-stop-add", Some("plus"), t("Add a tab stop"), false)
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

    fn text_settings(&self, panel: Div, text: &TextBox, width: f32, cx: &mut Context<Self>) -> Div {
        let st = &text.style;
        // How wide the words' room in the box is, in pixels.
        let room = (width * FULL.0 - st.padding * 2.0 * FULL.1).max(1.0);
        panel
            .child(
                switch("text-shrink", t("Shrink text to fit"), st.shrink_to_fit).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.edit_text(cx, |t| t.style.shrink_to_fit = !t.style.shrink_to_fit)
                    }),
                ),
            )
            .child(line(
                t("Scroll"),
                self.dropdown(
                    "text-scroll",
                    match st.scroll {
                        None => t("No"),
                        Some(s) if s.up => t("Up"),
                        Some(_) => t("To the left"),
                    },
                    150.0,
                    [
                        (t("No"), None),
                        (t("To the left"), Some(false)),
                        (t("Up"), Some(true)),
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
                    t("Speed"),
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
            .child(self.tab_settings(st, room, cx))
    }

    fn picture_settings(&self, panel: Div, p: &Picture, cx: &mut Context<Self>) -> Div {
        if let Some(text) = lucerna_core::qr_text(&p.path) {
            return self.qr_settings(panel, text, cx);
        }
        let zoom = 1.0 / p.crop.width.max(0.01);
        let path = p.path.clone();
        panel
            .child(line(
                t("Fit"),
                self.dropdown(
                    "picture-fit",
                    fit_name(p.fit),
                    150.0,
                    fit_choices(|this, fit, cx| this.edit_picture(cx, |p| p.fit = fit)),
                    cx,
                ),
            ))
            .child(line(
                t("Zoom in"),
                self.stepper(
                    "picture-zoom",
                    (zoom, 0.1),
                    format!("{zoom:.1}\u{00d7}"),
                    cx,
                    move |this, to, cx| this.edit_picture(cx, |p| zoom_crop(p, to.max(1.0) / zoom)),
                ),
            ))
            .child(
                crate::ui::push_button("picture-behind", None, t("Make it the background"), false)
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

    fn qr_settings(&self, panel: Div, text: &str, cx: &mut Context<Self>) -> Div {
        panel.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(detail(t("Opens")))
                        .child(crate::present::info(
                            "qr-about",
                            t(
                                "A web address, or any text. Phones that scan the code open it. \
                                 Try it with your phone before the event: a code needs about a \
                                 fifth of the screen to scan from far back.",
                            ),
                        )),
                )
                .child(div().flex().child(self.field(
                    Field::QrText,
                    text,
                    "https://example.com",
                    cx,
                ))),
        )
    }

    /// What is behind everything: a color or blend, and a video or picture.
    fn background_settings(&self, s: &Slide, cx: &mut Context<Self>) -> Div {
        if self.designing_overlay(cx) {
            return part().child(detail(
                t("What is under the overlay shows wherever it has nothing. Click a box to change it, \
                 or add one from the toolbar."),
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
        let mut panel = part().child(heading(t("Background")));
        if self.design_item(cx).is_some_and(|i| i.song.is_some()) {
            let credits = self.on_credits_design(cx);
            panel = panel.child(detail(if credits {
                t("Only behind the credits.")
            } else {
                t("The same behind the whole song.")
            }));
        }
        panel = panel
            .child(line(
                t("Color"),
                self.color_button("slide-color", HexTarget::Slide, color, cx),
            ))
            .child(line(t("Gradient"), div()))
            .child(blends);
        if let Some(Fill::Gradient { from, to, angle }) = s.fill {
            panel = panel
                .child(line(
                    t("From"),
                    self.color_button("blend-from", HexTarget::BlendFrom, Some(from), cx),
                ))
                .child(line(
                    t("To"),
                    self.color_button("blend-to", HexTarget::BlendTo, Some(to), cx),
                ))
                .child(line(
                    t("Direction"),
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
                    t("Video or picture\u{2026}"),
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
                            t("Choose another file"),
                            false,
                            true,
                        )
                        .size(px(28.0))
                        .on_click(cx.listener(|this, _, _, cx| this.choose_background(cx))),
                    ),
            )
            .child(line(
                t("Fit"),
                self.dropdown(
                    "media-fit",
                    fit_name(media.fit),
                    150.0,
                    fit_choices(move |this, fit, cx| set(this, cx, &|m| m.fit = fit)),
                    cx,
                ),
            ))
            .child(line(
                t("Brightness"),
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
                t("Contrast"),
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
                t("Saturation"),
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
                t("Blur"),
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
                    t("Back to the original"),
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
            AtEnd::Hold => t("Keep the last picture"),
            AtEnd::Next => t("Go to the next slide"),
            AtEnd::Clear => t("Clear it"),
        };
        panel = panel.child(switch("media-loop", t("Loop"), media.looping).on_click(
            cx.listener(move |this, _, _, cx| set(this, cx, &|m| m.looping = !m.looping)),
        ));
        if !media.looping {
            panel = panel.child(line(
                t("At the end"),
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
                t("Start at"),
                self.boxed_field(Field::MediaTime(false), &time(media.start_ms), "0:00", cx),
            ))
            .child(line(
                t("End at"),
                self.boxed_field(
                    Field::MediaTime(true),
                    &time(media.end_ms),
                    t("Its end"),
                    cx,
                ),
            ))
            .child(line(
                t("Sound level"),
                self.stepper(
                    "media-trim",
                    (media.trim_db as f32, 1.0),
                    tf("{} dB", &[&format!("{:+}", media.trim_db)]),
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
    pub(crate) fn transition_tools(&self, s: &Slide, cx: &mut Context<Self>) -> Div {
        use crate::outputs_screen::{FADES, fade_label};
        let whole = self.design_item(cx).and_then(|i| i.fade_ms);
        let item = self.design.as_ref().map_or(0, |d| d.cursor.item);
        let default = t("Output\u{2019}s own");
        let mut for_slide = vec![choice(
            t("As the presentation"),
            |this: &mut Self, _, cx| this.design_edit(cx, |s, _| s.cue.fade_ms = None),
        )];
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
        let row = |name: &'static str, control: Div| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(66.0))
                        .text_size(px(12.0))
                        .text_color(theme::mist())
                        .child(name),
                )
                .child(control)
        };
        crate::toolbar::tools(
            t("Transition"),
            row(
                t("This slide"),
                self.dropdown(
                    "slide-fade",
                    s.cue
                        .fade_ms
                        .map_or(t("As the presentation").into(), fade_label),
                    150.0,
                    for_slide,
                    cx,
                ),
            )
            .child(crate::present::info(
                "transition",
                t(
                    "How a slide takes over from the one before it. Set it for the whole \
                 presentation, and differently for single slides. Left alone, each output uses \
                 the one set on the Outputs screen.",
                ),
            )),
            row(
                t("Every slide"),
                self.dropdown(
                    "item-fade",
                    whole.map_or(default.into(), fade_label),
                    150.0,
                    for_all,
                    cx,
                ),
            ),
        )
    }

    /// What happens by itself when the slide goes on screen.
    fn slide_start(&self, s: &Slide, cx: &mut Context<Self>) -> Div {
        part()
            .child(heading(t("When this slide starts")))
            .child(self.slide_steps(crate::actions_screen::Home::Designed, &s.cue.steps, cx))
    }

    /// The sound that plays with the slide, for the ribbon.
    pub(crate) fn sound_button(&self, sound: Option<&str>, cx: &mut Context<Self>) -> Div {
        let shown = sound.map_or(t("Choose\u{2026}").to_string(), |p| {
            file_name(p).chars().take(16).collect()
        });
        div()
            .flex()
            .items_center()
            .child(
                crate::ui::push_button("slide-sound", Some("music"), shown, false)
                    .h(px(28.0))
                    .text_size(px(12.0))
                    .on_click(cx.listener(|this, _, _, cx| this.choose_sound(cx))),
            )
            .children(sound.is_some().then(|| {
                icon_button("slide-sound-remove", "x", t("No sound"), false, true)
                    .size(px(28.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.design_edit(cx, |s, _| {
                            s.cue.audio = None;
                            s.cue.next_after_sound = false;
                        })
                    }))
            }))
    }

    fn slide_notes(&self, _: &mut Context<Self>) -> Div {
        part()
            .child(heading(t("Notes for the stage")))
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

    pub(crate) fn choose_background(&mut self, cx: &mut Context<Self>) {
        self.choose_file(t("Put behind the slide"), cx, |this, path, cx| {
            this.design_edit(cx, |s, _| s.background = Some(MediaRef::looping(path)))
        });
    }

    fn choose_sound(&mut self, cx: &mut Context<Self>) {
        self.choose_file(t("Play with the slide"), cx, |this, path, cx| {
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

    /// The name of the selected text box.
    fn selected_box_name(&self, cx: &gpui::App) -> Option<String> {
        let at = self.design.as_ref()?.selected?;
        let names = lucerna_core::box_names(&self.design_slide(cx)?);
        names.into_iter().nth(at).flatten()
    }

    /// Gives something in the layer list the name the operator typed.
    fn name_layer(&mut self, at: usize, typed: &str, cx: &mut Context<Self>) {
        let layout = self.designing_layout(cx);
        self.design_edit(cx, |s, _| {
            let now = lucerna_core::box_names(s).into_iter().nth(at).flatten();
            let Some(now) = now.filter(|_| !layout) else {
                if let Some(e) = s.elements.get_mut(at) {
                    e.name = typed.trim().to_string();
                }
                return;
            };
            let name = lucerna_core::kept_name(typed);
            if name != now {
                // The others stay what they are, also when this was the
                // main text.
                lucerna_core::keep_names(s);
                s.elements[at].name = name.to_string();
            }
        });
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
            Field::LayerName(at) => self.name_layer(at, text, cx),
            Field::BoxName => {
                if let Some(at) = self.design.as_ref().and_then(|d| d.selected) {
                    self.name_layer(at, text, cx);
                }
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
pub(crate) fn percent_of(value: f32) -> String {
    let tenths = (value * 1000.0).round() / 10.0;
    format!("{tenths}%")
}

/// A percentage as a part of 1.
pub(crate) fn unit(percent: f32) -> f32 {
    (percent / 100.0).clamp(0.0, 1.0)
}

/// Milliseconds as a stepper takes them: seconds, in tenths.
fn secs(ms: u32) -> (f32, f32) {
    (ms as f32 / 1000.0, 0.1)
}

fn fit_name(fit: PictureFit) -> &'static str {
    match fit {
        PictureFit::Fill => t("Fill"),
        PictureFit::Fit => t("Show it all"),
        PictureFit::Stretch => t("Stretch"),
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
