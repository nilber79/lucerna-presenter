//! Draws an output layout from core: its boxes placed on a screen of a
//! given size. Output windows and the operator's previews both use it, so
//! the preview is what the display shows.

use crate::language::{t, tf};
use gpui::{Div, FontWeight, Pixels, Size, div, prelude::*, px, relative, size};
use lucerna_core::{
    AudienceView, BoxContent, Element, Layout, LiveSnapshot, OverlayKind, OverlayPlace, StageView,
    TextPick, chords::Sung,
};

use crate::{slide, slide::Backdrop, theme::output as theme, timers::TimerView};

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
    /// The output's id, for what lies over this one only.
    pub output: Option<u32>,
    /// Whether words that scroll do so here.
    pub moving: bool,
    /// What the operator drew over the slide, and its zoom.
    pub marks: Option<&'a crate::marks::Marks>,
    /// Whether slides show without what is behind them.
    pub bare: bool,
}

impl Inputs<'_> {
    fn draw(&self, element: &Element, width: f32, height: f32) -> Div {
        if self.moving {
            slide::draw_moving(element, width, height)
        } else {
            slide::draw(element, width, height)
        }
    }
}

/// Whether words scroll on this output now, so it has to be drawn over and
/// over.
pub fn scrolls(layout: &Layout, snapshot: &LiveSnapshot, output: Option<u32>) -> bool {
    let any = |elements: &[Element]| {
        elements
            .iter()
            .any(|e| !e.hidden && e.text_box().is_some_and(|t| t.style.scroll.is_some()))
    };
    let slides = layout.shows_slides();
    slides && snapshot.shows_slide() && snapshot.current_slide().is_some_and(|s| any(&s.elements))
        || layout.design.as_ref().is_some_and(|d| any(&d.elements))
        || snapshot.overlays.iter().any(|o| {
            let here =
                layout.takes_overlay(o, output) || slides && o.place == OverlayPlace::Audience;
            here && any(&o.slide.elements)
        })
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
        let root = slide::canvas(&[], design.fill, screen)
            .font_family(theme::FONT)
            .children(design_elements(&design.elements, &inputs, screen));
        return root.children(overlays_on(layout, &inputs, screen));
    }
    let mut root = div()
        .relative()
        .flex_none()
        .w(screen.width)
        .h(screen.height)
        .overflow_hidden()
        .bg(if layout.id == lucerna_core::DEFAULT_LAYOUT {
            crate::matte::ground()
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
    root.children(overlays_on(layout, &inputs, screen))
}

/// What lies over the whole of this output.
fn overlays_on(layout: &Layout, inputs: &Inputs<'_>, screen: Size<Pixels>) -> Vec<Div> {
    let black = inputs.snapshot.blanked && layout.shows_slides();
    let boxed = layout.has_message_box();
    inputs
        .snapshot
        .overlays
        .iter()
        .filter(|o| !black && layout.takes_overlay(o, inputs.output))
        .filter(|o| !(boxed && o.kind == OverlayKind::Message))
        .map(|o| over(&o.slide.elements, inputs, screen))
        .collect()
}

/// An overlay's elements over a screen of this size.
pub fn over(elements: &[Element], inputs: &Inputs<'_>, screen: Size<Pixels>) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .font_family(theme::FONT)
        .children(design_elements(elements, inputs, screen))
}

/// The elements of a layout or overlay the operator made: each box shows
/// its own words or picture, or its source in the box's own look.
fn design_elements(elements: &[Element], inputs: &Inputs<'_>, screen: Size<Pixels>) -> Vec<Div> {
    let width = f32::from(screen.width);
    let height = f32::from(screen.height);
    let mut drawn = Vec::new();
    for element in elements.iter().filter(|e| !e.hidden) {
        // In the designer and in pictures of a design, every box shows.
        let designing = inputs.output.is_none();
        if !designing && !shows_now(element, inputs) {
            continue;
        }
        let words = match &element.source {
            None => {
                let mut element = element.clone();
                element.show_when = None;
                let filled = lucerna_core::fill_elements(
                    std::slice::from_ref(&element),
                    &inputs.snapshot.variables,
                );
                drawn.extend(filled.iter().map(|e| inputs.draw(e, width, height)));
                continue;
            }
            Some(source) if source.is_picture() => {
                let r = element.bounds;
                let area = size(px(r.width * width), px(r.height * height));
                drawn.push(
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
            Some(source @ (BoxContent::CurrentChords | BoxContent::NextChords))
                if element.text_box().is_some() && chord_lines(source, inputs).is_some() =>
            {
                drawn.push(with_chords(element, source, inputs, screen));
                continue;
            }
            Some(source) => match source_words(source, inputs) {
                words if designing && words.trim().is_empty() => sample_words(source, inputs),
                words => words,
            },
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
            // On an output, a box with nothing to say isn't there at all.
            if inputs.output.is_some() && words.trim().is_empty() {
                text.style.remove_panel();
            }
            run.text = words;
            text.runs = vec![run];
            if late {
                text.style.color = lucerna_core::Color::rgb(235, 87, 87);
            }
        }
        drawn.push(inputs.draw(&shown, width, height));
    }
    drawn
}

/// The words with chords of a box, or some to design with while there are
/// none.
fn chord_lines(source: &BoxContent, inputs: &Inputs<'_>) -> Option<Vec<Vec<Sung>>> {
    let lines = source.chords(inputs.snapshot);
    if lines.is_some() || inputs.output.is_some() || !source_words(source, inputs).is_empty() {
        return lines;
    }
    let chart = match source {
        BoxContent::NextChords => t("[C]The words that\n[D]come [G]next"),
        _ => t("[G]The words on\nthe [D]screens [Em]now"),
    };
    let (words, chords) = lucerna_core::chords::split(chart);
    let lines = words.lines().zip(&chords);
    Some(
        lines
            .map(|(words, chords)| lucerna_core::chords::sung(words, chords))
            .collect(),
    )
}

/// A box with the words and chords of a song, in the look of the box.
fn with_chords(
    element: &Element,
    source: &BoxContent,
    inputs: &Inputs<'_>,
    screen: Size<Pixels>,
) -> Div {
    let (width, height) = (f32::from(screen.width), f32::from(screen.height));
    // The box itself, without words.
    let mut empty = element.clone();
    empty.source = None;
    if let Some(text) = empty.text_box_mut() {
        text.set_text("");
    }
    let r = element.bounds;
    let area = size(px(r.width * width), px(r.height * height));
    let words = element.text_box().zip(chord_lines(source, inputs));
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(inputs.draw(&empty, width, height))
        .children(words.map(|(text, lines)| {
            div()
                .absolute()
                .left(px(r.x * width))
                .top(px(r.y * height))
                .child(crate::chord_view::draw(lines, &text.style, area, height))
        }))
}

/// Whether an element is on the screens now, by its condition.
fn shows_now(element: &Element, inputs: &Inputs<'_>) -> bool {
    let Some(condition) = &element.show_when else {
        return true;
    };
    let there = |yes: bool| if yes { "yes" } else { "" }.to_string();
    let words = match condition.of.as_ref().or(element.source.as_ref()) {
        None => match element.words() {
            Some(words) => lucerna_core::fill(&words, &inputs.snapshot.variables),
            None => return true,
        },
        Some(BoxContent::CurrentSlide) => there(inputs.snapshot.shows_slide()),
        Some(BoxContent::NextSlide) => {
            there(StageView::from_snapshot(inputs.snapshot).next.is_some())
        }
        Some(source) if source.is_picture() => return true,
        Some(source) => source_words(source, inputs),
    };
    condition.holds(&words)
}

/// What a box could say, for the designer while it has nothing to say.
fn sample_words(source: &BoxContent, inputs: &Inputs<'_>) -> String {
    let main = |text_box: &Option<TextPick>| match text_box {
        Some(TextPick::Named(name)) => name == lucerna_core::WORDS,
        Some(TextPick::Nth(_)) => false,
        None => true,
    };
    match source {
        BoxContent::CurrentChords => t("The words on\nthe screens now").into(),
        BoxContent::NextChords => t("The words that\ncome next").into(),
        BoxContent::CurrentText { text_box } if main(text_box) => {
            t("The words on\nthe screens now").into()
        }
        BoxContent::NextText { text_box } if main(text_box) => {
            t("The words that\ncome next").into()
        }
        BoxContent::CurrentText { text_box } => match text_box {
            Some(TextPick::Named(name)) => {
                tf("{} now", &[&crate::designer::placeholder_name(name)])
            }
            _ => t("Words now").into(),
        },
        BoxContent::NextText { text_box } => match text_box {
            Some(TextPick::Named(name)) => {
                tf("{} next", &[&crate::designer::placeholder_name(name)])
            }
            _ => t("Words next").into(),
        },
        BoxContent::Notes => t("Notes for the stage").into(),
        BoxContent::ItemName => t("Song name \u{00b7} 1 of 8").into(),
        BoxContent::AudienceStatus => t("The audience sees the slide").into(),
        BoxContent::Timers | BoxContent::ScreenTimers => inputs
            .timers
            .first()
            .map_or(t("Countdown 5:00").into(), |t| {
                format!("{} {}", t.name, t.text)
            }),
        BoxContent::Timer(_) => "5:00".into(),
        BoxContent::Message => t("A message to this screen").into(),
        BoxContent::Variable(name) => crate::variables::sample(name),
        _ => String::new(),
    }
}

/// What a box shows as words.
pub(crate) fn source_words(source: &BoxContent, inputs: &Inputs<'_>) -> String {
    match source {
        BoxContent::Clock(format) => slide::clock(*format),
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
        BoxContent::Message => messages(inputs),
        BoxContent::ItemName => crate::chord_view::item_name(inputs.snapshot),
        other => other.text(inputs.snapshot).unwrap_or_default(),
    }
}

/// The words of the messages to this output, the newest last.
fn messages(inputs: &Inputs<'_>) -> String {
    let layout = inputs
        .output
        .and_then(|id| inputs.outputs.iter().find(|(o, _)| *o == id));
    inputs
        .snapshot
        .overlays
        .iter()
        .filter(|o| o.kind == OverlayKind::Message)
        .filter(|o| match (layout, &o.place) {
            (Some((id, layout)), _) => layout.takes_overlay(o, Some(*id)),
            (None, place) => *place == OverlayPlace::Stage,
        })
        .map(|o| {
            lucerna_core::fill(
                &lucerna_core::layout::slide_text(&o.slide, None),
                &inputs.snapshot.variables,
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn content(content: &BoxContent, inputs: &Inputs<'_>, area: Size<Pixels>, screen: f32) -> Div {
    let snapshot = inputs.snapshot;
    match content {
        BoxContent::Slide => {
            let view = AudienceView::from_snapshot(snapshot);
            let fitted = slide::fit(area);
            let marks = inputs.marks.filter(|m| !view.blanked && !m.is_empty());
            let slide = match marks {
                Some(marks) => {
                    crate::marks::over(marks, fitted, |whole| slide_coming_in(&view, inputs, whole))
                }
                None => slide_coming_in(&view, inputs, fitted),
            };
            slide
                // Messages and logos lie over the slide.
                .children(
                    snapshot
                        .overlays
                        .iter()
                        .filter(|o| !view.blanked && o.place == OverlayPlace::Audience)
                        .map(|o| over(&o.slide.elements, inputs, fitted)),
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
                    output: Some(*id),
                    moving: inputs.moving,
                    marks: inputs.marks,
                    bare: inputs.bare,
                },
                slide::fit(area),
            )
        }
        BoxContent::Timer(_) => words(&source_words(content, inputs), area, screen, Style::Clock),
        BoxContent::Message => words(&messages(inputs), area, screen, Style::Current),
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
        BoxContent::Clock(format) => words(&slide::clock(*format), area, screen, Style::Clock),
        BoxContent::CurrentChords | BoxContent::NextChords => {
            let next = matches!(content, BoxContent::NextChords);
            let text = content.text(snapshot).unwrap_or_default();
            // Words without chords stand where the ones with chords do.
            let plain = || {
                text.lines()
                    .map(|line| lucerna_core::chords::sung(line, &[]))
                    .collect()
            };
            let lines = content.chords(snapshot).unwrap_or_else(plain);
            match Some(lines).filter(|lines: &Vec<_>| !lines.is_empty()) {
                Some(lines) => {
                    let style = lucerna_core::TextStyle {
                        size: if next { 0.06 } else { 0.09 },
                        color: if next {
                            lucerna_core::Color::rgb(159, 178, 200)
                        } else {
                            lucerna_core::Color::WHITE
                        },
                        align: lucerna_core::HAlign::Left,
                        ..Default::default()
                    };
                    crate::chord_view::draw(lines, &style, area, screen)
                }
                None => words(
                    &text,
                    area,
                    screen,
                    if next { Style::Next } else { Style::Current },
                ),
            }
        }
        BoxContent::CurrentText { .. } | BoxContent::Variable(_) => words(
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
                words(t("No notes"), area, screen, Style::Quiet)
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
        BoxContent::ItemName => words(
            &crate::chord_view::item_name(snapshot),
            area,
            screen,
            Style::Label,
        ),
        BoxContent::AudienceStatus => words(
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
    let behind = |fill, backdrop: &Option<Backdrop>| {
        if inputs.bare {
            slide::canvas(&[], None, fitted)
        } else {
            slide::canvas_with_video(&[], fill, backdrop.clone(), fitted)
        }
    };
    let Some(motion) = inputs.motion else {
        return behind(view.fill, &inputs.backdrop).children(
            view.elements
                .iter()
                .filter(|e| !e.hidden)
                .map(|e| inputs.draw(e, w, h)),
        );
    };
    let fade = if motion.elapsed >= motion.fade {
        1.0
    } else {
        motion.elapsed as f32 / motion.fade as f32
    };
    let old = AudienceView::from_snapshot(&motion.from);
    let mut root = behind(view.fill, &inputs.backdrop);
    if fade < 1.0 {
        let same_behind = inputs.bare
            || old.fill == view.fill
                && old.blanked == view.blanked
                && motion.from.background == inputs.snapshot.background;
        if !same_behind {
            root =
                root.child(slide::faded(1.0 - fade).child(behind(old.fill, &motion.from_backdrop)));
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
            inputs.draw(e, w, h)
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

/// How large words may be to fit a box `width` by `height`, given how many
/// letters each of their lines has. Lines stay whole, as lyrics should,
/// unless breaking them makes the words much larger, as in a Bible verse.
fn size_to_fit(lines: &[usize], width: f32, height: f32) -> f32 {
    // Inter's average letter is about half its size wide.
    const LETTER: f32 = 0.52;
    let longest = lines.iter().copied().max().unwrap_or(1).max(1) as f32;
    let count = lines.len().max(1) as f32;
    let by_height = height * 0.95 / (count * 1.2);
    let whole = by_height.min(width * 0.95 / (longest * LETTER));
    let fits = |size: f32| {
        // A line breaks between words, so it is never quite full.
        let room = (width * 0.95 / (size * LETTER) - 4.0).max(1.0);
        let rows: f32 = lines
            .iter()
            .map(|n| (*n as f32 / room).ceil().max(1.0))
            .sum();
        rows * size * 1.2 <= height * 0.95
    };
    let (mut low, mut high) = (0.0, by_height);
    for _ in 0..12 {
        let middle = (low + high) / 2.0;
        if fits(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    if low > whole * 1.5 { low } else { whole }
}

/// Words sized to fill their box, and never larger than the style allows.
fn words(text: &str, area: Size<Pixels>, screen: f32, style: Style) -> Div {
    let width = f32::from(area.width);
    let height = f32::from(area.height);
    let lines: Vec<&str> = text.lines().collect();
    let letters: Vec<usize> = lines.iter().map(|l| l.chars().count()).collect();
    let cap = match style {
        Style::Current => screen * 0.12,
        Style::Next => screen * 0.07,
        Style::Notes => screen * 0.05,
        Style::Clock => height * 0.8,
        Style::Label | Style::Quiet => (height * 0.7).min(screen * 0.05),
    };
    let text_size = size_to_fit(&letters, width, height).min(cap).max(6.0);
    let (color, weight) = match style {
        Style::Current => (theme::soft_white(), FontWeight::BOLD),
        Style::Next => (theme::mist(), FontWeight::SEMIBOLD),
        Style::Notes => (theme::soft_gold(), FontWeight::NORMAL),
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
        .children(
            lines
                .into_iter()
                .map(|line| div().max_w_full().child(line.to_string())),
        )
}

#[cfg(test)]
mod tests {
    use super::size_to_fit;

    #[test]
    fn lyrics_keep_their_lines_and_a_verse_is_broken() {
        let (width, height) = (1800.0, 560.0);
        // Four lines of a song: as large as the box is high.
        let song = size_to_fit(&[25, 21, 26, 22], width, height);
        assert!((song - height * 0.95 / 4.8).abs() < 0.1);
        // One verse of 200 letters: far larger than on one line.
        let verse = size_to_fit(&[200], width, height);
        assert!(verse > 60.0 && verse < 100.0, "{verse}");
        // A very long one still fits.
        assert!(size_to_fit(&[1200], width, height) < verse / 2.0);
    }
}
