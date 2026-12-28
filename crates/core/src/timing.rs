//! The recorded times of an item's slides: when each one came on while a
//! recording of the song played, to show them at the same moments again.

/// A slide and when it comes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    /// Milliseconds after the start.
    pub at_ms: u32,
    /// The slide's place in its item.
    pub slide: usize,
}

/// When the slides of an item come on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timing {
    /// The sound file they go with. Without one they go with the video
    /// behind them, or with the time since the first slide.
    pub audio: Option<String>,
    /// The timecode the item begins at, in milliseconds since 00:00:00:00:
    /// then a timecode is the clock, and no sound.
    pub timecode: Option<u32>,
    /// The slides in the order they come on. A slide can come more than
    /// once.
    pub marks: Vec<Mark>,
    /// Whether it starts by itself when the item's first slide comes on.
    pub auto: bool,
    /// How many slides the item had when this was recorded.
    pub slides: usize,
}

impl Timing {
    /// Moves every slide but the first by `ms`; they stay in order.
    pub fn shift(&mut self, ms: i32) {
        for mark in self.marks.iter_mut().skip(1) {
            mark.at_ms = mark.at_ms.saturating_add_signed(ms);
        }
    }

    /// When slide `slide` comes on for the first time.
    pub fn first(&self, slide: usize) -> Option<u32> {
        let mark = self.marks.iter().find(|m| m.slide == slide)?;
        Some(mark.at_ms)
    }

    /// Lets a slide come on at another time, and adds it if it had none.
    pub fn set(&mut self, slide: usize, at_ms: u32) {
        match self.marks.iter_mut().find(|m| m.slide == slide) {
            Some(mark) => mark.at_ms = at_ms,
            None => self.marks.push(Mark { at_ms, slide }),
        }
        self.marks.sort_by_key(|m| m.at_ms);
    }

    /// Lets mark `n` come at another time.
    pub fn set_mark(&mut self, n: usize, at_ms: u32) {
        if let Some(mark) = self.marks.get_mut(n) {
            mark.at_ms = at_ms;
        }
        self.marks.sort_by_key(|m| m.at_ms);
    }

    /// Lets the item begin at a timecode, or at none. With one there is at
    /// least the first slide to show.
    pub fn begin_at(&mut self, timecode: Option<u32>, slides: usize) {
        self.timecode = timecode;
        if timecode.is_some() && self.marks.is_empty() {
            self.marks.push(Mark { at_ms: 0, slide: 0 });
            self.slides = slides;
        }
    }

    /// Whether there is anything to follow.
    pub fn is_recorded(&self) -> bool {
        !self.marks.is_empty()
    }
}

/// What to do at a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    /// Nothing yet.
    Wait,
    /// Show this slide.
    Show(usize),
    /// The operator went to another slide: leave the slides alone.
    LetGo,
}

/// Follows the marks while the sound plays.
#[derive(Debug, Clone, Default)]
pub struct Follow {
    /// How many marks have come on.
    done: usize,
    /// Where the sound was last.
    last: u32,
}

impl Follow {
    /// How far back the sound has to go for it to be a jump.
    const JUMP: u32 = 400;

    /// Starts at `at_ms`. Returns the slide that belongs there.
    pub fn start(marks: &[Mark], at_ms: u32) -> (Follow, Option<usize>) {
        let done = due(marks, at_ms).max(1).min(marks.len());
        let slide = done.checked_sub(1).map(|i| marks[i].slide);
        (Follow { done, last: at_ms }, slide)
    }

    /// The sound is at `at_ms` and `shown` is on the screens.
    pub fn step(&mut self, marks: &[Mark], at_ms: u32, shown: usize) -> Do {
        let back = at_ms + Self::JUMP < self.last;
        if back {
            let (again, slide) = Follow::start(marks, at_ms);
            *self = again;
            return match slide {
                Some(slide) if slide != shown => Do::Show(slide),
                _ => Do::Wait,
            };
        }
        self.last = at_ms;
        let Some(on) = self.done.checked_sub(1).and_then(|i| marks.get(i)) else {
            return Do::Wait;
        };
        if on.slide != shown {
            match marks.get(self.done) {
                // Gone to the next one a little early.
                Some(next) if next.slide == shown => self.done += 1,
                _ => return Do::LetGo,
            }
        }
        let due = due(marks, at_ms);
        if due > self.done {
            self.done = due;
            let slide = marks[due - 1].slide;
            if slide != shown {
                return Do::Show(slide);
            }
        }
        Do::Wait
    }
}

/// The times in `lines` (milliseconds and words, in order) for the slides
/// that begin with `firsts`, a line for each slide. Slides without a line of
/// theirs get no time. `None` when most have none: then the lines are of
/// other words.
pub fn from_lines(firsts: &[String], lines: &[(u32, String)]) -> Option<Vec<Mark>> {
    let lines: Vec<(u32, String)> = lines.iter().map(|(at, l)| (*at, plain(l))).collect();
    let mut from = 0;
    let mut marks = Vec::new();
    let mut with_words = 0;
    for (slide, first) in firsts.iter().enumerate() {
        let first = plain(first);
        if first.is_empty() {
            continue;
        }
        with_words += 1;
        // A long line can be broken in two on the slide.
        let same =
            |line: &str| !line.is_empty() && (line.starts_with(&first) || first.starts_with(line));
        if let Some(n) = lines[from..].iter().position(|(_, l)| same(l)) {
            marks.push(Mark {
                at_ms: lines[from + n].0,
                slide,
            });
            from += n + 1;
        }
    }
    if marks.is_empty() || marks.len() * 2 < with_words {
        return None;
    }
    // The first slide is there from the start.
    if marks[0].slide == 0 {
        marks[0].at_ms = 0;
    } else {
        marks.insert(0, Mark { at_ms: 0, slide: 0 });
    }
    Some(marks)
}

/// Words without punctuation and capitals, to compare them.
fn plain(text: &str) -> String {
    let letters = |c: &char| c.is_alphanumeric() || c.is_whitespace();
    let kept: String = text.to_lowercase().chars().filter(letters).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A time as "1:02.3".
pub fn format_place(ms: u32) -> String {
    let tenths = (ms + 50) / 100;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// Reads "1:02.3", "62.3" or "62".
pub fn parse_place(text: &str) -> Option<u32> {
    let text = text.trim().replace(',', ".");
    let (minutes, seconds) = match text.split_once(':') {
        Some((m, s)) => (m.trim().parse::<u32>().ok()?, s.trim().to_string()),
        None => (0, text),
    };
    let seconds: f64 = seconds.parse().ok()?;
    if !(0.0..36_000.0).contains(&seconds) || minutes > 600 {
        return None;
    }
    Some(minutes * 60_000 + (seconds * 1000.0).round() as u32)
}

/// How many marks are at or before `at_ms`.
fn due(marks: &[Mark], at_ms: u32) -> usize {
    marks.iter().take_while(|m| m.at_ms <= at_ms).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks() -> Vec<Mark> {
        [(0, 0), (5000, 1), (9000, 2), (12_000, 1)]
            .map(|(at_ms, slide)| Mark { at_ms, slide })
            .to_vec()
    }

    #[test]
    fn slides_come_on_at_their_times() {
        let marks = marks();
        let (mut follow, first) = Follow::start(&marks, 0);
        assert_eq!(first, Some(0));
        assert_eq!(follow.step(&marks, 4990, 0), Do::Wait);
        assert_eq!(follow.step(&marks, 5010, 0), Do::Show(1));
        assert_eq!(follow.step(&marks, 5030, 1), Do::Wait);
        // Forward past one of them, and back again.
        assert_eq!(follow.step(&marks, 12_500, 1), Do::Wait);
        assert_eq!(follow.step(&marks, 9500, 1), Do::Show(2));
        assert_eq!(follow.step(&marks, 100, 2), Do::Show(0));
    }

    #[test]
    fn the_next_slide_can_come_early() {
        let marks = marks();
        let (mut follow, _) = Follow::start(&marks, 0);
        assert_eq!(follow.step(&marks, 4000, 1), Do::Wait);
        assert_eq!(follow.step(&marks, 5100, 1), Do::Wait);
        assert_eq!(follow.step(&marks, 9000, 1), Do::Show(2));
    }

    #[test]
    fn another_slide_lets_go() {
        let marks = marks();
        let (mut follow, _) = Follow::start(&marks, 0);
        assert_eq!(follow.step(&marks, 4000, 2), Do::LetGo);
        let (_, slide) = Follow::start(&marks, 9100);
        assert_eq!(slide, Some(2));
        assert_eq!(Follow::start(&[], 10).1, None);
    }

    #[test]
    fn times_can_be_changed() {
        let mut timing = Timing {
            marks: marks(),
            ..Timing::default()
        };
        timing.shift(-6000);
        assert_eq!(timing.marks[0].at_ms, 0);
        assert_eq!(timing.marks[1].at_ms, 0);
        assert_eq!(timing.marks[3].at_ms, 6000);
        timing.set(3, 4000);
        assert_eq!(timing.first(3), Some(4000));
        assert_eq!(timing.marks[3].slide, 3);
        assert_eq!(timing.first(7), None);
    }

    #[test]
    fn slides_find_their_lines() {
        let lines = [
            (900, "One fine day"),
            (4000, "Second line"),
            (8000, "The chorus, here!"),
            (12_000, "Then two"),
            (16_000, "The chorus, here!"),
        ]
        .map(|(at, l)| (at, l.to_string()));
        let firsts = [
            "One fine",
            "The Chorus here",
            "",
            "Then two",
            "The chorus here",
        ];
        let marks = from_lines(&firsts.map(String::from), &lines).unwrap();
        let got: Vec<_> = marks.iter().map(|m| (m.at_ms, m.slide)).collect();
        assert_eq!(got, [(0, 0), (8000, 1), (12_000, 3), (16_000, 4)]);
        let others = ["Something", "Else", "The chorus here"].map(String::from);
        assert_eq!(from_lines(&others, &lines), None);
    }

    #[test]
    fn times_are_written_and_read() {
        assert_eq!(format_place(62_340), "1:02.3");
        assert_eq!(format_place(59_960), "1:00.0");
        assert_eq!(parse_place("1:02.3"), Some(62_300));
        assert_eq!(parse_place(" 7,5 "), Some(7500));
        assert_eq!(parse_place("soon"), None);
        assert_eq!(parse_place("-3"), None);
    }
}
