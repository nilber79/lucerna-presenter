//! A short service run end to end through the public API only.

use lucerna_core::{AudienceView, Command, Cursor, Engine, Item, Presentation, Slide, StageView};

#[test]
fn operator_runs_a_short_service() {
    let service = Presentation::new(
        1,
        "Sunday service",
        vec![
            Item::new(1, "Welcome", vec![Slide::text(1, "Welcome")]),
            Item::new(
                2,
                "Opening song",
                vec![
                    Slide::text(1, "Verse 1").with_stage_notes("Key of G"),
                    Slide::text(2, "Chorus"),
                ],
            ),
            Item::new(3, "Announcements", vec![Slide::text(1, "Potluck Sunday")]),
        ],
    );

    let mut engine = Engine::new();
    engine.apply(Command::Load(service)).unwrap();
    engine.apply(Command::GoLive(None)).unwrap();

    // Step into the song; the stage sees the note, the audience does not.
    engine.apply(Command::Next).unwrap();
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.cursor, Some(Cursor::new(1, 0)));
    let stage = StageView::from_snapshot(&snapshot);
    assert_eq!(stage.current.unwrap().notes, "Key of G");
    assert_eq!(stage.next.unwrap().item_name, "Opening song");
    assert!(!format!("{:?}", AudienceView::from_snapshot(&snapshot)).contains("Key of G"));

    // Prayer: clear the words, then carry on.
    engine.apply(Command::ClearSlide).unwrap();
    assert!(
        AudienceView::from_snapshot(&engine.snapshot())
            .elements
            .is_empty()
    );
    engine.apply(Command::Next).unwrap();
    engine.apply(Command::Next).unwrap();
    assert_eq!(engine.snapshot().cursor, Some(Cursor::new(2, 0)));

    // Jump back to the chorus, then end.
    engine.apply(Command::GoTo(Cursor::new(1, 1))).unwrap();
    engine.apply(Command::End).unwrap();
    let snapshot = engine.snapshot();
    assert!(!snapshot.is_live());
    assert!(snapshot.presentation.is_some());
}
