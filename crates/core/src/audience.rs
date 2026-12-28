//! What the people in the room send from their phones, and how it looks on
//! the screens: their questions, and polls with their results. Each look is
//! made of the same boxes as a slide.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    Color, Element, ElementKind, HAlign, Picture, PictureFit, Rect, Shape, ShapeKind, Slide,
    VAlign, qr_address,
};

/// In a step, in place of a poll's id: close the voting.
pub const CLOSE_VOTING: u32 = u32::MAX;

/// The most answers a poll can have.
pub const MOST_OPTIONS: usize = 8;

/// A question with answers to pick from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Poll {
    /// A stable id.
    pub id: u32,
    /// What is asked.
    pub question: String,
    /// The answers.
    pub options: Vec<String>,
    /// Whether someone can pick more than one.
    pub several: bool,
    /// Whether the screens keep the results back until the voting is closed.
    pub results_after: bool,
    /// Left out of Present.
    pub hidden: bool,
}

impl Poll {
    /// The answers that say something, with their places.
    pub fn answers(&self) -> impl Iterator<Item = (usize, &str)> {
        self.options
            .iter()
            .enumerate()
            .map(|(at, option)| (at, option.trim()))
            .filter(|(_, option)| !option.is_empty())
    }

    /// Whether it can be voted on.
    pub fn is_ready(&self) -> bool {
        !self.question.trim().is_empty() && self.answers().count() > 1
    }

    /// The picks as far as this poll takes them: answers it has, each once,
    /// and only one unless it takes several.
    pub fn taken(&self, picks: &[usize]) -> Vec<usize> {
        let mut taken: Vec<usize> = Vec::new();
        for (at, _) in self.answers() {
            if picks.contains(&at) && (self.several || taken.is_empty()) {
                taken.push(at);
            }
        }
        taken
    }
}

/// The votes on one poll, by whose phone they came from.
pub type Votes = BTreeMap<String, Vec<usize>>;

/// How the votes on a poll stand.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tally {
    /// How many picked each answer.
    pub counts: Vec<usize>,
    /// How many people voted.
    pub voters: usize,
}

impl Tally {
    /// Counts the votes.
    pub fn of(poll: &Poll, votes: Option<&Votes>) -> Tally {
        let mut tally = Tally {
            counts: vec![0; poll.options.len()],
            voters: 0,
        };
        for picks in votes.into_iter().flat_map(BTreeMap::values) {
            let taken = poll.taken(picks);
            tally.voters += usize::from(!taken.is_empty());
            for at in taken {
                tally.counts[at] += 1;
            }
        }
        tally
    }

    /// How large a share of the people picked this answer, from 0 to 1.
    pub fn share(&self, at: usize) -> f32 {
        let count = self.counts.get(at).copied().unwrap_or_default();
        if self.voters == 0 {
            0.0
        } else {
            count as f32 / self.voters as f32
        }
    }
}

/// What someone sent. Only words are left of it: no line ends, nothing that
/// can't be seen, and no variable of the operator's.
pub fn cleaned(text: &str, most: usize) -> String {
    let seen = |c: char| !c.is_control() && !('\u{202a}'..='\u{202e}').contains(&c);
    let spaced: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| seen(*c))
        .map(|c| match c {
            '{' => '(',
            '}' => ')',
            c => c,
        })
        .collect();
    let words = spaced.split(' ').filter(|w| !w.is_empty());
    let joined = words.collect::<Vec<_>>().join(" ");
    joined
        .chars()
        .take(most)
        .collect::<String>()
        .trim_end()
        .into()
}

/// How a poll or a question looks.
#[derive(Debug, Clone, PartialEq)]
pub struct AudienceLook {
    /// Behind everything.
    pub background: Color,
    /// The words.
    pub words: Color,
    /// The bars, and who asked.
    pub accent: Color,
}

impl Default for AudienceLook {
    fn default() -> Self {
        AudienceLook {
            background: Color {
                r: 7,
                g: 22,
                b: 41,
                a: 245,
            },
            words: Color::WHITE,
            accent: Color::rgb(245, 166, 35),
        }
    }
}

impl AudienceLook {
    fn panel(&self, bounds: Rect) -> Element {
        block(bounds, self.background, 0.0)
    }

    fn quiet(&self) -> Color {
        Color {
            a: 190,
            ..self.words
        }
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

fn block(bounds: Rect, color: Color, corner_radius: f32) -> Element {
    Element::new(
        ElementKind::Shape(Shape {
            corner_radius,
            ..Shape::filled(ShapeKind::RoundedRectangle, color)
        }),
        bounds,
    )
}

fn words(text: &str, bounds: Rect, size: f32, color: Color, align: HAlign) -> Element {
    let mut element = Element::text(text, bounds);
    if let Some(text) = element.text_box_mut() {
        text.style.size = size;
        text.style.color = color;
        text.style.align = align;
        text.style.padding = 0.0;
        text.style.line_spacing = 1.15;
    }
    element
}

/// Where people go, as it is said on the screens: the code to scan, and the
/// address to type, without its start.
fn join(slide: &mut Vec<Element>, address: &str, at: Rect, says: &str, look: &AudienceLook) {
    // Slides are 16 to 9, so this is a square.
    let side = at.width * 16.0 / 9.0;
    let mut code = Picture::new(qr_address(address));
    code.fit = PictureFit::Fit;
    code.corner_radius = 0.01;
    slide.push(Element::new(
        ElementKind::Picture(code),
        rect(at.x, at.y, at.width, side),
    ));
    let typed = address.trim_start_matches("http://").trim_end_matches('/');
    let under = at.y + side + 0.02;
    slide.push(words(
        says,
        rect(at.x - 0.03, under, at.width + 0.06, 0.06),
        0.042,
        look.words,
        HAlign::Center,
    ));
    slide.push(words(
        typed,
        rect(at.x - 0.03, under + 0.06, at.width + 0.06, 0.05),
        0.032,
        look.quiet(),
        HAlign::Center,
    ));
}

fn slide_of(elements: Vec<Element>) -> Slide {
    let mut slide = Slide::text(1, "");
    slide.elements = elements;
    slide
}

/// What a poll's slide says besides the poll, in the operator's language.
#[derive(Debug, Clone, Default)]
pub struct PollWords {
    /// Beside the code: "Scan to vote".
    pub scan: String,
    /// "23 votes".
    pub votes: String,
}

/// A poll over the whole screen: the question, the answers, how they stand
/// if `results`, and the way to it if `address`.
pub fn poll_slide(
    poll: &Poll,
    tally: &Tally,
    results: bool,
    address: Option<&str>,
    said: &PollWords,
    look: &AudienceLook,
) -> Slide {
    let mut out = vec![look.panel(Rect::FULL)];
    let width = if address.is_some() { 0.6 } else { 0.88 };
    let mut question = words(
        poll.question.trim(),
        rect(0.06, 0.07, width, 0.2),
        0.075,
        look.words,
        HAlign::Left,
    );
    if let Some(text) = question.text_box_mut() {
        text.style.valign = VAlign::Middle;
    }
    out.push(question);
    let answers: Vec<_> = poll.answers().collect();
    let row = (0.58 / answers.len().max(1) as f32).min(0.15);
    let best = tally.counts.iter().max().copied().unwrap_or_default();
    for (n, (at, answer)) in answers.into_iter().enumerate() {
        let y = 0.32 + n as f32 * row;
        let size = (row * 0.4).min(0.05);
        if !results {
            let color = Color {
                a: 26,
                ..look.words
            };
            out.push(block(rect(0.06, y, width, row * 0.8), color, 0.015));
            out.push(words(
                answer,
                rect(0.08, y, width - 0.04, row * 0.8),
                size,
                look.words,
                HAlign::Left,
            ));
            continue;
        }
        let share = tally.share(at);
        let ahead = tally.counts[at] == best && best > 0;
        let shade = if ahead { look.words } else { look.quiet() };
        out.push(words(
            answer,
            rect(0.06, y, width - 0.1, row * 0.52),
            size,
            shade,
            HAlign::Left,
        ));
        out.push(words(
            &format!("{}%", (share * 100.0).round()),
            rect(0.06 + width - 0.1, y, 0.1, row * 0.52),
            size,
            shade,
            HAlign::Right,
        ));
        let bar = row * 0.2;
        let track = Color {
            a: 34,
            ..look.words
        };
        out.push(block(rect(0.06, y + row * 0.56, width, bar), track, 0.01));
        if share > 0.0 {
            let color = Color {
                a: if ahead { 255 } else { 150 },
                ..look.accent
            };
            let long = (width * share).max(0.012);
            out.push(block(rect(0.06, y + row * 0.56, long, bar), color, 0.01));
        }
    }
    out.push(words(
        &said.votes,
        rect(0.06, 0.915, width, 0.045),
        0.032,
        look.quiet(),
        HAlign::Left,
    ));
    if let Some(address) = address {
        join(
            &mut out,
            address,
            rect(0.735, 0.28, 0.19, 0.0),
            &said.scan,
            look,
        );
    }
    slide_of(out)
}

/// A question someone asked, on a band across the lower part.
pub fn question_slide(question: &str, by: &str, look: &AudienceLook) -> Slide {
    let mut out = vec![look.panel(rect(0.0, 0.62, 1.0, 0.32))];
    let room = if by.is_empty() { 0.26 } else { 0.2 };
    out.push(words(
        question,
        rect(0.06, 0.65, 0.88, room),
        0.065,
        look.words,
        HAlign::Center,
    ));
    if !by.is_empty() {
        out.push(words(
            by,
            rect(0.06, 0.865, 0.88, 0.05),
            0.036,
            look.accent,
            HAlign::Center,
        ));
    }
    slide_of(out)
}

/// How to send something: a large code and the address.
pub fn join_slide(title: &str, address: &str, says: &str, look: &AudienceLook) -> Slide {
    let mut out = vec![look.panel(Rect::FULL)];
    out.push(words(
        title,
        rect(0.06, 0.06, 0.88, 0.14),
        0.085,
        look.words,
        HAlign::Center,
    ));
    join(&mut out, address, rect(0.36, 0.23, 0.28, 0.0), says, look);
    slide_of(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poll(several: bool) -> Poll {
        Poll {
            id: 1,
            question: "Coffee or tea?".into(),
            options: vec!["Coffee".into(), " ".into(), "Tea".into(), "Water".into()],
            several,
            ..Poll::default()
        }
    }

    fn votes(list: &[&[usize]]) -> Votes {
        let numbered = list.iter().enumerate();
        numbered
            .map(|(n, picks)| (n.to_string(), picks.to_vec()))
            .collect()
    }

    #[test]
    fn votes_count_only_answers_there_are() {
        let cast = votes(&[&[0], &[0, 2], &[1], &[9], &[3, 3]]);
        let one = Tally::of(&poll(false), Some(&cast));
        assert_eq!((one.counts, one.voters), (vec![2, 0, 0, 1], 3));
        let many = Tally::of(&poll(true), Some(&cast));
        assert_eq!(many.counts, [2, 0, 1, 1]);
        assert!((many.share(0) - 2.0 / 3.0).abs() < 0.001);
        assert_eq!(Tally::of(&poll(true), None).share(0), 0.0);
    }

    #[test]
    fn results_show_as_bars_only_when_they_may() {
        let poll = poll(false);
        let tally = Tally::of(&poll, Some(&votes(&[&[0], &[0], &[2]])));
        let look = AudienceLook::default();
        let said = PollWords::default();
        let texts = |slide: &Slide| -> Vec<String> {
            let words = slide.elements.iter().filter_map(Element::words);
            words.map(|w| w.to_string()).collect()
        };
        let open = texts(&poll_slide(&poll, &tally, true, None, &said, &look));
        assert!(open.contains(&"67%".to_string()) && open.contains(&"Tea".to_string()));
        let kept = poll_slide(
            &poll,
            &tally,
            false,
            Some("http://192.0.2.7:7383"),
            &said,
            &look,
        );
        let words = texts(&kept);
        assert!(!words.iter().any(|w| w.contains('%')));
        assert!(words.contains(&"192.0.2.7:7383".to_string()));
        for element in &kept.elements {
            let b = element.bounds;
            assert!(b.x >= 0.0 && b.x + b.width <= 1.001 && b.y + b.height <= 1.001);
        }
    }

    #[test]
    fn what_people_send_is_only_words() {
        assert_eq!(
            cleaned("  Why\n\n is \u{7}{time}?  ", 100),
            "Why is (time)?"
        );
        assert_eq!(cleaned("abcdef ghi", 7), "abcdef");
        assert_eq!(cleaned("\u{202e}abc", 9), "abc");
    }
}
