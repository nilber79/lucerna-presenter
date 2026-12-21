//! Output layouts: what an output window shows, as boxes placed on its
//! screen. One layout shows the slides for the room; another shows the
//! current and next words for the people on stage; another a clock. Any
//! output (a display such as "FOH TVs") uses one layout, and the operator
//! can switch it at any time.
//!
//! Core describes the boxes and works out the words they show; drawing is
//! the app's job.

use crate::{engine::LiveSnapshot, model::Element, model::Rect, model::Slide, projection::fill};

/// What one box of a layout shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoxContent {
    /// The live slide with its background, as the audience sees it,
    /// including clear and black.
    Slide,
    /// The live slide's words and boxes, without the background, shown even
    /// when the audience's slide is cleared, so the stage keeps its place.
    CurrentSlide,
    /// The slide that would show next.
    NextSlide,
    /// The words of the live slide as plain text. `text_box` picks one text
    /// box of the slide (counted from 0); `None` joins them all.
    CurrentText {
        /// Which text box to read, if not all of them.
        text_box: Option<usize>,
    },
    /// The words of the next slide, as `CurrentText` does for the live one.
    NextText {
        /// Which text box to read, if not all of them.
        text_box: Option<usize>,
    },
    /// The live slide's stage notes.
    Notes,
    /// The time of day.
    Clock,
    /// The name of the live item and which slide of it is showing.
    ItemName,
    /// Whether the audience sees the slide, nothing, or black.
    AudienceStatus,
    /// Every running timer, with its name.
    Timers,
    /// The timers the operator put on screen for the audience; empty
    /// unless there are any.
    ScreenTimers,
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
    pub id: &'static str,
    /// A name for the operator.
    pub name: &'static str,
    /// One line on what it is for.
    pub purpose: &'static str,
    /// The boxes, drawn in order (later ones on top).
    pub boxes: Vec<LayoutBox>,
}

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

/// The layouts that come with Lucerna.
pub fn builtin_layouts() -> Vec<Layout> {
    use BoxContent::*;
    vec![
        Layout {
            id: "slides",
            name: "Slides",
            purpose: "The slides and their backgrounds, for the room or the stream.",
            boxes: vec![
                at(0.0, 0.0, 1.0, 1.0, Slide),
                at(0.3, 0.83, 0.4, 0.13, ScreenTimers),
            ],
        },
        Layout {
            id: "stage-words",
            name: "Current and next words",
            purpose: "Large words of the live slide, the next slide's words below, \
                      and a clock. For singers and the band.",
            boxes: vec![
                at(0.03, 0.03, 0.4, 0.07, ItemName),
                at(0.45, 0.03, 0.27, 0.07, Timers),
                at(0.74, 0.03, 0.23, 0.07, Clock),
                at(0.03, 0.12, 0.94, 0.52, CurrentText { text_box: None }),
                at(0.03, 0.67, 0.94, 0.3, NextText { text_box: None }),
            ],
        },
        Layout {
            id: "stage-slides",
            name: "Current and next slides",
            purpose: "The live slide and the next one as pictures, with notes and a \
                      clock. For a speaker.",
            boxes: vec![
                at(0.03, 0.03, 0.4, 0.06, AudienceStatus),
                at(0.45, 0.03, 0.27, 0.06, Timers),
                at(0.74, 0.03, 0.23, 0.06, Clock),
                at(0.03, 0.12, 0.6, 0.55, CurrentSlide),
                at(0.66, 0.12, 0.31, 0.3, NextSlide),
                at(0.03, 0.71, 0.94, 0.26, Notes),
            ],
        },
        Layout {
            id: "timers",
            name: "Timers",
            purpose: "Running timers, large, with the clock. For a countdown on a \
                      lobby screen or a confidence monitor.",
            boxes: vec![
                at(0.74, 0.03, 0.23, 0.08, Clock),
                at(0.05, 0.15, 0.9, 0.75, Timers),
            ],
        },
        Layout {
            id: "clock",
            name: "Clock",
            purpose: "Only the time of day, large.",
            boxes: vec![at(0.05, 0.3, 0.9, 0.4, Clock)],
        },
    ]
}

/// The built-in layout with `id`, or the slides layout if there is none.
pub fn layout(id: &str) -> Layout {
    let mut all = builtin_layouts();
    let index = all.iter().position(|l| l.id == id).unwrap_or(0);
    all.swap_remove(index)
}

/// The words a text box shows: `text_box` picks one text element of the
/// slide, `None` joins all of them with a blank line between.
pub fn slide_text(slide: &Slide, text_box: Option<usize>) -> String {
    let texts = slide.elements.iter().map(|element| match element {
        Element::Text { text, .. } => text.as_str(),
    });
    match text_box {
        Some(index) => texts.into_iter().nth(index).unwrap_or_default().to_string(),
        None => texts.collect::<Vec<_>>().join("\n\n"),
    }
}

impl BoxContent {
    /// The words a text box shows for `snapshot`; `None` for boxes that
    /// don't show words (slides, clock).
    pub fn text(&self, snapshot: &LiveSnapshot) -> Option<String> {
        let presentation = snapshot.presentation.as_deref();
        let slide_at = |cursor: Option<crate::engine::Cursor>| {
            let (presentation, cursor) = (presentation?, cursor?);
            presentation.slide(cursor.item, cursor.slide)
        };
        match self {
            BoxContent::CurrentText { text_box } => Some(fill(
                &slide_at(snapshot.cursor)
                    .map(|s| slide_text(s, *text_box))
                    .unwrap_or_default(),
                &snapshot.variables,
            )),
            BoxContent::NextText { text_box } => Some(fill(
                &slide_at(snapshot.next_cursor())
                    .map(|s| slide_text(s, *text_box))
                    .unwrap_or_default(),
                &snapshot.variables,
            )),
            BoxContent::Notes => Some(fill(
                &slide_at(snapshot.cursor)
                    .map(|s| s.stage_notes.clone())
                    .unwrap_or_default(),
                &snapshot.variables,
            )),
            BoxContent::ItemName => Some(match (presentation, snapshot.cursor) {
                (Some(p), Some(c)) => {
                    let item = &p.items[c.item];
                    format!(
                        "{} \u{00b7} {} of {}",
                        item.name,
                        c.slide + 1,
                        item.slides.len()
                    )
                }
                _ => String::new(),
            }),
            BoxContent::AudienceStatus => Some(
                if snapshot.blanked {
                    "Audience: black"
                } else if snapshot.slide_cleared || !snapshot.is_live() {
                    "Audience: nothing showing"
                } else {
                    "Audience: showing slide"
                }
                .to_string(),
            ),
            BoxContent::Slide
            | BoxContent::CurrentSlide
            | BoxContent::NextSlide
            | BoxContent::Clock
            | BoxContent::Timers
            | BoxContent::ScreenTimers => None,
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
                .map(|t| Element::Text {
                    text: t.to_string(),
                    bounds: rect(0.0, 0.0, 1.0, 1.0),
                })
                .collect(),
            stage_notes: format!("notes {id}"),
            background: None,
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
        };
        let mut engine = Engine::new();
        engine.apply(Command::Load(presentation)).unwrap();
        engine
            .apply(Command::GoLive(Some(Cursor { item: 0, slide: 0 })))
            .unwrap();
        engine
    }

    #[test]
    fn text_boxes_read_the_current_and_next_slide() {
        let engine = engine();
        let snapshot = engine.snapshot();
        let current = BoxContent::CurrentText { text_box: None };
        let first = BoxContent::CurrentText { text_box: Some(1) };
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
        assert_eq!(BoxContent::Clock.text(&snapshot), None);
    }

    #[test]
    fn a_missing_text_box_is_empty_and_unknown_layouts_show_slides() {
        let engine = engine();
        let missing = BoxContent::CurrentText { text_box: Some(5) };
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
}
