//! What lies over the slides or the stage: messages, which are words the
//! operator types, and overlays, which are designs. Both show for a set
//! time or until taken off. A message looks like the template chosen for
//! it; without one, its words sit in a bar at the bottom.

use crate::language::t;
use std::{sync::Arc, time::Duration};

use gpui::{App, Entity, Global};
use lucerna_core::{
    Color, Command, Element, ElementKind, MESSAGE, Overlay, OverlayKind, OverlayPlace, Rect, Shape,
    ShapeKind, Slide, Slot, Template,
};
use lucerna_storage::{
    settings::{MessageSetting, PlaceSetting},
    templates,
};

use crate::{live::Live, settings::AppSettings};

/// Which of those on the screens were changed since they were shown.
#[derive(Default)]
struct Changed(Vec<(OverlayKind, u32)>);

impl Global for Changed {}

/// What a message shows.
pub(crate) fn message(message: &MessageSetting, designs: &[Template]) -> Overlay {
    let design = message
        .template
        .as_ref()
        .and_then(|name| designs.iter().find(|t| &t.name == name));
    let slide = match design {
        Some(template) => {
            let mut words = Slide::text(1, &message.text);
            if template.placeholders().contains(&MESSAGE) {
                words.elements[0].slot = Some(Slot::Placeholder(MESSAGE.into()));
            }
            template.apply(&words)
        }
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

pub(crate) fn place(place: &PlaceSetting) -> OverlayPlace {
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
        // They come from the audience; see `audience.rs`.
        OverlayKind::Audience | OverlayKind::Captions => None,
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

/// After a change to one that is on the screens: it stays there as it is
/// until the operator updates the screens.
pub fn refresh(
    live: &Entity<Live>,
    settings: &Entity<AppSettings>,
    kind: OverlayKind,
    id: u32,
    cx: &mut App,
) {
    let now = find(settings, kind, id, cx).map(|(overlay, _)| overlay);
    let same = live
        .read(cx)
        .snapshot()
        .overlays
        .iter()
        .find(|o| (o.kind, o.id) == (kind, id))
        .is_none_or(|on| {
            now.as_ref()
                .is_some_and(|now| (&on.slide, &on.place) == (&now.slide, &now.place))
        });
    let changed = &mut cx.default_global::<Changed>().0;
    changed.retain(|c| *c != (kind, id));
    if !same {
        changed.push((kind, id));
    }
}

/// Whether one on the screens was changed since it was shown.
pub fn any_changed(live: &Entity<Live>, cx: &App) -> bool {
    cx.try_global::<Changed>()
        .is_some_and(|c| c.0.iter().any(|(kind, id)| is_shown(live, *kind, *id, cx)))
}

/// Shows those on the screens as they are now.
pub fn show_changes(live: &Entity<Live>, settings: &Entity<AppSettings>, cx: &mut App) {
    for (kind, id) in std::mem::take(&mut cx.default_global::<Changed>().0) {
        if is_shown(live, kind, id, cx) {
            show(live, settings, kind, id, cx);
        }
    }
}

/// Words on a bar along the bottom: dark over the slides, gold on stage,
/// where someone has to notice.
/// The bar as a template: how a message without one looks on the audience's
/// screens or on the stage, and what a new template for messages starts as.
pub(crate) fn bar_template(name: &str, stage: bool) -> Template {
    let mut slide = bar(t("Your message goes here"), stage);
    slide.elements[1].slot = Some(Slot::Placeholder(MESSAGE.into()));
    Template::from_slide(name, &slide)
}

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
            OverlayKind::Message => t("That message was deleted").into(),
            OverlayKind::Design | OverlayKind::Audience | OverlayKind::Captions => {
                t("That overlay was deleted").into()
            }
        });
    };
    live.update(cx, |l, cx| l.apply(Command::ShowOverlay(shown), cx));
    cx.default_global::<Changed>()
        .0
        .retain(|c| *c != (kind, id));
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

    #[test]
    fn a_message_fills_the_message_box_of_its_design() {
        let mut design = bar_template("Mine", true);
        let mut title = Element::text("Notice", Rect::FULL);
        title.slot = Some(Slot::Design);
        design.slide.elements.push(title);
        let setting = MessageSetting {
            text: "Nursery needs you".into(),
            template: Some("Mine".into()),
            ..Default::default()
        };
        let shown = message(&setting, &[design]).slide;
        assert_eq!(shown.elements.len(), 3);
        let words = |i: usize| shown.elements[i].words();
        assert_eq!(words(1).as_deref(), Some("Nursery needs you"));
        assert_eq!(words(2).as_deref(), Some("Notice"));
        // The box's own size and color, not those of plain words.
        assert_eq!(shown.elements[1].text_box().unwrap().style.size, 0.07);
    }
}
