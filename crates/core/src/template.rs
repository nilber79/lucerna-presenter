//! Templates: a slide design with named placeholders. Slides and songs made
//! from a template keep their own words and pictures in the placeholders
//! and take everything else (places, looks, colors, decorations) from the
//! template, so changing the template changes them all.

use crate::model::{Element, ElementKind, Guide, Slide};

/// What an element is to a template.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Slot {
    /// Part of the template's design (a band, a logo), the same on every
    /// slide made from it.
    Design,
    /// A place each slide fills with its own words or picture, such as
    /// "Title", "Words" or "Picture".
    Placeholder(String),
}

/// The placeholder song and scripture words go into, and the one the
/// words editor edits, when a template has it.
pub const WORDS: &str = "Words";

/// The placeholder a Bible passage's reference goes into.
pub const REFERENCE: &str = "Reference";

/// The placeholder a song's credits go into, on the slide that shows them.
pub const CREDITS: &str = "Credits";

/// The placeholder a message's words go into, in a template made for
/// messages.
pub const MESSAGE: &str = "Message";

/// A named slide design.
#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    /// The template's name, unique in the library.
    pub name: String,
    /// The design. Its elements' slots say which are placeholders; the
    /// rest are design.
    pub slide: Slide,
}

impl Template {
    /// Makes a template from a slide: its placeholders stay placeholders,
    /// everything else becomes design.
    pub fn from_slide(name: impl Into<String>, slide: &Slide) -> Self {
        let mut slide = slide.clone();
        for e in &mut slide.elements {
            if !matches!(e.slot, Some(Slot::Placeholder(_))) {
                e.slot = Some(Slot::Design);
            }
        }
        for guide in &mut slide.guides {
            guide.design = false;
        }
        slide.template = None;
        Template {
            name: name.into(),
            slide,
        }
    }

    /// The template's placeholder names, in stacking order.
    pub fn placeholders(&self) -> Vec<&str> {
        self.slide
            .elements
            .iter()
            .filter_map(|e| match &e.slot {
                Some(Slot::Placeholder(name)) => Some(name.as_str()),
                _ => None,
            })
            .collect()
    }

    /// The template's guides and the slide's own.
    fn guides_for(&self, slide: &Slide) -> Vec<Guide> {
        let mut guides = self.slide.guides.clone();
        for guide in &mut guides {
            guide.design = true;
        }
        let own = slide.guides.iter().filter(|g| !g.design);
        for guide in own {
            let same = |g: &Guide| (g.upright, g.at) == (guide.upright, guide.at);
            if !guides.iter().any(same) {
                guides.push(*guide);
            }
        }
        guides
    }

    /// `slide` redone in this design. Each placeholder keeps what the slide
    /// had in the placeholder of that name; a slide that wasn't made from a
    /// template fills the text placeholders with its text boxes in order
    /// (the "Words" placeholder first gets the first box when there is only
    /// one). The slide's own extra elements stay on top.
    ///
    /// Boxes of another template that are still empty go away.
    pub fn apply(&self, slide: &Slide) -> Slide {
        let mut own: Vec<Option<Element>> = slide.elements.iter().cloned().map(Some).collect();
        // Placeholders the slide already fills, by name.
        let mut take_named = |name: &str| -> Option<Element> {
            own.iter_mut()
                .find(|e| {
                    e.as_ref()
                        .is_some_and(|e| e.slot == Some(Slot::Placeholder(name.to_string())))
                })
                .and_then(Option::take)
        };
        let mut filled: Vec<(usize, Option<Element>)> = Vec::new();
        for (i, part) in self.slide.elements.iter().enumerate() {
            if let Some(Slot::Placeholder(name)) = &part.slot {
                filled.push((i, take_named(name)));
            }
        }
        // Old-style slides: their unslotted text boxes and pictures go into
        // empty placeholders of the same kind. A lone text box goes into
        // "Words" when the template has it.
        let unslotted_texts = own
            .iter()
            .filter(|e| {
                e.as_ref()
                    .is_some_and(|e| e.slot.is_none() && e.source.is_none() && e.words().is_some())
            })
            .count();
        let mut order: Vec<usize> = (0..filled.len()).collect();
        if unslotted_texts == 1
            && let Some(at) = order.iter().position(|&k| {
                matches!(&self.slide.elements[filled[k].0].slot, Some(Slot::Placeholder(n)) if n == WORDS)
            })
        {
            let words = order.remove(at);
            order.insert(0, words);
        }
        for k in order {
            if filled[k].1.is_some() {
                continue;
            }
            let part = &self.slide.elements[filled[k].0];
            let same_kind = |e: &Element| {
                e.slot.is_none()
                    && e.source.is_none()
                    // One with a name of its own, such as the weather, stays
                    // what it is.
                    && (e.name.is_empty() || e.name.starts_with("Text "))
                    && std::mem::discriminant(&e.kind) == std::mem::discriminant(&part.kind)
            };
            filled[k].1 = own
                .iter_mut()
                .find(|e| e.as_ref().is_some_and(same_kind))
                .and_then(Option::take);
        }
        let mut filled = filled.into_iter();
        let mut next = filled.next();
        let mut elements = Vec::new();
        for (i, part) in self.slide.elements.iter().enumerate() {
            match &part.slot {
                Some(Slot::Placeholder(_)) => {
                    let mine = match &next {
                        Some((at, _)) if *at == i => next.take().and_then(|(_, e)| e),
                        _ => None,
                    };
                    next = filled.next().or(next);
                    elements.push(fill_placeholder(part, mine));
                }
                _ => {
                    let mut design = part.clone();
                    design.slot = Some(Slot::Design);
                    elements.push(design);
                }
            }
        }
        // Whatever the slide had besides: its own elements (not an old
        // template's design) stay, on top.
        elements.extend(own.into_iter().flatten().filter(|e| match e.slot {
            Some(Slot::Design) => false,
            Some(Slot::Placeholder(_)) => e.words().is_none_or(|w| !w.trim().is_empty()),
            None => true,
        }));
        Slide {
            id: slide.id,
            elements,
            stage_notes: slide.stage_notes.clone(),
            background: self
                .slide
                .background
                .clone()
                .or_else(|| slide.background.clone()),
            fill: self.slide.fill,
            chords: slide.chords.clone(),
            template: Some(self.name.clone()),
            cue: slide.cue.clone(),
            guides: self.guides_for(slide),
        }
    }
}

impl Template {
    /// `slide`, made from the template `old`, redone in this design
    /// instead: everything `old` brought goes away. What the operator put on
    /// the slide stays, in this template's placeholders as far as they go.
    pub fn replace(&self, old: &Template, slide: &Slide) -> Slide {
        let mut slide = slide.clone();
        let here = self.placeholders();
        slide.elements.retain_mut(|e| {
            let Some(Slot::Placeholder(name)) = e.slot.clone() else {
                return true;
            };
            if here.contains(&name.as_str()) {
                return true;
            }
            if let ElementKind::Picture(picture) = &e.kind {
                let brought = old.slide.elements.iter().any(|o| {
                    o.slot == e.slot
                        && matches!(&o.kind, ElementKind::Picture(p) if p.path == picture.path)
                });
                if brought {
                    return false;
                }
            }
            // Now a box like any other, for a free placeholder.
            e.slot = None;
            e.words().is_none_or(|w| !w.trim().is_empty())
        });
        if slide.background == old.slide.background {
            slide.background = None;
        }
        self.apply(&slide)
    }
}

/// A placeholder of the template holding the slide's own content: the
/// template's place and look with the slide's words (with their word
/// formats) or picture file.
fn fill_placeholder(part: &Element, mine: Option<Element>) -> Element {
    let mut out = part.clone();
    // A box that shows a variable has no words of the slide's.
    if part.source.is_some() {
        return out;
    }
    let Some(mine) = mine else {
        // Nothing to put there: an empty text box, or the template's own
        // picture.
        if let ElementKind::Text(text) = &mut out.kind {
            text.set_text("");
        }
        return out;
    };
    match (&mut out.kind, mine.kind) {
        (ElementKind::Text(text), ElementKind::Text(words)) => {
            text.runs = words.runs;
            text.tidy();
        }
        (ElementKind::Picture(picture), ElementKind::Picture(own)) => picture.path = own.path,
        _ => {}
    }
    out.hidden = part.hidden;
    out
}

/// The index of a slide's main text box: the "Words" placeholder when
/// there is one, else the first text box.
pub fn main_text(slide: &Slide) -> Option<usize> {
    slide
        .elements
        .iter()
        .position(|e| e.words().is_some() && e.slot == Some(Slot::Placeholder(WORDS.into())))
        .or_else(|| {
            let own = |e: &Element| e.words().is_some() && e.source.is_none();
            slide.elements.iter().position(own)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::{Color, Shape, ShapeKind, TextBox};
    use crate::model::{Rect, SlideId};

    fn placeholder(name: &str, words: &str, x: f32) -> Element {
        let mut e = Element::text(
            words,
            Rect {
                x,
                y: 0.0,
                width: 0.5,
                height: 0.5,
            },
        );
        e.slot = Some(Slot::Placeholder(name.into()));
        e
    }

    #[test]
    fn another_template_replaces_the_first() {
        let first = template();
        let mut second = Slide::text(9, "Words go here");
        second.elements[0].slot = Some(Slot::Placeholder(WORDS.into()));
        let second = Template::from_slide("Plain", &second);
        let slide = Slide::text(1, "Amazing grace");
        let once = first.apply(&slide);
        let twice = second.replace(&first, &once);
        assert_eq!(twice.elements.len(), 1);
        assert_eq!(twice.elements[0].words().unwrap().trim(), "Amazing grace");
        assert_eq!(twice.template.as_deref(), Some("Plain"));
        // Back and forth adds nothing.
        let again = second.replace(&first, &first.replace(&second, &twice));
        assert_eq!(again, twice);
    }

    #[test]
    fn guides_follow_the_template_and_the_slide_keeps_its_own() {
        let guide = |at, design| Guide {
            upright: true,
            at,
            design,
        };
        let mut t = template();
        t.slide.guides = vec![guide(0.25, false)];
        let mut slide = Slide::text(1, "Words");
        slide.guides = vec![guide(0.5, false)];
        let made = t.apply(&slide);
        assert_eq!(made.guides, [guide(0.25, true), guide(0.5, false)]);
        // Another place in the template moves it on the slide.
        t.slide.guides = vec![guide(0.3, false)];
        let made = t.apply(&made);
        assert_eq!(made.guides, [guide(0.3, true), guide(0.5, false)]);
        let plain = Template::from_slide("Plain", &made);
        assert!(plain.slide.guides.iter().all(|g| !g.design));
    }

    fn template() -> Template {
        let band = Element::new(
            ElementKind::Shape(Shape::filled(ShapeKind::Rectangle, Color::WHITE)),
            Rect::FULL,
        );
        let mut title = placeholder("Title", "Title here", 0.1);
        if let ElementKind::Text(t) = &mut title.kind {
            t.style.size = 0.2;
        }
        let slide = Slide {
            id: SlideId(1),
            elements: vec![band, title, placeholder(WORDS, "Words here", 0.3)],
            stage_notes: String::new(),
            background: None,
            fill: Some(crate::design::Fill::Color(Color::BLACK)),
            template: None,
            cue: Default::default(),
            guides: Vec::new(),
            chords: Vec::new(),
        };
        Template::from_slide("Announcement", &slide)
    }

    #[test]
    fn a_plain_slide_puts_its_words_in_the_words_placeholder() {
        let t = template();
        assert_eq!(t.placeholders(), ["Title", WORDS]);
        let made = t.apply(&Slide::text(4, "Lunch on Sunday"));
        assert_eq!(made.id, SlideId(4));
        assert_eq!(made.template.as_deref(), Some("Announcement"));
        assert_eq!(made.elements.len(), 3);
        assert_eq!(made.elements[0].slot, Some(Slot::Design));
        assert_eq!(made.elements[1].words().as_deref(), Some(""));
        assert_eq!(made.elements[2].words().as_deref(), Some("Lunch on Sunday"));
        assert_eq!(made.elements[2].bounds.x, 0.3);
        assert_eq!(main_text(&made), Some(2));
    }

    #[test]
    fn a_changed_template_keeps_each_slides_words() {
        let mut t = template();
        let mut slide = t.apply(&Slide::text(1, "Body words"));
        slide.elements[1]
            .text_box_mut()
            .unwrap()
            .set_text("My title");
        // An element of the slide's own stays on top.
        slide.elements.push(Element::text("extra", Rect::FULL));
        // The template moves the title and drops the band.
        t.slide.elements.remove(0);
        t.slide.elements[0].bounds.x = 0.6;
        let redone = t.apply(&slide);
        assert_eq!(redone.elements.len(), 3);
        assert_eq!(redone.elements[0].words().as_deref(), Some("My title"));
        assert_eq!(redone.elements[0].bounds.x, 0.6);
        if let ElementKind::Text(TextBox { style, .. }) = &redone.elements[0].kind {
            assert_eq!(style.size, 0.2);
        }
        assert_eq!(redone.elements[1].words().as_deref(), Some("Body words"));
        assert_eq!(redone.elements[2].words().as_deref(), Some("extra"));
    }
}
