//! Output layouts: what an output window shows, as boxes placed on its
//! screen. One layout shows the slides for the room; another shows the
//! current and next words for the people on stage; another a clock. Any
//! output (a display such as "FOH TVs") uses one layout, and the operator
//! can switch it at any time.
//!
//! Core describes the boxes and works out the words they show; drawing is
//! the app's job.

use crate::design::SOFT_BREAK;
use crate::{
    chords::{self, Chord, Sung},
    design::{Color, Fill, HAlign},
    engine::{LiveSnapshot, Overlay, OverlayPlace},
    model::{Element, Rect, Slide},
    names::{box_names, same_name},
    projection::fill,
};

/// One of a slide's text boxes, for a box of a layout that shows only it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextPick {
    /// By its place among the slide's text boxes, counted from 0.
    Nth(usize),
    /// By its name (see [`box_names`]).
    Named(String),
}

/// How a clock tells the time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClockFormat {
    /// 10:30:15
    #[default]
    Seconds,
    /// 10:30
    Short,
    /// 10:30:15 AM
    SecondsAmPm,
    /// 10:30 AM
    ShortAmPm,
    /// 22:30:15
    Seconds24,
    /// 22:30
    Short24,
    /// Sunday, December 27
    Day,
    /// December 27, 2026
    Date,
}

impl ClockFormat {
    /// Every format, in the order to offer them.
    pub const ALL: [ClockFormat; 8] = [
        ClockFormat::Short,
        ClockFormat::Seconds,
        ClockFormat::ShortAmPm,
        ClockFormat::SecondsAmPm,
        ClockFormat::Short24,
        ClockFormat::Seconds24,
        ClockFormat::Day,
        ClockFormat::Date,
    ];

    /// How it is written in files and for browsers.
    pub fn key(self) -> &'static str {
        match self {
            ClockFormat::Seconds => "seconds",
            ClockFormat::Short => "short",
            ClockFormat::SecondsAmPm => "seconds_am_pm",
            ClockFormat::ShortAmPm => "short_am_pm",
            ClockFormat::Seconds24 => "seconds_24",
            ClockFormat::Short24 => "short_24",
            ClockFormat::Day => "day",
            ClockFormat::Date => "date",
        }
    }

    /// The format with this key; the usual one if there is none.
    pub fn from_key(key: &str) -> Self {
        let mut all = Self::ALL.into_iter();
        all.find(|f| f.key() == key).unwrap_or_default()
    }

    /// The format as a pattern for `strftime`.
    pub fn pattern(self) -> &'static str {
        match self {
            ClockFormat::Seconds => "%-I:%M:%S",
            ClockFormat::Short => "%-I:%M",
            ClockFormat::SecondsAmPm => "%-I:%M:%S %p",
            ClockFormat::ShortAmPm => "%-I:%M %p",
            ClockFormat::Seconds24 => "%H:%M:%S",
            ClockFormat::Short24 => "%H:%M",
            ClockFormat::Day => "%A, %B %-d",
            ClockFormat::Date => "%B %-d, %Y",
        }
    }
}

/// What one box of a layout shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoxContent {
    /// The live slide with its background, as the audience sees it,
    /// including clear and black.
    Slide,
    /// The live slide's words and boxes, without the background, shown even
    /// while the audience has black, so the stage keeps its place.
    CurrentSlide,
    /// The slide that would show next.
    NextSlide,
    /// The words of the live slide as plain text. `text_box` picks one text
    /// box of the slide; `None` joins them all.
    CurrentText {
        /// Which text box to read, if not all of them.
        text_box: Option<TextPick>,
    },
    /// The words of the next slide, as `CurrentText` does for the live one.
    NextText {
        /// Which text box to read, if not all of them.
        text_box: Option<TextPick>,
    },
    /// The words of the live song with its chords above them. Without
    /// chords it shows the words, as `CurrentText` does.
    CurrentChords,
    /// The words of the next slide, with their chords.
    NextChords,
    /// The live slide's stage notes.
    Notes,
    /// The time of day, or the date. Boxes of a slide can show it too.
    Clock(ClockFormat),
    /// The name of the live item and which slide of it is showing.
    ItemName,
    /// Whether the audience sees the slide, nothing, or black.
    AudienceStatus,
    /// Every running timer, with its name.
    Timers,
    /// The timers the operator put on screen for the audience; empty
    /// unless there are any.
    ScreenTimers,
    /// One timer (by id), running or not.
    Timer(u32),
    /// The words of the messages to this output, in place of a bar over it.
    Message,
    /// What another output (by id) shows.
    OutputCopy(u32),
    /// The value of the variable with this name. Boxes of a slide can show
    /// it too.
    Variable(String),
}

/// When an element shows, if not always.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    /// The words it goes by; `None` is what the element itself says.
    pub of: Option<BoxContent>,
    /// What has to be true of them.
    pub test: Test,
}

/// What a [`Condition`] asks of some words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Test {
    /// There are any.
    Filled,
    /// There are none.
    Empty,
    /// They are exactly these, whatever the capitals.
    Is(String),
    /// They are anything else.
    IsNot(String),
}

impl Condition {
    /// Shows an element only while it says something.
    pub const FILLED: Condition = Condition {
        of: None,
        test: Test::Filled,
    };

    /// Whether it is true when what it goes by says `words`.
    pub fn holds(&self, words: &str) -> bool {
        let words = words.trim();
        let same = |to: &str| words.to_lowercase() == to.trim().to_lowercase();
        match &self.test {
            Test::Filled => !words.is_empty(),
            Test::Empty => words.is_empty(),
            Test::Is(to) => same(to),
            Test::IsNot(to) => !same(to),
        }
    }
}

impl BoxContent {
    /// Whether the box shows a picture of slides rather than words.
    pub fn is_picture(&self) -> bool {
        matches!(
            self,
            BoxContent::Slide
                | BoxContent::CurrentSlide
                | BoxContent::NextSlide
                | BoxContent::OutputCopy(_)
        )
    }
}

/// One box of a layout.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutBox {
    /// Where the box sits, as fractions of the output's screen.
    pub bounds: Rect,
    /// What it shows.
    pub content: BoxContent,
}

/// A layout: boxes on an output's screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// A stable id, saved in the settings.
    pub id: String,
    /// A name for the operator.
    pub name: String,
    /// One line on what it is for.
    pub purpose: String,
    /// The boxes, drawn in order (later ones on top).
    pub boxes: Vec<LayoutBox>,
    /// The design, for a layout the operator made: a slide whose elements
    /// can have a [`BoxContent`] source. Then `boxes` only lists what it
    /// shows.
    pub design: Option<Slide>,
}

/// What the ids of the operator's own layouts start with; their name
/// follows.
pub const CUSTOM: &str = "custom:";

impl Layout {
    /// A layout the operator made.
    pub fn custom(name: &str, design: &Slide) -> Self {
        Layout {
            id: format!("{CUSTOM}{name}"),
            name: name.to_string(),
            purpose: String::new(),
            boxes: design
                .elements
                .iter()
                .filter(|e| !e.hidden)
                .filter_map(|e| {
                    Some(LayoutBox {
                        bounds: e.bounds,
                        content: e.source.clone()?,
                    })
                })
                .collect(),
            design: Some(design.clone()),
        }
    }

    /// Whether the slides show on it as the audience sees them.
    pub fn shows_slides(&self) -> bool {
        self.boxes
            .iter()
            .any(|b| matches!(b.content, BoxContent::Slide | BoxContent::OutputCopy(_)))
    }

    /// Whether it has a box for messages.
    pub fn has_message_box(&self) -> bool {
        self.boxes.iter().any(|b| b.content == BoxContent::Message)
    }

    /// Whether `overlay` lies over this layout on `output`. Those for the
    /// audience belong to the slides: the box with the slides shows them.
    pub fn takes_overlay(&self, overlay: &Overlay, output: Option<u32>) -> bool {
        match &overlay.place {
            OverlayPlace::Audience => false,
            OverlayPlace::Stage => !self.shows_slides(),
            OverlayPlace::Outputs(ids) => output.is_some_and(|id| ids.contains(&id)),
        }
    }

    /// The layout as a design, to start one's own from.
    pub fn to_design(&self) -> Slide {
        if let Some(design) = &self.design {
            return design.clone();
        }
        let mut slide = Slide::text(1, "");
        slide.fill = Some(Fill::Color(if self.id == DEFAULT_LAYOUT {
            Color::BLACK
        } else {
            Color::rgb(7, 22, 41)
        }));
        slide.elements = self
            .boxes
            .iter()
            .map(|b| {
                let mut element = Element::text("", b.bounds);
                let words = match &b.content {
                    BoxContent::CurrentText { .. } => (0.12, Color::WHITE, true),
                    BoxContent::CurrentChords => (0.09, Color::WHITE, true),
                    BoxContent::NextChords => (0.06, Color::rgb(159, 178, 200), true),
                    BoxContent::NextText { .. } => (0.07, Color::rgb(159, 178, 200), true),
                    BoxContent::Notes => (0.05, Color::rgb(255, 209, 122), false),
                    BoxContent::Clock(_) | BoxContent::Timers if b.bounds.height > 0.2 => {
                        (0.3, Color::WHITE, true)
                    }
                    BoxContent::Clock(_) | BoxContent::Timers | BoxContent::ScreenTimers => {
                        (0.06, Color::WHITE, true)
                    }
                    _ => (0.045, Color::rgb(159, 178, 200), false),
                };
                if let Some(text) = element.text_box_mut() {
                    (text.style.size, text.style.color, text.style.bold) = words;
                    if matches!(b.content, BoxContent::Clock(_)) && b.bounds.height < 0.2 {
                        text.style.align = HAlign::Right;
                    }
                    if matches!(
                        b.content,
                        BoxContent::ItemName
                            | BoxContent::AudienceStatus
                            | BoxContent::Notes
                            | BoxContent::CurrentChords
                            | BoxContent::NextChords
                    ) {
                        text.style.align = HAlign::Left;
                    }
                }
                element.source = Some(b.content.clone());
                element
            })
            .collect();
        slide
    }
}

/// The layout with the words and their chords.
pub const CHORDS_LAYOUT: &str = "stage-chords";

/// The layout every new output starts with.
pub const DEFAULT_LAYOUT: &str = "slides";

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn at(x: f32, y: f32, width: f32, height: f32, content: BoxContent) -> LayoutBox {
    LayoutBox {
        bounds: rect(x, y, width, height),
        content,
    }
}

fn builtin(id: &str, name: &str, purpose: &str, boxes: Vec<LayoutBox>) -> Layout {
    Layout {
        id: id.into(),
        name: name.into(),
        purpose: purpose.into(),
        boxes,
        design: None,
    }
}

/// The layouts that come with Lucerna.
pub fn builtin_layouts() -> Vec<Layout> {
    use BoxContent::*;
    let main = || Some(TextPick::Named(crate::WORDS.into()));
    vec![
        builtin(
            "slides",
            "Slides",
            "The slides and their backgrounds, for the room or the stream.",
            vec![
                at(0.0, 0.0, 1.0, 1.0, Slide),
                at(0.3, 0.83, 0.4, 0.13, ScreenTimers),
            ],
        ),
        builtin(
            "stage-words",
            "Current and next words",
            "The main text of the live slide, large, the next slide's below, \
                      and a clock. For singers and the band.",
            vec![
                at(0.03, 0.03, 0.4, 0.07, ItemName),
                at(0.45, 0.03, 0.27, 0.07, Timers),
                at(0.74, 0.03, 0.23, 0.07, Clock(ClockFormat::Seconds)),
                at(0.03, 0.12, 0.94, 0.52, CurrentText { text_box: main() }),
                at(0.03, 0.67, 0.94, 0.3, NextText { text_box: main() }),
            ],
        ),
        builtin(
            CHORDS_LAYOUT,
            "Words with chords",
            "The words of the live slide with the chords above them, the next \
                      slide's below, and a clock. For the band.",
            vec![
                at(0.03, 0.03, 0.4, 0.07, ItemName),
                at(0.45, 0.03, 0.27, 0.07, Timers),
                at(0.74, 0.03, 0.23, 0.07, Clock(ClockFormat::Seconds)),
                at(0.03, 0.12, 0.94, 0.52, CurrentChords),
                at(0.03, 0.67, 0.94, 0.3, NextChords),
            ],
        ),
        builtin(
            "stage-slides",
            "Current and next slides",
            "The live slide and the next one as pictures, with notes and a \
                      clock. For a speaker.",
            vec![
                at(0.03, 0.03, 0.4, 0.06, AudienceStatus),
                at(0.45, 0.03, 0.27, 0.06, Timers),
                at(0.74, 0.03, 0.23, 0.06, Clock(ClockFormat::Seconds)),
                at(0.03, 0.12, 0.6, 0.55, CurrentSlide),
                at(0.66, 0.12, 0.31, 0.3, NextSlide),
                at(0.03, 0.71, 0.94, 0.26, Notes),
            ],
        ),
        builtin(
            "timers",
            "Timers",
            "Running timers, large, with the clock. For a countdown on a \
                      lobby screen or a confidence monitor.",
            vec![
                at(0.74, 0.03, 0.23, 0.08, Clock(ClockFormat::Seconds)),
                at(0.05, 0.15, 0.9, 0.75, Timers),
            ],
        ),
        builtin(
            "clock",
            "Clock",
            "Only the time of day, large.",
            vec![at(0.05, 0.3, 0.9, 0.4, Clock(ClockFormat::Seconds))],
        ),
    ]
}

/// The built-in layout with `id`, or the slides layout if there is none.
pub fn layout(id: &str) -> Layout {
    let mut all = builtin_layouts();
    let index = all.iter().position(|l| l.id == id).unwrap_or(0);
    all.swap_remove(index)
}

/// The words a slide has on screen now: its variables filled in, without the
/// boxes that don't show. `text_box` is as for [`slide_text`].
pub fn slide_words(
    slide: &Slide,
    text_box: Option<&TextPick>,
    variables: &std::collections::BTreeMap<String, String>,
) -> String {
    // Found before the variables are filled in, which can tell what a box is.
    let picked = match text_box {
        Some(TextPick::Named(name)) => match named_box(slide, name) {
            Some(at) => vec![slide.elements[at].clone()],
            None => return String::new(),
        },
        _ => slide.elements.clone(),
    };
    let shown = Slide {
        elements: crate::projection::fill_elements(&picked, variables),
        ..slide.clone()
    };
    match text_box {
        Some(TextPick::Named(_)) => slide_text(&shown, None),
        _ => slide_text(&shown, text_box),
    }
}

/// Where the text box called `name` is, if the slide has one.
fn named_box(slide: &Slide, name: &str) -> Option<usize> {
    let names = box_names(slide);
    let named = |n: &Option<String>| n.as_ref().is_some_and(|n| same_name(n, name));
    let shows = |at: &usize| named(&names[*at]) && !slide.elements[*at].hidden;
    (0..names.len()).find(shows)
}

/// The words a text box shows: `text_box` picks one text element of the
/// slide, and nothing if the slide doesn't have it. `None` joins them all,
/// with a blank line between the boxes that aren't empty.
pub fn slide_text(slide: &Slide, text_box: Option<&TextPick>) -> String {
    let mut boxes = slide
        .elements
        .iter()
        .filter(|e| !e.hidden && e.text_box().is_some())
        // The time isn't part of what a slide says.
        .filter(|e| !matches!(e.source, Some(BoxContent::Clock(_))));
    let one = match text_box {
        Some(TextPick::Nth(index)) => boxes.nth(*index),
        Some(TextPick::Named(name)) => named_box(slide, name).map(|at| &slide.elements[at]),
        None => {
            let texts: Vec<_> = boxes
                .filter_map(Element::words)
                .filter(|w| !w.trim().is_empty())
                .collect();
            return texts.join("\n\n").replace(SOFT_BREAK, "\n");
        }
    };
    one.and_then(Element::words)
        .unwrap_or_default()
        .replace(SOFT_BREAK, "\n")
}

/// What the band has to know about the live song besides its chords: its
/// key and the capo. `None` for one without chords.
pub fn key_line(snapshot: &LiveSnapshot) -> Option<String> {
    let presentation = snapshot.presentation.as_deref()?;
    let item = presentation.items.get(snapshot.shown_cursor()?.item)?;
    let song = item.song.as_ref().filter(|s| s.has_chords())?;
    let mut parts = Vec::new();
    match song.sung_key() {
        key if !key.is_empty() => parts.push(key),
        _ => parts.extend(song.written_key().map(|k| k.name())),
    }
    if song.details.capo > 0 {
        parts.push(format!("Capo {}", song.details.capo));
    }
    (!parts.is_empty()).then(|| parts.join(" \u{00b7} "))
}

impl BoxContent {
    /// The lines of words with chords a box shows, for a box that shows
    /// chords while there are any.
    pub fn chords(&self, snapshot: &LiveSnapshot) -> Option<Vec<Vec<Sung>>> {
        let slide = match self {
            BoxContent::CurrentChords => snapshot.stage_slide(),
            BoxContent::NextChords => snapshot.next_slide(),
            _ => None,
        }?;
        if slide.chords.is_empty() {
            return None;
        }
        let words = self.text(snapshot)?;
        let lines = words.split('\n').enumerate().map(|(n, words)| {
            let here = slide.chords.iter().filter(|c| c.line == n);
            let here: Vec<Chord> = here.map(|c| c.chord.clone()).collect();
            chords::sung(words, &here)
        });
        Some(lines.collect())
    }

    /// The words a text box shows for `snapshot`; `None` for boxes that
    /// don't show words (slides, clock).
    pub fn text(&self, snapshot: &LiveSnapshot) -> Option<String> {
        let presentation = snapshot
            .presentation
            .as_deref()
            .filter(|_| !snapshot.slide_cleared);
        match self {
            BoxContent::CurrentText { text_box } => Some(
                snapshot
                    .stage_slide()
                    .map(|s| slide_words(s, text_box.as_ref(), &snapshot.variables))
                    .unwrap_or_default(),
            ),
            BoxContent::NextText { text_box } => Some(
                snapshot
                    .next_slide()
                    .filter(|_| snapshot.aside.is_some() || !snapshot.slide_cleared)
                    .map(|s| slide_words(s, text_box.as_ref(), &snapshot.variables))
                    .unwrap_or_default(),
            ),
            BoxContent::CurrentChords | BoxContent::NextChords => {
                let text_box = Some(TextPick::Named(crate::WORDS.into()));
                match self {
                    BoxContent::NextChords => BoxContent::NextText { text_box },
                    _ => BoxContent::CurrentText { text_box },
                }
                .text(snapshot)
            }
            BoxContent::Variable(name) => {
                Some(snapshot.variables.get(name).cloned().unwrap_or_default())
            }
            BoxContent::Notes => Some(fill(
                &snapshot
                    .stage_slide()
                    .map(|s| s.stage_notes.clone())
                    .unwrap_or_default(),
                &snapshot.variables,
            )),
            BoxContent::ItemName => Some(match (presentation, snapshot.shown_cursor()) {
                (Some(p), Some(c)) => {
                    let item = &p.items[c.item];
                    format!(
                        "{} \u{00b7} {} of {}",
                        item.name,
                        c.slide + 1,
                        item.slides.len()
                    )
                }
                _ if snapshot.slide_cleared => String::new(),
                _ => snapshot.item_name().unwrap_or_default().to_string(),
            }),
            BoxContent::AudienceStatus => Some(
                if snapshot.blanked {
                    "Audience: black"
                } else if !snapshot.shows_slide() {
                    "Audience: nothing showing"
                } else {
                    "Audience: showing slide"
                }
                .to_string(),
            ),
            BoxContent::Slide
            | BoxContent::CurrentSlide
            | BoxContent::NextSlide
            | BoxContent::Clock(_)
            | BoxContent::Timers
            | BoxContent::ScreenTimers
            | BoxContent::Timer(_)
            | BoxContent::Message
            | BoxContent::OutputCopy(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Cursor, Engine, Item, Presentation, PresentationId, SlideId};

    fn text_slide(id: u64, texts: &[&str]) -> Slide {
        Slide {
            id: SlideId(id),
            elements: texts
                .iter()
                .map(|t| Element::text(*t, rect(0.0, 0.0, 1.0, 1.0)))
                .collect(),
            stage_notes: format!("notes {id}"),
            background: None,
            fill: None,
            template: None,
            cue: Default::default(),
            chords: Vec::new(),
            guides: Vec::new(),
        }
    }

    fn engine() -> Engine {
        let item = Item::new(
            1,
            "Song",
            vec![
                text_slide(1, &["Amazing grace", "Sublime gracia"]),
                text_slide(2, &["How sweet the sound"]),
            ],
        );
        let presentation = Presentation {
            id: PresentationId(1),
            name: "Test".into(),
            items: vec![item],
            date: None,
            tags: Vec::new(),
            plan: None,
        };
        let mut engine = Engine::new();
        engine.apply(Command::Load(presentation)).unwrap();
        engine
            .apply(Command::GoLive(Some(Cursor { item: 0, slide: 0 })))
            .unwrap();
        engine
    }

    #[test]
    fn a_text_box_is_found_by_its_name() {
        let mut slide = Slide::text(1, "Words");
        slide.elements[0].slot = Some(crate::Slot::Placeholder("Words".into()));
        let mut other = Element::text("Second language", Rect::FULL);
        other.name = "Spanish".into();
        slide.elements.insert(0, other);
        let named = |n: &str| slide_text(&slide, Some(&TextPick::Named(n.into())));
        assert_eq!(named("Spanish"), "Second language");
        assert_eq!(named("Words"), "Words");
        assert_eq!(named("German"), "");
    }

    #[test]
    fn a_layout_shows_the_box_it_asks_for_or_nothing() {
        let variables = [("Weather place", "Springfield"), ("Date", "May 1")]
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .into();
        let mut slide = Slide::text(1, "Welcome on {Date}");
        for words in ["", "{Weather place}\nHigh 39", "Nursery is open"] {
            slide.elements.push(Element::text(words, Rect::FULL));
        }
        let named = |slide: &Slide, name: &str| {
            slide_words(slide, Some(&TextPick::Named(name.into())), &variables)
        };
        assert_eq!(named(&slide, crate::WORDS), "Welcome on May 1");
        assert_eq!(named(&slide, "weather"), "Springfield\nHigh 39");
        assert_eq!(named(&slide, "Text 4"), "Nursery is open");
        assert_eq!(named(&slide, "Lyrics"), "");
        // All of them means all of them.
        assert_eq!(
            slide_words(&slide, None, &variables),
            "Welcome on May 1\n\nSpringfield\nHigh 39\n\nNursery is open"
        );
        slide.elements[3].name = "Lyrics".into();
        assert_eq!(named(&slide, "Lyrics"), "Nursery is open");
        assert_eq!(named(&slide, "Text 4"), "");
        // Without its main text, the slide has none to show.
        crate::names::keep_names(&mut slide);
        slide.elements.remove(0);
        assert_eq!(named(&slide, crate::WORDS), "");
    }

    #[test]
    fn text_boxes_read_the_current_and_next_slide() {
        let engine = engine();
        let snapshot = engine.snapshot();
        let current = BoxContent::CurrentText { text_box: None };
        let first = BoxContent::CurrentText {
            text_box: Some(TextPick::Nth(1)),
        };
        let next = BoxContent::NextText { text_box: None };
        assert_eq!(
            current.text(&snapshot).unwrap(),
            "Amazing grace\n\nSublime gracia"
        );
        assert_eq!(first.text(&snapshot).unwrap(), "Sublime gracia");
        assert_eq!(next.text(&snapshot).unwrap(), "How sweet the sound");
        assert_eq!(BoxContent::Notes.text(&snapshot).unwrap(), "notes 1");
        assert_eq!(
            BoxContent::ItemName.text(&snapshot).unwrap(),
            "Song \u{00b7} 1 of 2"
        );
        assert_eq!(BoxContent::Clock(ClockFormat::Short).text(&snapshot), None);
    }

    #[test]
    fn a_word_to_the_stage_stays_off_the_audience() {
        let overlay = |place| Overlay {
            kind: crate::OverlayKind::Message,
            id: 1,
            name: "Wrap up".into(),
            place,
            slide: Slide::text(1, "Wrap up"),
        };
        let (slides, stage) = (layout("slides"), layout("stage-words"));
        let to_stage = overlay(OverlayPlace::Stage);
        assert!(!slides.takes_overlay(&to_stage, Some(1)));
        assert!(stage.takes_overlay(&to_stage, Some(2)));
        let to_one = overlay(OverlayPlace::Outputs(vec![2]));
        assert!(stage.takes_overlay(&to_one, Some(2)));
        assert!(!stage.takes_overlay(&to_one, Some(3)));
        assert!(!stage.takes_overlay(&overlay(OverlayPlace::Audience), Some(2)));
    }

    #[test]
    fn a_missing_text_box_is_empty_and_unknown_layouts_show_slides() {
        let engine = engine();
        let missing = BoxContent::CurrentText {
            text_box: Some(TextPick::Nth(5)),
        };
        assert_eq!(missing.text(&engine.snapshot()).unwrap(), "");
        assert_eq!(layout("nope").id, "slides");
        assert_eq!(layout("clock").id, "clock");
    }

    #[test]
    fn every_box_fits_on_the_screen() {
        for layout in builtin_layouts() {
            for b in &layout.boxes {
                let r = b.bounds;
                assert!(r.x >= 0.0 && r.y >= 0.0, "{}", layout.id);
                assert!(
                    r.x + r.width <= 1.0 && r.y + r.height <= 1.0,
                    "{}",
                    layout.id
                );
            }
        }
    }

    #[test]
    fn a_built_in_layout_becomes_a_design_with_the_same_boxes() {
        let words = layout("stage-words");
        let mine = Layout::custom("Band", &words.to_design());
        assert_eq!(mine.id, "custom:Band");
        assert_eq!(mine.boxes, words.boxes);
    }
}
