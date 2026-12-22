//! Draws an output layout from core: its boxes placed on a screen of a
//! given size. Output windows and the operator's previews both use it, so
//! the preview is what the display shows.

use gpui::{Div, FontWeight, Pixels, Size, div, prelude::*, px, relative, size};
use lucerna_core::{AudienceView, BoxContent, Layout, LiveSnapshot, Slide, StageView};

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
    /// Every output with its layout, for boxes that copy one.
    pub outputs: &'a [(u32, Layout)],
    /// The change of slide going on, if any.
    pub motion: Option<&'a Motion>,
}

/// A slide coming in after another on an output.
pub struct Motion {
    /// What was shown before.
    pub from: std::sync::Arc<LiveSnapshot>,
    /// The background then.
    pub from_backdrop: Option<Backdrop>,
    /// Milliseconds since the change.
    pub elapsed: u32,
    /// How long the output fades between slides, in milliseconds.
    pub fade: u32,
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
    if let Some(design) = &layout.design {
        return draw_design(design, &inputs, screen);
    }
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

/// A layout the operator made: each box shows its own words or picture, or
/// its source in the box's own look.
fn draw_design(design: &Slide, inputs: &Inputs<'_>, screen: Size<Pixels>) -> Div {
    let width = f32::from(screen.width);
    let height = f32::from(screen.height);
    let mut root = slide::canvas(&[], design.fill, screen).font_family(theme::FONT);
    for element in design.elements.iter().filter(|e| !e.hidden) {
        let words = match &element.source {
            None => {
                let filled = lucerna_core::fill_elements(
                    std::slice::from_ref(element),
                    &inputs.snapshot.variables,
                );
                root = root.children(filled.iter().map(|e| slide::draw(e, width, height)));
                continue;
            }
            Some(source) if source.is_picture() => {
                let r = element.bounds;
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
                        .child(content(source, inputs, area, height)),
                );
                continue;
            }
            Some(source) => source_words(source, inputs),
        };
        let late = matches!(element.source, Some(BoxContent::Timer(id))
            if inputs.timers.iter().any(|t| t.id == id && t.overtime));
        let mut shown = element.clone();
        if let Some(text) = shown.text_box_mut() {
            let mut run = text
                .runs
                .first()
                .cloned()
                .unwrap_or_else(|| lucerna_core::Run::plain(""));
            run.text = words;
            text.runs = vec![run];
            if late {
                text.style.color = lucerna_core::Color::rgb(235, 87, 87);
            }
        }
        root = root.child(slide::draw(&shown, width, height));
    }
    root
}

/// What a box shows as words.
pub(crate) fn source_words(source: &BoxContent, inputs: &Inputs<'_>) -> String {
    match source {
        BoxContent::Clock => jiff::Zoned::now().strftime("%-I:%M:%S").to_string(),
        BoxContent::Timer(id) => inputs
            .timers
            .iter()
            .find(|t| t.id == *id)
            .map(|t| t.text.clone())
            .unwrap_or_default(),
        BoxContent::Timers | BoxContent::ScreenTimers => inputs
            .timers
            .iter()
            .filter(|t| match source {
                BoxContent::Timers => t.running,
                _ => t.on_screen,
            })
            .map(|t| format!("{} {}", t.name, t.text))
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.text(inputs.snapshot).unwrap_or_default(),
    }
}

fn content(content: &BoxContent, inputs: &Inputs<'_>, area: Size<Pixels>, screen: f32) -> Div {
    let snapshot = inputs.snapshot;
    match content {
        BoxContent::Slide => {
            let view = AudienceView::from_snapshot(snapshot);
            let fitted = slide::fit(area);
            slide_coming_in(&view, inputs, fitted)
                // Messages and logos lie over the slide.
                .children(
                    snapshot
                        .overlays
                        .iter()
                        .filter(|_| !view.blanked)
                        .map(|overlay| {
                            let elements = lucerna_core::fill_elements(
                                &overlay.slide.elements,
                                &snapshot.variables,
                            );
                            div().absolute().size_full().children(
                                elements.iter().filter(|e| !e.hidden).map(|e| {
                                    slide::draw(
                                        e,
                                        f32::from(fitted.width),
                                        f32::from(fitted.height),
                                    )
                                }),
                            )
                        }),
                )
        }
        BoxContent::OutputCopy(id) => {
            let Some((_, layout)) = inputs.outputs.iter().find(|(o, _)| o == id) else {
                return div();
            };
            draw(
                layout,
                Inputs {
                    snapshot,
                    backdrop: inputs.backdrop.clone(),
                    timers: inputs.timers,
                    // A copy of a copy stops there, so two outputs that
                    // copy each other don't go on forever.
                    outputs: &[],
                    motion: inputs.motion,
                },
                slide::fit(area),
            )
        }
        BoxContent::Timer(_) => words(&source_words(content, inputs), area, screen, Style::Clock),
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

/// The live slide, with the one before it still going while the output
/// fades. What both slides have stays as it is.
fn slide_coming_in(view: &AudienceView, inputs: &Inputs<'_>, fitted: Size<Pixels>) -> Div {
    let (w, h) = (f32::from(fitted.width), f32::from(fitted.height));
    let Some(motion) = inputs.motion else {
        return slide::canvas_with_video(
            &view.elements,
            view.fill,
            inputs.backdrop.clone(),
            fitted,
        );
    };
    let fade = if motion.elapsed >= motion.fade {
        1.0
    } else {
        motion.elapsed as f32 / motion.fade as f32
    };
    let old = AudienceView::from_snapshot(&motion.from);
    let mut root = slide::canvas_with_video(&[], view.fill, inputs.backdrop.clone(), fitted);
    if fade < 1.0 {
        let same_behind = old.fill == view.fill
            && old.blanked == view.blanked
            && motion.from.background == inputs.snapshot.background;
        if !same_behind {
            root = root.child(slide::faded(1.0 - fade).child(slide::canvas_with_video(
                &[],
                old.fill,
                motion.from_backdrop.clone(),
                fitted,
            )));
        }
        root = root.children(
            old.elements
                .iter()
                .filter(|e| !e.hidden && !view.elements.contains(e))
                .map(|e| slide::faded(1.0 - fade).child(slide::draw(e, w, h))),
        );
    }
    root.children(view.elements.iter().filter(|e| !e.hidden).map(|e| {
        if old.elements.contains(e) {
            slide::draw(e, w, h)
        } else {
            slide::draw_coming_in(e, w, h, motion.elapsed, fade)
        }
    }))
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
    // A clock in a header strip sits at the right; a big one is centered.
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
