//! Draws an output layout from core: its boxes placed on a screen of a
//! given size. Output windows and the operator's previews both use it, so
//! the preview is what the display shows.

use gpui::{Div, FontWeight, Pixels, Size, div, prelude::*, px, relative, size};
use lucerna_core::{AudienceView, BoxContent, Layout, LiveSnapshot, StageView};

use crate::{slide, slide::Backdrop, theme, timers::TimerView};

/// What a layout needs beyond the snapshot: the background picture for
/// slide boxes, already worked out by the media layer.
pub struct Inputs<'a> {
    /// The live snapshot.
    pub snapshot: &'a LiveSnapshot,
    /// The background layer's picture, if any.
    pub backdrop: Option<Backdrop>,
    /// The timers.
    pub timers: &'a [TimerView],
}

/// The size, within `area`, of a screen with the shape of `resolution`
/// (`None` fills `area`).
pub fn screen_size(area: Size<Pixels>, resolution: Option<(u32, u32)>) -> Size<Pixels> {
    let Some((w, h)) = resolution else {
        return area;
    };
    let aspect = w.max(1) as f32 / h.max(1) as f32;
    let width = f32::from(area.width).max(1.0);
    let height = f32::from(area.height).max(1.0);
    if width / height > aspect {
        size(px(height * aspect), px(height))
    } else {
        size(px(width), px(width / aspect))
    }
}

/// `layout` drawn on a screen of `screen` size.
pub fn draw(layout: &Layout, inputs: Inputs<'_>, screen: Size<Pixels>) -> Div {
    let width = f32::from(screen.width);
    let height = f32::from(screen.height);
    let mut root = div()
        .relative()
        .flex_none()
        .w(screen.width)
        .h(screen.height)
        .overflow_hidden()
        .bg(if layout.id == lucerna_core::DEFAULT_LAYOUT {
            theme::output_black()
        } else {
            theme::midnight_navy()
        })
        .font_family(theme::FONT)
        .text_color(theme::soft_white());
    for b in &layout.boxes {
        let r = b.bounds;
        let area = size(px(r.width * width), px(r.height * height));
        root = root.child(
            div()
                .absolute()
                .left(px(r.x * width))
                .top(px(r.y * height))
                .w(area.width)
                .h(area.height)
                .flex()
                .items_center()
                .justify_center()
                .child(content(&b.content, &inputs, area, height)),
        );
    }
    root
}

fn content(content: &BoxContent, inputs: &Inputs<'_>, area: Size<Pixels>, screen: f32) -> Div {
    let snapshot = inputs.snapshot;
    match content {
        BoxContent::Slide => {
            let view = AudienceView::from_snapshot(snapshot);
            if view.blanked {
                return div().size_full().bg(theme::output_black());
            }
            slide::canvas_with_video(
                &view.elements,
                view.fill,
                inputs.backdrop.clone(),
                slide::fit(area),
            )
        }
        BoxContent::CurrentSlide | BoxContent::NextSlide => {
            let view = StageView::from_snapshot(snapshot);
            let pick = if matches!(content, BoxContent::CurrentSlide) {
                view.current
            } else {
                view.next
            };
            let fill = pick.as_ref().and_then(|s| s.fill);
            let elements = pick.map(|s| s.elements).unwrap_or_default();
            slide::canvas(&elements, fill, slide::fit(area))
        }
        BoxContent::Clock => {
            let clock = jiff::Zoned::now().strftime("%H:%M:%S").to_string();
            words(&clock, area, screen, Style::Clock)
        }
        BoxContent::CurrentText { .. } => words(
            &content.text(snapshot).unwrap_or_default(),
            area,
            screen,
            Style::Current,
        ),
        BoxContent::NextText { .. } => words(
            &content.text(snapshot).unwrap_or_default(),
            area,
            screen,
            Style::Next,
        ),
        BoxContent::Notes => {
            let text = content.text(snapshot).unwrap_or_default();
            if text.is_empty() {
                words("No notes", area, screen, Style::Quiet)
            } else {
                words(&text, area, screen, Style::Notes)
            }
        }
        BoxContent::Timers => {
            let running: Vec<&TimerView> = inputs.timers.iter().filter(|t| t.running).collect();
            timer_rows(&running, area, screen)
        }
        BoxContent::ScreenTimers => {
            let shown: Vec<&TimerView> = inputs.timers.iter().filter(|t| t.on_screen).collect();
            if shown.is_empty() {
                return div();
            }
            div()
                .size_full()
                .rounded(px(f32::from(area.height) * 0.15))
                .bg(theme::midnight_navy().opacity(0.8))
                .child(timer_rows(&shown, area, screen))
        }
        BoxContent::ItemName | BoxContent::AudienceStatus => words(
            &content.text(snapshot).unwrap_or_default(),
            area,
            screen,
            Style::Label,
        ),
    }
}

/// Timers as rows of name and time, sized to fill the box. Times past
/// their end show in red.
fn timer_rows(timers: &[&TimerView], area: Size<Pixels>, screen: f32) -> Div {
    let width = f32::from(area.width);
    let height = f32::from(area.height);
    let count = timers.len().max(1) as f32;
    let longest = timers
        .iter()
        .map(|t| t.name.chars().count() + t.text.chars().count() + 2)
        .max()
        .unwrap_or(1) as f32;
    let text_size = (width * 0.95 / (longest * 0.55))
        .min(height * 0.9 / (count * 1.2))
        .min(screen * 0.3)
        .max(6.0);
    div()
        .size_full()
        .flex()
        .flex_col()
        .justify_center()
        .items_center()
        .overflow_hidden()
        .text_size(px(text_size))
        .line_height(relative(1.2))
        .children(timers.iter().map(|t| {
            div()
                .flex()
                .gap(px(text_size * 0.5))
                .child(div().text_color(theme::mist()).child(t.name.clone()))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if t.overtime {
                            gpui::hsla(0.0, 0.75, 0.6, 1.0)
                        } else {
                            theme::soft_white()
                        })
                        .child(t.text.clone()),
                )
        }))
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Current,
    Next,
    Notes,
    Clock,
    Label,
    Quiet,
}

/// Words sized to fill their box: as large as fits both the number of
/// lines and the longest line, and never larger than the style allows.
fn words(text: &str, area: Size<Pixels>, screen: f32, style: Style) -> Div {
    let width = f32::from(area.width);
    let height = f32::from(area.height);
    let lines: Vec<&str> = text.lines().collect();
    let count = lines.len().max(1) as f32;
    let longest = lines
        .iter()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    // Inter's average letter is about half its size wide.
    let by_width = width * 0.95 / (longest * 0.52);
    let by_height = height * 0.95 / (count * 1.2);
    let cap = match style {
        Style::Current => screen * 0.12,
        Style::Next => screen * 0.07,
        Style::Notes => screen * 0.05,
        Style::Clock => height * 0.8,
        Style::Label | Style::Quiet => (height * 0.7).min(screen * 0.05),
    };
    let text_size = by_width.min(by_height).min(cap).max(6.0);
    let (color, weight) = match style {
        Style::Current => (theme::soft_white(), FontWeight::BOLD),
        Style::Next => (theme::mist(), FontWeight::SEMIBOLD),
        Style::Notes => (theme::gold_light(), FontWeight::NORMAL),
        Style::Clock => (theme::soft_white(), FontWeight::BOLD),
        Style::Label => (theme::mist(), FontWeight::NORMAL),
        Style::Quiet => (theme::slate(), FontWeight::NORMAL),
    };
    let left = matches!(style, Style::Label | Style::Notes | Style::Quiet);
    // A clock in a header strip sits at the right; a big one is centred.
    let right = style == Style::Clock && height < screen * 0.15;
    div()
        .size_full()
        .flex()
        .flex_col()
        .justify_center()
        .when(left, |d| d.items_start())
        .when(right, |d| d.items_end())
        .when(!left && !right, |d| d.items_center().text_center())
        .overflow_hidden()
        .text_size(px(text_size))
        .line_height(relative(1.2))
        .font_weight(weight)
        .text_color(color)
        .children(lines.into_iter().map(|line| div().child(line.to_string())))
}
