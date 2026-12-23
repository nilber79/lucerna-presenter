//! What lies over the slides or the stage: messages, which are words the
//! operator types, and overlays, which are designs. Both show for a set
//! time or until taken off. A message looks like the template chosen for
//! it; without one, its words sit in a bar at the bottom.

use std::{sync::Arc, time::Duration};

use gpui::{App, Entity};
use lucerna_core::{
    Color, Command, Element, ElementKind, Overlay, OverlayKind, OverlayPlace, Rect, Shape,
    ShapeKind, Slide, Template,
};
use lucerna_storage::{
    settings::{MessageSetting, PlaceSetting},
    templates,
};

use crate::{live::Live, settings::AppSettings};

/// What a message shows.
fn message(message: &MessageSetting, designs: &[Template]) -> Overlay {
    let design = message
        .template
        .as_ref()
        .and_then(|name| designs.iter().find(|t| &t.name == name));
    let slide = match design {
        Some(template) => template.apply(&Slide::text(1, &message.text)),
        None => bar(&message.text, message.place != PlaceSetting::Audience),
    };
    Overlay {
        kind: OverlayKind::Message,
        id: message.id,
        name: message.name.clone(),
        place: place(&message.place),
        slide,
    }
}

fn place(place: &PlaceSetting) -> OverlayPlace {
    match place {
        PlaceSetting::Audience => OverlayPlace::Audience,
        PlaceSetting::Stage => OverlayPlace::Stage,
        PlaceSetting::Outputs(ids) => OverlayPlace::Outputs(ids.clone()),
    }
}

/// The message or overlay with this id as it is now, and the seconds it
/// stays.
fn find(
    settings: &Entity<AppSettings>,
    kind: OverlayKind,
    id: u32,
    cx: &App,
) -> Option<(Overlay, u32)> {
    let saved = settings.read(cx).get();
    match kind {
        OverlayKind::Message => {
            let found = saved.messages.iter().find(|m| m.id == id)?;
            let designs = match found.template {
                Some(_) => templates::list(&crate::document::templates_folder()),
                None => Vec::new(),
            };
            Some((message(found, &designs), found.hide_after))
        }
        OverlayKind::Design => {
            let found = saved.overlays.iter().find(|o| o.id == id)?;
            let shown = Overlay {
                kind,
                id,
                name: found.name.clone(),
                place: place(&found.place),
                slide: crate::overlays::design(&found.name, cx)?,
            };
            Some((shown, found.hide_after))
        }
    }
}

/// Whether it is on the screens.
pub fn is_shown(live: &Entity<Live>, kind: OverlayKind, id: u32, cx: &App) -> bool {
    live.read(cx)
        .snapshot()
        .overlays
        .iter()
        .any(|o| (o.kind, o.id) == (kind, id))
}

/// Takes one off.
pub fn hide(live: &Entity<Live>, kind: OverlayKind, id: u32, cx: &mut App) {
    live.update(cx, |l, cx| l.apply(Command::HideOverlay(kind, id), cx));
}

/// After a change to one that is on the screens: it changes there too.
pub fn refresh(
    live: &Entity<Live>,
    settings: &Entity<AppSettings>,
    kind: OverlayKind,
    id: u32,
    cx: &mut App,
) {
    if is_shown(live, kind, id, cx) {
        show(live, settings, kind, id, cx);
    }
}

/// Words on a bar along the bottom: dark over the slides, gold on stage,
/// where someone has to notice.
fn bar(text: &str, stage: bool) -> Slide {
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
                if stage {
                    Color::rgb(245, 166, 35)
                } else {
                    Color {
                        r: 7,
                        g: 22,
                        b: 41,
                        a: 225,
                    }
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
        words.style.size = if stage { 0.07 } else { 0.05 };
        if stage {
            words.style.color = Color::rgb(7, 22, 41);
        }
    }
    slide
}

/// Shows the message or overlay with this id, and takes it off again after
/// its time. Returns why, if it could not.
pub fn show(
    live: &Entity<Live>,
    settings: &Entity<AppSettings>,
    kind: OverlayKind,
    id: u32,
    cx: &mut App,
) -> Option<String> {
    let Some((shown, stays)) = find(settings, kind, id, cx) else {
        return Some(match kind {
            OverlayKind::Message => "That message was deleted".into(),
            OverlayKind::Design => "That overlay was deleted".into(),
        });
    };
    live.update(cx, |l, cx| l.apply(Command::ShowOverlay(shown), cx));
    if stays > 0 {
        let mine = live.read(cx).snapshot().overlays.last().cloned();
        let live = live.clone();
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_secs(u64::from(stays)))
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
                    hide(&live, kind, id, cx);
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
        let setting = MessageSetting {
            id: 3,
            name: "Car".into(),
            text: "Blue Honda, lights on".into(),
            ..Default::default()
        };
        let shown = message(&setting, &[]);
        assert_eq!(shown.id, 3);
        assert_eq!(shown.slide.elements.len(), 2);
        assert_eq!(
            shown.slide.elements[1].words().as_deref(),
            Some("Blue Honda, lights on")
        );
    }
}
