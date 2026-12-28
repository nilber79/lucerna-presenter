//! Finding words in songs and presentations, and putting others in their
//! place.

use std::ops::Range;

use crate::{
    design::TextBox,
    model::{Element, ElementKind, Item},
};

/// Words to look for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Find {
    /// The words.
    pub words: String,
    /// Capitals count.
    pub match_case: bool,
    /// Not as a part of longer words.
    pub whole_words: bool,
}

/// A line with the words in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundLine {
    /// The part of the song, or the slide.
    pub place: String,
    /// The line as it is.
    pub line: String,
    /// The line with the other words.
    pub after: String,
    /// How many times the words are in it.
    pub times: usize,
}

impl Find {
    /// Where the words are in `text`, in bytes, none over another.
    pub fn places(&self, text: &str) -> Vec<Range<usize>> {
        let mut found = Vec::new();
        if self.words.is_empty() {
            return found;
        }
        let mut before: Option<char> = None;
        let mut from = 0;
        for (at, c) in text.char_indices() {
            if at >= from
                && let Some(len) = self.fits(&text[at..])
            {
                let end = at + len;
                let inside = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                let starts = self.words.chars().next();
                let ends = self.words.chars().next_back();
                let part = (inside(before) && inside(starts))
                    || (inside(text[end..].chars().next()) && inside(ends));
                if !(self.whole_words && part) {
                    found.push(at..end);
                    from = end;
                }
            }
            before = Some(c);
        }
        found
    }

    /// How many bytes at the start of `text` are the words, if they are
    /// there.
    fn fits(&self, text: &str) -> Option<usize> {
        let mut rest = text.char_indices();
        for want in self.words.chars() {
            let (_, is) = rest.next()?;
            let same = is == want
                || (!self.match_case && is.to_lowercase().eq(want.to_lowercase()))
                // Typed and curly apostrophes are the same to people.
                || (matches!(is, '\'' | '\u{2019}') && matches!(want, '\'' | '\u{2019}'));
            if !same {
                return None;
            }
        }
        Some(text.len() - rest.as_str().len())
    }

    fn replaced(&self, text: &str, with: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut from = 0;
        for place in self.places(text) {
            out.push_str(&text[from..place.start]);
            out.push_str(with);
            from = place.end;
        }
        out.push_str(&text[from..]);
        out
    }

    /// The lines of `item` with the words in them, and how they read with
    /// `with` instead. A part of a song counts once, however often it is
    /// sung.
    pub fn lines(&self, item: &Item, with: &str) -> Vec<FoundLine> {
        let mut found = Vec::new();
        let mut look = |place: &str, text: &str| {
            for line in text.lines() {
                let times = self.places(line).len();
                if times > 0 {
                    found.push(FoundLine {
                        place: place.to_string(),
                        line: line.trim().to_string(),
                        after: self.replaced(line, with).trim().to_string(),
                        times,
                    });
                }
            }
        };
        match &item.song {
            Some(song) => {
                for part in &song.parts {
                    look(&part.name, &part.text);
                }
            }
            None => {
                for (index, slide) in item.slides.iter().enumerate() {
                    for text in slide.elements.iter().filter_map(Element::words) {
                        look(&format!("Slide {}", index + 1), &text);
                    }
                }
            }
        }
        found
    }

    /// Puts `with` in the place of the words everywhere in `item`. Words
    /// keep their look.
    pub fn replace(&self, item: &mut Item, with: &str) {
        let in_box = |text: &mut TextBox| {
            // Line by line, as they are found.
            let all = text.text();
            let mut places = Vec::new();
            let mut start = 0;
            for line in all.split_inclusive('\n') {
                let inside = self.places(line.trim_end_matches(['\r', '\n']));
                places.extend(inside.into_iter().map(|p| p.start + start..p.end + start));
                start += line.len();
            }
            for place in places.into_iter().rev() {
                // New words look like the ones before them: here those are
                // the first letter of the old ones, which then goes.
                let first = all[place.clone()].chars().next().map_or(0, char::len_utf8);
                let rest = place.start + first;
                text.replace_range(rest, place.end, with);
                text.replace_range(place.start, rest, "");
            }
        };
        if let Some(song) = item.song.as_mut() {
            for part in &mut song.parts {
                let lines: Vec<String> = part
                    .text
                    .split('\n')
                    .map(|line| self.replaced(line, with))
                    .collect();
                part.set_words(lines.join("\n"));
            }
            for extra in &mut song.extras {
                let mut words = TextBox {
                    runs: std::mem::take(&mut extra.words),
                    ..TextBox::default()
                };
                in_box(&mut words);
                extra.words = words.runs;
            }
            item.rebuild();
        } else {
            for slide in &mut item.slides {
                for element in &mut slide.elements {
                    if let Some(text) = element.text_box_mut() {
                        in_box(text);
                    }
                    if let ElementKind::Data(data) = &mut element.kind {
                        for row in 0..data.rows.len() {
                            for column in 0..data.rows[row].len() {
                                let mut words = data.cell_words(&data.rows, row, column);
                                in_box(&mut words);
                                data.set_cell_words(row, column, &words);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        design::{Run, RunFormat},
        model::Slide,
        song::{Song, SongPart},
    };

    fn find(words: &str) -> Find {
        Find {
            words: words.into(),
            ..Find::default()
        }
    }

    #[test]
    fn capitals_and_whole_words_count_when_asked() {
        assert_eq!(find("saviour").places("Saviour, my SAVIOUR").len(), 2);
        let case = Find {
            match_case: true,
            ..find("Saviour")
        };
        assert_eq!(case.places("Saviour, my SAVIOUR").len(), 1);
        let whole = Find {
            whole_words: true,
            ..find("art")
        };
        assert_eq!(whole.places("Thou art my heart, art!").len(), 2);
        assert_eq!(find("aa").places("aaaa"), [0..2, 2..4]);
        assert_eq!(find("").places("a"), []);
        // Bytes stay right when small letters are longer or shorter.
        assert_eq!(find("x").places("\u{130}X").first(), Some(&(2..3)));
        assert_eq!(
            find("don't").places("I don\u{2019}t").first(),
            Some(&(2..9))
        );
    }

    #[test]
    fn songs_change_in_every_part_once() {
        let song = Song::new(vec![
            SongPart::new("Verse 1", "O Saviour dear\nSaviour, Saviour"),
            SongPart::new("Chorus", "Sing"),
        ]);
        let mut item = Item::song(1, "Hymn", song);
        let found = find("saviour").lines(&item, "Savior");
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].after, "Savior, Savior");
        assert_eq!(found[1].times, 2);
        find("saviour").replace(&mut item, "Savior");
        assert!(find("saviour").lines(&item, "").is_empty());
        let words = item.slides[0].elements[0].words().unwrap();
        assert!(words.starts_with("O Savior dear"));
    }

    #[test]
    fn slides_keep_the_look_of_their_words() {
        let mut slide = Slide::text(1, "one two two");
        let bold = RunFormat {
            bold: Some(true),
            ..RunFormat::default()
        };
        slide.elements[0].text_box_mut().unwrap().runs = vec![
            Run::plain("one "),
            Run {
                text: "two".into(),
                format: bold.clone(),
            },
            Run::plain(" two"),
        ];
        let mut item = Item::new(1, "Welcome", vec![slide]);
        find("two").replace(&mut item, "2");
        let text = item.slides[0].elements[0].text_box().unwrap();
        assert_eq!(text.text(), "one 2 2");
        assert_eq!(text.format_at(5), bold);
    }
}
