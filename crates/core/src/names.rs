//! The names of a slide's text boxes. A layout shows the box with the name it
//! asks for, on every slide that has one. So every text box has a name from
//! the start: what the operator called it, or else a standard one.

use crate::{
    CREDITS, REFERENCE, Slot, WORDS,
    layout::BoxContent,
    model::{Element, Slide},
};

/// What the name of a variable about the weather starts with. A box with
/// one of these is called [`WEATHER`].
const FORECAST: [&str; 2] = ["{Weather", "{Temperature"];

/// The standard name of a box with the weather.
pub const WEATHER: &str = "Weather";

/// What operators read for names that files and templates write another way.
const SHOWN: [(&str, &str); 3] = [
    (WORDS, "Main text"),
    (REFERENCE, "Bible reference"),
    (CREDITS, "Song credits"),
];

/// How the operator reads `name`.
pub fn shown_name(name: &str) -> &str {
    let found = SHOWN.iter().find(|(kept, _)| *kept == name);
    found.map_or(name, |(_, shown)| shown)
}

/// How `typed` is kept: the other way around from [`shown_name`].
pub fn kept_name(typed: &str) -> &str {
    let typed = typed.trim();
    let same = |a: &str| a.to_lowercase() == typed.to_lowercase();
    let found = SHOWN.iter().find(|(kept, shown)| same(kept) || same(shown));
    found.map_or(typed, |(kept, _)| kept)
}

/// Whether two names ask for the same box, whatever their capitals.
pub fn same_name(a: &str, b: &str) -> bool {
    kept_name(a).to_lowercase() == kept_name(b).to_lowercase()
}

/// The name of each element that is a text box with words of its own, in
/// the order of the slide's elements.
///
/// Those without a name are the placeholder they are for; the first of the
/// others is the main text, unless the slide has a placeholder for that;
/// one with a variable alone is called what that is; the rest are numbered.
pub fn box_names(slide: &Slide) -> Vec<Option<String>> {
    let is_box = |e: &Element| {
        e.text_box().is_some() && matches!(e.source, None | Some(BoxContent::Variable(_)))
    };
    let mut names: Vec<Option<String>> = slide
        .elements
        .iter()
        .map(|e| e.label().filter(|_| is_box(e)).map(str::to_string))
        .collect();
    let words = Some(Slot::Placeholder(WORDS.into()));
    let mut has_main = slide.elements.iter().any(|e| e.slot == words)
        || names.iter().flatten().any(|n| same_name(n, WORDS));
    let mut count = 0;
    for (at, e) in slide.elements.iter().enumerate() {
        if !is_box(e) {
            continue;
        }
        count += 1;
        if names[at].is_some() {
            continue;
        }
        let said = e.words().unwrap_or_default();
        let name = if FORECAST.iter().any(|f| said.contains(f)) {
            free_name(&names, WEATHER)
        } else if !has_main && e.slot.is_none() {
            has_main = true;
            WORDS.to_string()
        } else if let Some(variable) = only_variable(&said) {
            free_name(&names, variable)
        } else {
            free_number(&names, "Text", count.max(2))
        };
        names[at] = Some(name);
    }
    names
}

/// The variable's name, if `words` are nothing but a `{name}`.
fn only_variable(words: &str) -> Option<&str> {
    let name = words.trim().strip_prefix('{')?.strip_suffix('}')?.trim();
    (!name.is_empty() && !name.contains(['{', '}', '\n'])).then_some(name)
}

/// `name`, or with a number behind it if one of `names` is the same.
fn free_name(names: &[Option<String>], name: &str) -> String {
    if names.iter().flatten().any(|n| same_name(n, name)) {
        free_number(names, shown_name(name), 2)
    } else {
        name.to_string()
    }
}

/// `name` with the first number from `from` on that none of `names` has.
fn free_number(names: &[Option<String>], name: &str, from: usize) -> String {
    (from..)
        .map(|n| format!("{name} {n}"))
        .find(|new| !names.iter().flatten().any(|n| same_name(n, new)))
        .unwrap_or_default()
}

/// Writes down the standard names of the boxes, so they keep them when
/// others come, go or change places. The main text goes on being the box
/// without a name.
pub fn keep_names(slide: &mut Slide) {
    let names = box_names(slide);
    for (e, name) in slide.elements.iter_mut().zip(names) {
        if let Some(name) = name.filter(|n| e.label().is_none() && n != WORDS) {
            e.name = name;
        }
    }
}

/// Gives the elements from `first` on, which were copied here, names that no
/// other box of the slide has.
pub fn name_copies(slide: &mut Slide, first: usize) {
    for at in first..slide.elements.len() {
        let mut names = box_names(slide);
        names.truncate(at);
        let e = &mut slide.elements[at];
        if e.text_box().is_some() && !e.name.is_empty() {
            // "Text 2" becomes "Text 3", not "Text 2 2".
            let stem = e.name.trim_end_matches(|c: char| c.is_ascii_digit());
            let stem = match stem.strip_suffix(' ') {
                Some(stem) if stem.len() + 1 < e.name.len() => stem.to_string(),
                _ => e.name.clone(),
            };
            if names.iter().flatten().any(|n| same_name(n, &e.name)) {
                e.name = free_number(&names, &stem, 2);
            }
        }
    }
    keep_names(slide);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rect;

    fn slide(words: &[&str]) -> Slide {
        let mut slide = Slide::text(1, "");
        slide.elements = words
            .iter()
            .map(|w| Element::text(*w, Rect::FULL))
            .collect();
        slide
    }

    fn names(slide: &Slide) -> Vec<String> {
        box_names(slide).into_iter().flatten().collect()
    }

    #[test]
    fn boxes_have_standard_names() {
        let mut s = slide(&["Welcome", "", "{Weather place}\nHigh 39", "Nursery"]);
        assert_eq!(names(&s), [WORDS, "Text 2", WEATHER, "Text 4"]);
        s.elements[1].slot = Some(Slot::Placeholder("Title".into()));
        s.elements[3].name = "Kids".into();
        assert_eq!(names(&s), [WORDS, "Title", WEATHER, "Kids"]);
        // With a placeholder for the main text, that is the main text.
        s.elements[1].slot = Some(Slot::Placeholder(WORDS.into()));
        assert_eq!(names(&s), ["Text 2", WORDS, WEATHER, "Kids"]);
        assert_eq!(names(&slide(&["{Temperature}"])), [WEATHER]);
        assert_eq!(names(&slide(&["Hi", "{Speaker}"])), [WORDS, "Speaker"]);
    }

    #[test]
    fn names_stay_when_boxes_go() {
        let mut s = slide(&["Welcome", "Nursery", "{Weather}"]);
        keep_names(&mut s);
        s.elements.swap(0, 1);
        assert_eq!(names(&s), ["Text 2", WORDS, WEATHER]);
        s.elements.remove(1);
        assert_eq!(names(&s), ["Text 2", WEATHER]);
    }

    #[test]
    fn copies_get_names_of_their_own() {
        let mut s = slide(&["Welcome", "Nursery", "{Weather}"]);
        keep_names(&mut s);
        let copies = s.elements.clone();
        s.elements.extend(copies);
        name_copies(&mut s, 3);
        assert_eq!(
            names(&s),
            [WORDS, "Text 2", WEATHER, "Text 4", "Text 3", "Weather 2"]
        );
    }

    #[test]
    fn typed_names_match_whatever_the_capitals() {
        assert_eq!(kept_name(" main text "), WORDS);
        assert_eq!(kept_name("Lyrics"), "Lyrics");
        assert_eq!(shown_name(REFERENCE), "Bible reference");
        assert!(same_name("lyrics", "Lyrics "));
        assert!(same_name("Main text", WORDS));
        assert!(!same_name("Text 2", "Text 3"));
    }
}
