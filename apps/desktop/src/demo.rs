//! A built-in demo presentation, used until storage arrives (M4).
//! All text is original or in the public domain.

use lucerna_core::{Item, Presentation, Slide};

/// The presentation the app opens with.
pub fn presentation() -> Presentation {
    Presentation::new(
        1,
        "Demo service",
        vec![
            Item::new(
                1,
                "Welcome",
                vec![
                    Slide::text(1, "Welcome")
                        .with_stage_notes("Start the countdown when the band leaves the stage."),
                    Slide::text(2, "We're glad you're here"),
                ],
            ),
            Item::new(
                2,
                "Announcements",
                vec![
                    Slide::text(3, "Community lunch\nSunday after the service")
                        .with_stage_notes("Mention that everyone is invited."),
                    Slide::text(4, "Volunteers wanted\nTalk to us at the welcome desk"),
                ],
            ),
            Item::new(
                3,
                "Scripture",
                vec![
                    Slide::text(
                        5,
                        "Thy word is a lamp unto my feet,\nand a light unto my path.\nPsalm 119:105",
                    )
                    .with_stage_notes("Reader: please pause after this verse."),
                ],
            ),
            Item::new(
                4,
                "Display test",
                vec![
                    Slide::text(
                        6,
                        "A long line of text that should wrap neatly inside its box on every \
                         display, whatever its size or scaling",
                    )
                    .with_stage_notes("Check wrapping, sharpness and edges on each output."),
                    Slide::text(7, "Second display test slide"),
                ],
            ),
            Item::new(5, "Closing", vec![Slide::text(8, "Thank you for coming")]),
        ],
    )
}
