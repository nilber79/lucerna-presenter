//! What each output role is allowed to see.
//!
//! Outputs don't read [`LiveSnapshot`] directly. Each gets a view built for
//! its role. [`AudienceView`] has no field for stage notes or anything else
//! meant only for the stage, so stage-only content can't reach the audience
//! by mistake: the type has nowhere to put it.

use crate::engine::{Cursor, LiveSnapshot};
use crate::model::{Element, MediaRef, Presentation, Slide};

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
}

impl AudienceView {
    /// Builds the audience view of a snapshot.
    pub fn from_snapshot(snapshot: &LiveSnapshot) -> Self {
        let elements = match snapshot.current_slide() {
            Some(slide) if !snapshot.slide_cleared && !snapshot.blanked => slide.elements.clone(),
            _ => Vec::new(),
        };
        let background = match snapshot.current_slide() {
            Some(slide) if !snapshot.blanked => slide.background.clone(),
            _ => None,
        };
        AudienceView {
            blanked: snapshot.blanked,
            elements,
            background,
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
}

impl StageSlide {
    fn new(presentation: &Presentation, position: Cursor, slide: &Slide) -> Self {
        StageSlide {
            position,
            item_name: presentation.items[position.item].name.clone(),
            elements: slide.elements.clone(),
            notes: slide.stage_notes.clone(),
        }
    }
}

/// What the stage output shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StageView {
    /// The live slide, shown even when it is cleared or blanked for the
    /// audience, so the people on stage keep their place.
    pub current: Option<StageSlide>,
    /// The slide `Next` would show.
    pub next: Option<StageSlide>,
    /// Whether the audience currently sees the slide.
    pub audience_sees_slide: bool,
}

impl StageView {
    /// Builds the stage view of a snapshot.
    pub fn from_snapshot(snapshot: &LiveSnapshot) -> Self {
        let (Some(presentation), Some(cursor)) =
            (snapshot.presentation.as_deref(), snapshot.cursor)
        else {
            return StageView::default();
        };
        let at = |c: Cursor| {
            presentation
                .slide(c.item, c.slide)
                .map(|slide| StageSlide::new(presentation, c, slide))
        };
        StageView {
            current: at(cursor),
            next: snapshot.next_cursor().and_then(at),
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
    fn audience_is_empty_when_cleared_or_blanked_but_stage_keeps_its_place() {
        let mut e = engine();
        e.apply(Command::GoLive(None)).unwrap();
        assert_eq!(AudienceView::from_snapshot(&e.snapshot()).elements.len(), 1);

        e.apply(Command::ClearSlide).unwrap();
        let s = e.snapshot();
        assert!(AudienceView::from_snapshot(&s).elements.is_empty());
        let stage = StageView::from_snapshot(&s);
        assert!(stage.current.is_some());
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
