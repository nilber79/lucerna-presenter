//! Overlays: designs kept ready to lie over the slides or the stage, such
//! as a logo, a lower third or running credits. Each design is a file in
//! the library; where it shows and for how long is in the settings.

use std::path::PathBuf;

use gpui::{App, Entity, Global};
use lucerna_core::{
    Color, Element, ElementKind, HAlign, Rect, Scroll, Shape, ShapeKind, Slide, Template,
    particles::{Effect, EffectKind},
};
use lucerna_storage::{StorageError, settings::OverlaySetting, templates};

use crate::{folders, settings::AppSettings, variables::MUSIC_CREDITS};

/// The designs, as last read.
#[derive(Default)]
struct Designs(Vec<Template>);

impl Global for Designs {}

fn folder() -> PathBuf {
    folders::library().join("Overlays")
}

/// Reads the designs from their folder. One that was put there by hand
/// joins the list.
pub fn load(settings: &Entity<AppSettings>, cx: &mut App) {
    read(cx);
    let known = settings.read(cx).get().overlays.clone();
    let new: Vec<String> = designs(cx)
        .iter()
        .filter(|d| !known.iter().any(|o| o.name == d.name))
        .map(|d| d.name.clone())
        .collect();
    for name in new {
        add_setting(settings, name, cx);
    }
}

fn read(cx: &mut App) {
    cx.set_global(Designs(templates::list(&folder())));
}

fn designs(cx: &App) -> &[Template] {
    cx.try_global::<Designs>().map_or(&[], |d| &d.0)
}

/// The design with this name.
pub fn design(name: &str, cx: &App) -> Option<Slide> {
    designs(cx)
        .iter()
        .find(|t| t.name == name)
        .map(|t| t.slide.clone())
}

/// Keeps a design under its name.
pub fn save(design: &Template, cx: &mut App) -> Result<(), StorageError> {
    templates::save(&folder(), design)?;
    read(cx);
    Ok(())
}

/// Deletes a design.
pub fn remove(name: &str, cx: &mut App) -> Result<(), StorageError> {
    templates::remove(&folder(), name)?;
    read(cx);
    Ok(())
}

/// Adds an overlay with this design. Returns its id.
pub fn add(
    settings: &Entity<AppSettings>,
    name: &str,
    slide: Slide,
    cx: &mut App,
) -> Result<u32, StorageError> {
    let name = free_name(settings, name, cx);
    save(
        &Template {
            name: name.clone(),
            slide,
        },
        cx,
    )?;
    Ok(add_setting(settings, name, cx))
}

fn add_setting(settings: &Entity<AppSettings>, name: String, cx: &mut App) -> u32 {
    settings.update(cx, |s, cx| {
        let id = s.get().overlays.iter().map(|o| o.id).max().unwrap_or(0) + 1;
        s.update(
            |s| {
                s.overlays.push(OverlaySetting {
                    id,
                    name,
                    ..Default::default()
                })
            },
            cx,
        );
        id
    })
}

/// `name`, or with a number after it if an overlay has it already.
pub fn free_name(settings: &Entity<AppSettings>, name: &str, cx: &App) -> String {
    free_name_for("", settings, name, cx)
}

/// The same for the overlay that is called `own` now, which may keep its
/// name but for the capitals.
pub fn free_name_for(own: &str, settings: &Entity<AppSettings>, name: &str, cx: &App) -> String {
    let all = &settings.read(cx).get().overlays;
    let others = all.iter().map(|o| &o.name).filter(|n| *n != own);
    crate::design_pages::free(name, |n| {
        others.clone().any(|other| other.eq_ignore_ascii_case(n))
    })
}

/// Gives a design another name.
pub fn rename(from: &str, design: &Template, cx: &mut App) -> Result<(), StorageError> {
    templates::rename(&folder(), from, design)?;
    read(cx);
    Ok(())
}

/// What a new overlay can start as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Empty,
    LowerThird,
    MusicCredits,
    Clock,
    /// Something that moves over everything.
    Effect(EffectKind),
}

impl Start {
    /// The effects, for while that add-on is on.
    pub fn effects() -> impl Iterator<Item = Start> {
        EffectKind::ALL.into_iter().map(Start::Effect)
    }

    pub const ALL: [Start; 4] = [
        Start::Empty,
        Start::LowerThird,
        Start::MusicCredits,
        Start::Clock,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Start::Empty => "Empty",
            Start::LowerThird => "Lower third",
            Start::MusicCredits => "Music credits",
            Start::Clock => "Clock",
            Start::Effect(kind) => crate::visual_effects::name(kind),
        }
    }

    /// The design it starts with.
    pub fn slide(self) -> Slide {
        let mut slide = Slide::text(1, "");
        slide.elements = match self {
            Start::Empty => vec![text(
                "Your words",
                rect(0.1, 0.4, 0.8, 0.2),
                0.08,
                HAlign::Center,
            )],
            Start::LowerThird => {
                let mut bar = Shape::filled(ShapeKind::Rectangle, Color::rgb(245, 166, 35));
                bar.corner_radius = 0.0;
                vec![
                    band(rect(0.05, 0.74, 0.5, 0.16), 225),
                    Element::new(ElementKind::Shape(bar), rect(0.05, 0.74, 0.006, 0.16)),
                    text("Name", rect(0.07, 0.75, 0.47, 0.08), 0.055, HAlign::Left),
                    text(
                        "What they do",
                        rect(0.07, 0.82, 0.47, 0.07),
                        0.035,
                        HAlign::Left,
                    ),
                ]
            }
            Start::MusicCredits => {
                let mut line = text(
                    &format!("{{{MUSIC_CREDITS}}}"),
                    rect(0.0, 0.92, 1.0, 0.08),
                    0.035,
                    HAlign::Left,
                );
                if let Some(t) = line.text_box_mut() {
                    t.style.scroll = Some(Scroll {
                        up: false,
                        speed: 0.2,
                    });
                }
                vec![band(rect(0.0, 0.92, 1.0, 0.08), 170), line]
            }
            Start::Effect(kind) => vec![Element::new(
                ElementKind::Effect(Effect::new(kind)),
                Rect::FULL,
            )],
            Start::Clock => {
                let mut clock = text("", rect(0.76, 0.04, 0.2, 0.1), 0.06, HAlign::Right);
                clock.source = Some(lucerna_core::BoxContent::Clock(
                    lucerna_core::ClockFormat::ShortAmPm,
                ));
                vec![clock]
            }
        };
        slide
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// Words that read over any picture.
fn text(words: &str, bounds: Rect, size: f32, align: HAlign) -> Element {
    let mut element = Element::text(words, bounds);
    if let Some(t) = element.text_box_mut() {
        t.style.size = size;
        t.style.align = align;
        t.style.shadow = Some(lucerna_core::SHADOW);
    }
    element
}

/// A dark band behind words.
fn band(bounds: Rect, a: u8) -> Element {
    Element::new(
        ElementKind::Shape(Shape::filled(
            ShapeKind::Rectangle,
            Color {
                r: 7,
                g: 22,
                b: 41,
                a,
            },
        )),
        bounds,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_overlay_starts_as_fits_on_the_screen() {
        for start in Start::ALL.into_iter().chain(Start::effects()) {
            let slide = start.slide();
            assert!(!slide.elements.is_empty(), "{start:?}");
            for e in &slide.elements {
                let b = e.bounds;
                assert!(b.x + b.width <= 1.001 && b.y + b.height <= 1.001);
            }
        }
    }
}
