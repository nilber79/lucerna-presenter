//! Turns what speech recognition hears into caption lines that people can
//! read: words fill the last line, a full line moves up, and what has been
//! read stays where it was.

use std::collections::VecDeque;

use crate::{Color, Element, ElementKind, HAlign, Rect, Shape, ShapeKind, Slide};

/// How many finished lines are kept: more than any screen shows.
const KEPT: usize = 12;

/// The captions of what is being said.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Captions {
    /// Lines that no longer change, oldest first.
    lines: VecDeque<String>,
    /// How many characters of the sentence going on are in `lines`.
    placed: usize,
    /// The rest of it, which recognition may still correct.
    open: String,
    /// When something was last heard, in milliseconds.
    heard_at: u64,
}

impl Captions {
    /// `sentence` is all of what was heard since the last [`Self::end`], and
    /// may correct its last words. Lines hold up to `width` characters.
    pub fn hear(&mut self, sentence: &str, width: usize, now: u64) {
        let sentence = sentence.trim();
        // Lines that moved up stay, even if a word in them was corrected.
        let rest: String = sentence.chars().skip(self.placed).collect();
        if rest.trim() == self.open {
            return;
        }
        self.heard_at = now;
        self.open = rest.trim().to_string();
        while let Some(end) = full_line(&self.open, width.max(1)) {
            let line = self.open[..end].trim_end().to_string();
            let left = self.open[end..].trim_start().to_string();
            self.placed = sentence.chars().count() - left.chars().count();
            self.push(line);
            self.open = left;
        }
    }

    /// The sentence is over: what comes next starts on a line of its own.
    pub fn end(&mut self) {
        let open = std::mem::take(&mut self.open);
        if !open.is_empty() {
            self.push(open);
        }
        self.placed = 0;
    }

    /// Takes everything away.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The last `count` lines, or none when it has been quiet for `rest`
    /// milliseconds.
    pub fn lines(&self, count: usize, rest: u64, now: u64) -> Vec<&str> {
        if now.saturating_sub(self.heard_at) >= rest {
            return Vec::new();
        }
        let all = self
            .lines
            .iter()
            .map(String::as_str)
            .chain((!self.open.is_empty()).then_some(self.open.as_str()));
        let skip = self.lines.len() + usize::from(!self.open.is_empty());
        all.skip(skip.saturating_sub(count)).collect()
    }

    fn push(&mut self, line: String) {
        self.lines.push_back(line);
        if self.lines.len() > KEPT {
            self.lines.pop_front();
        }
    }
}

/// How captions look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaptionLook {
    /// The size of the letters, as a share of the picture's height.
    pub size: f32,
    /// At the top of the picture instead of the bottom.
    pub top: bool,
}

/// What a line of captions usually holds at most, on TV too.
const LINE: f32 = 42.0;
/// The widest letters get on average, as a share of their size.
const LETTER: f32 = 0.56;
/// The widest the lines get, as a share of the picture's width.
const WIDEST: f32 = 0.88;
const LINE_HEIGHT: f32 = 1.25;

impl CaptionLook {
    /// How wide a letter is, as a share of the picture's width.
    fn letter(&self) -> f32 {
        // Slides are 16 to 9.
        self.size.max(0.01) * LETTER * 9.0 / 16.0
    }

    /// How many characters go in a line.
    pub fn width(&self) -> usize {
        (WIDEST / self.letter()).min(LINE) as usize
    }

    /// The lines on a dark box, so they can be read over anything. They
    /// begin at the left, so words that are there don't move when more come.
    pub fn slide(&self, lines: &[&str]) -> Slide {
        let mut slide = Slide::text(1, "");
        slide.elements.clear();
        if lines.is_empty() {
            return slide;
        }
        let high = self.size * LINE_HEIGHT * lines.len() as f32;
        let wide = self.width() as f32 * self.letter();
        let (beside, above) = (self.size * 0.4, self.size * 0.3);
        let words = Rect {
            x: (1.0 - wide) / 2.0,
            y: if self.top {
                0.05 + above
            } else {
                0.95 - above - high
            },
            width: wide,
            height: high,
        };
        slide.elements.push(Element::new(
            ElementKind::Shape(Shape {
                corner_radius: 0.01,
                ..Shape::filled(
                    ShapeKind::RoundedRectangle,
                    Color {
                        r: 0,
                        g: 0,
                        b: 0,
                        a: 215,
                    },
                )
            }),
            Rect {
                x: words.x - beside,
                y: words.y - above,
                width: words.width + 2.0 * beside,
                height: words.height + 2.0 * above,
            },
        ));
        let mut text = Element::text(lines.join("\n"), words);
        if let Some(text) = text.text_box_mut() {
            text.style.size = self.size;
            text.style.color = Color::WHITE;
            text.style.align = HAlign::Left;
            text.style.padding = 0.0;
            text.style.line_spacing = LINE_HEIGHT;
        }
        slide.elements.push(text);
        slide
    }
}

/// Where the first line of `text` ends, if there is more than fits in it.
fn full_line(text: &str, width: usize) -> Option<usize> {
    let (over, _) = text.char_indices().nth(width)?;
    if text[over..].starts_with(' ') {
        return Some(over);
    }
    // Between words, or inside one that is longer than a line.
    Some(text[..over].rfind(' ').filter(|at| *at > 0).unwrap_or(over))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_fill_a_line_and_full_lines_move_up() {
        let mut c = Captions::default();
        c.hear("Good morning", 20, 0);
        assert_eq!(c.lines(2, 5000, 0), ["Good morning"]);
        c.hear("Good morning everyone and welcome", 20, 100);
        assert_eq!(
            c.lines(2, 5000, 100),
            ["Good morning", "everyone and welcome"]
        );
        c.hear("Good morning everyone and welcome to our service", 20, 200);
        assert_eq!(
            c.lines(2, 5000, 200),
            ["everyone and welcome", "to our service"]
        );
    }

    #[test]
    fn corrections_change_only_the_open_line() {
        let mut c = Captions::default();
        c.hear("one two three for", 9, 0);
        assert_eq!(c.lines(3, 5000, 0), ["one two", "three for"]);
        c.hear("One two three four", 9, 1);
        assert_eq!(c.lines(3, 5000, 1), ["one two", "three", "four"]);
        // Shorter than what is on the lines already.
        c.hear("One", 9, 2);
        assert_eq!(c.lines(3, 5000, 2), ["one two", "three"]);
    }

    #[test]
    fn sentences_start_on_their_own_line() {
        let mut c = Captions::default();
        c.hear("Hello.", 20, 0);
        c.end();
        c.hear("How are you?", 20, 1);
        assert_eq!(c.lines(2, 5000, 1), ["Hello.", "How are you?"]);
        c.end();
        c.end();
        assert_eq!(c.lines(9, 5000, 1), ["Hello.", "How are you?"]);
    }

    #[test]
    fn they_go_when_it_is_quiet() {
        let mut c = Captions::default();
        c.hear("Amen", 20, 1000);
        // The same again isn't new.
        c.hear("Amen", 20, 3000);
        assert_eq!(c.lines(2, 4000, 4999), ["Amen"]);
        assert!(c.lines(2, 4000, 5000).is_empty());
    }

    #[test]
    fn long_words_and_other_letters_are_cut_between_characters() {
        let mut c = Captions::default();
        c.hear("ññññññññññ", 4, 0);
        assert_eq!(c.lines(5, 5000, 0), ["ññññ", "ññññ", "ññ"]);
    }

    #[test]
    fn large_letters_make_shorter_lines_that_fit() {
        let look = |size| CaptionLook { size, top: false };
        assert_eq!(look(0.05).width(), 42);
        assert!(look(0.09).width() < 35);
        for size in [0.03, 0.05, 0.12] {
            let slide = look(size).slide(&["One", "Two"]);
            assert_eq!(slide.elements.len(), 2);
            for e in &slide.elements {
                assert!(e.bounds.x >= 0.0 && e.bounds.x + e.bounds.width <= 1.0);
                assert!(e.bounds.y >= 0.0 && e.bounds.y + e.bounds.height <= 1.0);
            }
        }
        assert!(look(0.05).slide(&[]).elements.is_empty());
    }
}
