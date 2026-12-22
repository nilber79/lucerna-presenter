//! Messages: words or a design (a logo, a lower third) shown over the
//! slides, for a set time or until taken off. They look like the template
//! chosen for them; without one, words sit in a bar at the bottom.

use std::{sync::Arc, time::Duration};

use gpui::{App, Entity};
use lucerna_core::{
    Color, Command, Element, ElementKind, Overlay, Rect, Shape, ShapeKind, Slide, Template,
};
use lucerna_storage::{settings::MessageSetting, templates};

use crate::{live::Live, settings::AppSettings};

/// What a message shows.
pub fn overlay(message: &MessageSetting, designs: &[Template]) -> Overlay {
    let design = message
        .template
        .as_ref()
        .and_then(|name| designs.iter().find(|t| &t.name == name));
    let slide = match design {
        Some(template) => template.apply(&Slide::text(1, &message.text)),
        None => bar(&message.text),
    };
    Overlay {
        id: message.id,
        name: message.name.clone(),
        slide,
    }
}

/// Words on a dark bar along the bottom.
fn bar(text: &str) -> Slide {
    let bounds = Rect {
        x: 0.0,
        y: 0.84,
        width: 1.0,
        height: 0.12,
    };
    let mut slide = Slide::text(1, "");
    slide.elements = vec![
        Element::new(
            ElementKind::Shape(Shape::filled(
                ShapeKind::Rectangle,
                Color {
                    r: 7,
                    g: 22,
                    b: 41,
                    a: 225,
                },
            )),
            bounds,
        ),
        Element::text(
            text,
            Rect {
                x: 0.04,
                width: 0.92,
                ..bounds
            },
        ),
    ];
    if let Some(words) = slide.elements[1].text_box_mut() {
        words.style.size = 0.05;
    }
    slide
}

/// Shows the message with this id, and takes it off again after its time.
/// Returns why, if it could not.
pub fn show(
    live: &Entity<Live>,
    settings: &Entity<AppSettings>,
    id: u32,
    cx: &mut App,
) -> Option<String> {
    let Some(message) = settings
        .read(cx)
        .get()
        .messages
        .iter()
        .find(|m| m.id == id)
        .cloned()
    else {
        return Some("That message was deleted".into());
    };
    let designs = templates::list(&crate::document::templates_folder());
    let shown = overlay(&message, &designs);
    live.update(cx, |l, cx| l.apply(Command::ShowOverlay(shown), cx));
    if message.hide_after > 0 {
        let mine = live.read(cx).snapshot().overlays.last().cloned();
        let live = live.clone();
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_secs(u64::from(message.hide_after)))
                .await;
            cx.update(|cx| {
                // Shown again since: that showing has its own time.
                let still = live
                    .read(cx)
                    .snapshot()
                    .overlays
                    .iter()
                    .any(|o| mine.as_ref().is_some_and(|m| Arc::ptr_eq(o, m)));
                if still {
                    live.update(cx, |l, cx| l.apply(Command::HideOverlay(id), cx));
                }
            });
        })
        .detach();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_without_a_design_is_a_bar_with_its_words() {
        let message = MessageSetting {
            id: 3,
            name: "Car".into(),
            text: "Blue Honda, lights on".into(),
            template: None,
            hide_after: 0,
        };
        let shown = overlay(&message, &[]);
        assert_eq!(shown.id, 3);
        assert_eq!(shown.slide.elements.len(), 2);
        assert_eq!(
            shown.slide.elements[1].words().as_deref(),
            Some("Blue Honda, lights on")
        );
    }
}
