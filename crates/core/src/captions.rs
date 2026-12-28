//! Turns what speech recognition hears into caption lines that people can
//! read: words fill the last line, a full line moves up, and what has been
//! read stays where it was.

use std::collections::VecDeque;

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
}
