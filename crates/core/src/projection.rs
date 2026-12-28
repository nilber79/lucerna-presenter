//! What each output role is allowed to see.
//!
//! Outputs don't read [`LiveSnapshot`] directly. Each gets a view built for
//! its role. [`AudienceView`] has no field for stage notes or anything else
//! meant only for the stage, so stage-only content can't reach the audience
//! by mistake: the type has nowhere to put it.

use std::collections::BTreeMap;

use crate::design::Fill;
use crate::engine::{Cursor, LiveSnapshot};
use crate::layout::BoxContent;
use crate::model::{Element, MediaRef, Presentation, Slide};

/// `text` with every `{name}` of a known variable replaced by its value.
/// Braces around anything else stay as typed.
pub fn fill(text: &str, variables: &BTreeMap<String, String>) -> String {
    if variables.is_empty() || !text.contains('{') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) if variables.contains_key(after[..close].trim()) => {
                out.push_str(&variables[after[..close].trim()]);
                rest = &after[close + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Slide elements with their variables filled in. A text box whose words come
/// from variables that are empty now loses its background and border too.
pub fn fill_elements(elements: &[Element], variables: &BTreeMap<String, String>) -> Vec<Element> {
    elements
        .iter()
        .map(|element| {
            let mut element = element.clone();
            if let Some(BoxContent::Variable(name)) = &element.source
                && !variables.contains_key(name)
                && let Some(text) = element.text_box_mut()
            {
                // The variable is gone.
                text.set_text("");
                text.style.remove_panel();
            }
            if let crate::ElementKind::Data(data) = &mut element.kind {
                for cell in data.rows.iter_mut().flatten() {
                    *cell = fill(cell, variables);
                }
                for look in data.table.cells.values_mut() {
                    for run in &mut look.runs {
                        run.text = fill(&run.text, variables);
                    }
                }
            }
            if let Some(text) = element.text_box_mut() {
                let had_words = !text.text().trim().is_empty();
                for run in &mut text.runs {
                    run.text = fill(&run.text, variables);
                }
                if had_words && text.text().trim().is_empty() {
                    text.style.remove_panel();
                }
            }
            let holds = element.show_when.as_ref().is_none_or(|c| match &c.of {
                None => element.words().is_none_or(|w| c.holds(&w)),
                Some(BoxContent::Variable(name)) => c.holds(variables.get(name).map_or("", |v| v)),
                // Only layouts and overlays know the others.
                Some(_) => true,
            });
            element.hidden |= !holds;
            element
        })
        .collect()
}

/// What the audience output shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AudienceView {
    /// Whether the output is black.
    pub blanked: bool,
    /// The elements of the live slide. Empty when nothing is live, the slide
    /// is cleared or the output is blanked.
    pub elements: Vec<Element>,
    /// The live slide's background video. It stays when the slide is
    /// cleared (only the text goes) and goes when the output is blanked.
    pub background: Option<MediaRef>,
    /// The live slide's color behind everything; like the background, it
    /// stays when the slide is cleared.
    pub fill: Option<Fill>,
}

impl AudienceView {
    /// Builds the audience view of a snapshot.
    pub fn from_snapshot(snapshot: &LiveSnapshot) -> Self {
        let elements = match snapshot.current_slide() {
            Some(slide) if !snapshot.slide_cleared && !snapshot.blanked => {
                fill_elements(&slide.elements, &snapshot.variables)
            }
            _ => Vec::new(),
        };
        let background = match snapshot.current_slide() {
            Some(slide) if !snapshot.blanked => slide.background.clone(),
            _ => None,
        };
        let fill = match snapshot.current_slide() {
            Some(slide) if !snapshot.blanked && !snapshot.all_cleared => slide.fill,
            _ => None,
        };
        AudienceView {
            blanked: snapshot.blanked,
            elements,
            background,
            fill,
        }
    }
}

/// A slide as the stage display shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct StageSlide {
    /// Where the slide is in the presentation.
    pub position: Cursor,
    /// The name of the item the slide belongs to.
    pub item_name: String,
    /// The slide's audience elements.
    pub elements: Vec<Element>,
    /// The slide's stage notes.
    pub notes: String,
    /// The slide's color behind everything.
    pub fill: Option<Fill>,
}

impl StageSlide {
    fn new(
        presentation: &Presentation,
        position: Cursor,
        slide: &Slide,
        variables: &BTreeMap<String, String>,
    ) -> Self {
        StageSlide {
            position,
            item_name: presentation.items[position.item].name.clone(),
            elements: fill_elements(&slide.elements, variables),
            notes: fill(&slide.stage_notes, variables),
            fill: slide.fill,
        }
    }
}

/// What the stage output shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StageView {
    /// The live slide, shown even while the audience has black, so the
    /// people on stage keep their place. A cleared slide goes here too.
    pub current: Option<StageSlide>,
    /// The slide `Next` would show.
    pub next: Option<StageSlide>,
    /// Whether the audience currently sees the slide.
    pub audience_sees_slide: bool,
}

impl StageView {
    /// Builds the stage view of a snapshot.
    pub fn from_snapshot(snapshot: &LiveSnapshot) -> Self {
        if let Some(aside) = &snapshot.aside {
            let at = |n: usize, slide: &Slide| StageSlide {
                position: Cursor::new(0, n),
                item_name: aside.item.name.clone(),
                elements: fill_elements(&slide.elements, &snapshot.variables),
                notes: fill(&slide.stage_notes, &snapshot.variables),
                fill: slide.fill,
            };
            return StageView {
                current: aside.current().map(|s| at(aside.slide, s)),
                next: aside.next().map(|s| at(aside.slide + 1, s)),
                audience_sees_slide: !snapshot.slide_cleared && !snapshot.blanked,
            };
        }
        let (Some(presentation), Some(cursor)) =
            (snapshot.presentation.as_deref(), snapshot.cursor)
        else {
            return StageView::default();
        };
        if snapshot.slide_cleared {
            return StageView::default();
        }
        let at = |c: Cursor, slide: Option<&Slide>| {
            slide.map(|slide| StageSlide::new(presentation, c, slide, &snapshot.variables))
        };
        StageView {
            current: at(cursor, snapshot.current_slide()),
            next: snapshot
                .next_cursor()
                .and_then(|c| at(c, snapshot.next_slide())),
            audience_sees_slide: !snapshot.slide_cleared && !snapshot.blanked,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Command, Engine};
    use crate::model::{Item, Presentation, Slide};

    const SECRET: &str = "STAGE-ONLY-7f3a";

    fn engine() -> Engine {
        let p = Presentation::new(
            1,
            "Test",
            vec![
                Item::new(
                    1,
                    "Song",
                    vec![
                        Slide::text(1, "Verse 1").with_stage_notes(SECRET),
                        Slide::text(2, "Chorus").with_stage_notes(SECRET),
                    ],
                ),
                Item::new(2, "Welcome", vec![Slide::text(1, "Welcome")]),
            ],
        );
        let mut e = Engine::new();
        e.apply(Command::Load(p)).unwrap();
        e
    }

    #[test]
    fn boxes_show_variables_and_only_when_they_should() {
        use crate::{Condition, Rect, Test};
        let mut left = Element::text("mine", Rect::FULL);
        left.set_source(Some(BoxContent::Variable("Left".into())));
        assert_eq!(left.words().as_deref(), Some("{Left}"));
        left.show_when = Some(Condition::FILLED);
        let mut band = Element::text("Band", Rect::FULL);
        band.show_when = Some(Condition {
            of: Some(BoxContent::Variable("Mode".into())),
            test: Test::Is("Prayer".into()),
        });
        let shown = |left_is: &str, mode: &str| {
            let variables = BTreeMap::from([
                ("Left".to_string(), left_is.to_string()),
                ("Mode".to_string(), mode.to_string()),
            ]);
            fill_elements(&[left.clone(), band.clone()], &variables)
                .into_iter()
                .filter(|e| !e.hidden)
                .filter_map(|e| e.words())
                .collect::<Vec<_>>()
        };
        assert_eq!(shown("1:02", "prayer "), ["1:02", "Band"]);
        assert!(shown("", "Song").is_empty());
        // A variable that was deleted says nothing.
        assert!(fill_elements(&[left.clone()], &BTreeMap::new())[0].hidden);
        left.set_source(None);
        assert_eq!(left.words().as_deref(), Some(""));
    }

    #[test]
    fn background_stays_on_clear_and_goes_on_blank() {
        let video = crate::model::MediaRef::looping("waves.mp4");
        let p = Presentation::new(
            1,
            "Test",
            vec![Item::new(
                1,
                "Song",
                vec![Slide::text(1, "Verse 1").with_background(video.clone())],
            )],
        );
        let mut e = Engine::new();
        e.apply(Command::Load(p)).unwrap();
        assert_eq!(AudienceView::from_snapshot(&e.snapshot()).background, None);

        e.apply(Command::GoLive(None)).unwrap();
        let view = AudienceView::from_snapshot(&e.snapshot());
        assert_eq!(view.background.as_ref(), Some(&video));

        e.apply(Command::ClearSlide).unwrap();
        let view = AudienceView::from_snapshot(&e.snapshot());
        assert!(view.elements.is_empty());
        assert_eq!(view.background.as_ref(), Some(&video));

        e.apply(Command::Blank(true)).unwrap();
        assert_eq!(AudienceView::from_snapshot(&e.snapshot()).background, None);
    }

    #[test]
    fn audience_never_sees_stage_notes() {
        let mut e = engine();
        let commands = [
            Command::GoLive(None),
            Command::Next,
            Command::ClearSlide,
            Command::Previous,
            Command::Blank(true),
            Command::Blank(false),
            Command::Next,
            Command::Next,
            Command::End,
        ];
        let mut stage_saw_secret = false;
        for command in commands {
            e.apply(command).unwrap();
            let snapshot = e.snapshot();
            let audience = format!("{:?}", AudienceView::from_snapshot(&snapshot));
            assert!(!audience.contains(SECRET), "leaked into {audience}");
            stage_saw_secret |=
                format!("{:?}", StageView::from_snapshot(&snapshot)).contains(SECRET);
        }
        assert!(
            stage_saw_secret,
            "the test should exercise slides that have notes"
        );
    }

    #[test]
    fn a_clear_empties_every_screen_and_black_leaves_the_stage_its_place() {
        let mut e = engine();
        e.apply(Command::GoLive(None)).unwrap();
        assert_eq!(AudienceView::from_snapshot(&e.snapshot()).elements.len(), 1);

        e.apply(Command::ClearSlide).unwrap();
        let s = e.snapshot();
        assert!(AudienceView::from_snapshot(&s).elements.is_empty());
        let stage = StageView::from_snapshot(&s);
        assert!(stage.current.is_none() && stage.next.is_none());
        assert!(!stage.audience_sees_slide);

        e.apply(Command::Next).unwrap();
        e.apply(Command::Blank(true)).unwrap();
        let s = e.snapshot();
        let audience = AudienceView::from_snapshot(&s);
        assert!(audience.blanked && audience.elements.is_empty());
        assert!(StageView::from_snapshot(&s).current.is_some());
    }

    #[test]
    fn stage_shows_next_slide_across_items() {
        let mut e = engine();
        e.apply(Command::GoLive(Some(Cursor::new(0, 1)))).unwrap();
        let stage = StageView::from_snapshot(&e.snapshot());
        let next = stage.next.expect("next slide");
        assert_eq!(next.item_name, "Welcome");
        assert_eq!(next.position, Cursor::new(1, 0));
    }

    #[test]
    fn nothing_live_means_empty_views() {
        let e = engine();
        let s = e.snapshot();
        assert_eq!(AudienceView::from_snapshot(&s), AudienceView::default());
        assert_eq!(StageView::from_snapshot(&s), StageView::default());
    }
}

#[cfg(test)]
mod fill_tests {
    use super::*;

    #[test]
    fn known_variables_fill_and_other_braces_stay() {
        let mut vars = BTreeMap::new();
        vars.insert("Speaker".to_string(), "Pastor Ann".to_string());
        assert_eq!(fill("Today: {Speaker}", &vars), "Today: Pastor Ann");
        assert_eq!(
            fill("{ Speaker } and {other}", &vars),
            "Pastor Ann and {other}"
        );
        assert_eq!(fill("open { only", &vars), "open { only");
        assert_eq!(fill("{Speaker}", &BTreeMap::new()), "{Speaker}");
    }

    #[test]
    fn the_audience_sees_variables_filled_in() {
        use crate::{Command, Engine, Item, PresentationId, Rect, SlideId};
        let slide = Slide {
            id: SlideId(1),
            elements: vec![Element::text(
                "Speaker: {Speaker}",
                Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                },
            )],
            stage_notes: String::new(),
            background: None,
            fill: None,
            template: None,
            cue: Default::default(),
            chords: Vec::new(),
            guides: Vec::new(),
        };
        let mut engine = Engine::new();
        engine
            .apply(Command::Load(Presentation {
                id: PresentationId(1),
                name: "Sunday".into(),
                items: vec![Item::new(1, "Welcome", vec![slide])],
                date: None,
                tags: Vec::new(),
                plan: None,
            }))
            .unwrap();
        engine.apply(Command::GoLive(None)).unwrap();
        let events = engine
            .apply(Command::SetVariable("Speaker".into(), "Pastor Ann".into()))
            .unwrap();
        assert_eq!(events.len(), 1);
        // Setting the same value again changes nothing.
        assert!(
            engine
                .apply(Command::SetVariable("Speaker".into(), "Pastor Ann".into()))
                .unwrap()
                .is_empty()
        );
        let text = |engine: &Engine| {
            AudienceView::from_snapshot(&engine.snapshot()).elements[0]
                .words()
                .unwrap()
        };
        assert_eq!(text(&engine), "Speaker: Pastor Ann");
        engine
            .apply(Command::RemoveVariable("Speaker".into()))
            .unwrap();
        assert_eq!(text(&engine), "Speaker: {Speaker}");
    }
}
