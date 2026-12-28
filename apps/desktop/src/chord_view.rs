//! Words with their chords above them, for the band: how a box of a layout
//! draws them.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use gpui::{
    App, Bounds, Div, FontStyle, FontWeight, Pixels, ShapedLine, Size, TextAlign, TextRun, Window,
    div, point, prelude::*, px,
};
use lucerna_core::{BoxContent, Color, HAlign, LiveSnapshot, TextStyle, VAlign, chords::Sung};

use crate::{slide::hsla, theme::output as theme};

/// The color of chords until the operator picks one.
pub(crate) const GOLD: Color = Color::rgb(245, 166, 35);

/// The color of the chords, as red, green and blue.
static COLOR: AtomicU32 = AtomicU32::new(0xF5_A6_23);

/// Whether chords are used at all.
static ON: AtomicBool = AtomicBool::new(false);

/// Turns chords on or off everywhere.
pub(crate) fn turn(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// The name of what is live and its slide, with a song's key for the band.
pub(crate) fn item_name(snapshot: &LiveSnapshot) -> String {
    let name = BoxContent::ItemName.text(snapshot).unwrap_or_default();
    let key = lucerna_core::layout::key_line(snapshot);
    match key.filter(|_| ON.load(Ordering::Relaxed) && !name.is_empty()) {
        Some(key) => format!("{name} \u{00b7} {key}"),
        None => name,
    }
}

/// Changes the color of the chords everywhere.
pub(crate) fn set_color(color: Color) {
    let [r, g, b] = [color.r, color.g, color.b].map(u32::from);
    COLOR.store(r << 16 | g << 8 | b, Ordering::Relaxed);
}

/// That color as a code for browsers, while there are chords.
pub(crate) fn color_code() -> Option<String> {
    ON.load(Ordering::Relaxed).then(|| color().to_hex())
}

fn color() -> Color {
    let [_, r, g, b] = COLOR.load(Ordering::Relaxed).to_be_bytes();
    Color::rgb(r, g, b)
}

/// How large chords are beside the words.
const CHORD_SIZE: f32 = 0.72;
/// The least a line shrinks to.
const SMALLEST: f32 = 0.2;

/// Lines of words with chords in a box of this size, in the look of its
/// words. They shrink until they fit.
pub(crate) fn draw(
    lines: Vec<Vec<Sung>>,
    style: &TextStyle,
    area: Size<Pixels>,
    slide_h: f32,
) -> Div {
    let style = style.clone();
    div().w(area.width).h(area.height).child(
        gpui::canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| paint(&lines, &style, bounds, slide_h, window, cx),
        )
        .size_full(),
    )
}

/// Words that stay together, with a chord over their first letter or none.
struct Piece {
    x: f32,
    words: Option<ShapedLine>,
    chord: Option<ShapedLine>,
}

struct Row {
    width: f32,
    pieces: Vec<Piece>,
    chords: bool,
}

/// A line cut where it may go on in a new row. Each group is a word, in
/// several pieces when chords change inside it.
fn groups(line: &[Sung]) -> Vec<Vec<Sung>> {
    let mut groups: Vec<Vec<Sung>> = Vec::new();
    let mut open = false;
    for sung in line {
        let mut words: Vec<&str> = sung.words.split_inclusive(' ').collect();
        if words.is_empty() {
            words.push("");
        }
        for (n, word) in words.into_iter().enumerate() {
            let chord = if n == 0 {
                sung.chord.clone()
            } else {
                String::new()
            };
            // Chords after one another without words can go apart.
            let next = Sung {
                chord,
                words: word.to_string(),
            };
            match groups.last_mut() {
                Some(group) if open => group.push(next),
                _ => groups.push(vec![next]),
            }
            open = !word.is_empty() && !word.ends_with(' ');
        }
    }
    groups
}

struct Look<'a> {
    style: &'a TextStyle,
    size: f32,
    chord: Color,
}

impl Look<'_> {
    fn shape(&self, text: &str, chord: bool, window: &mut Window) -> Option<ShapedLine> {
        if text.is_empty() {
            return None;
        }
        let family = self.style.font.clone();
        let mut font = gpui::font(family.unwrap_or_else(|| theme::FONT.to_string()));
        font.weight = if self.style.bold || chord {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        };
        if self.style.italic && !chord {
            font.style = FontStyle::Italic;
        }
        let run = TextRun {
            len: text.len(),
            font,
            color: hsla(if chord { self.chord } else { self.style.color }),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let size = if chord {
            self.size * CHORD_SIZE
        } else {
            self.size
        };
        let system = window.text_system();
        Some(system.shape_line(text.to_string().into(), px(size.max(1.0)), &[run], None))
    }

    fn rows(&self, line: &[Sung], width: f32, window: &mut Window) -> Vec<Row> {
        let gap = self.size * 0.3;
        let wide = |l: &Option<ShapedLine>| l.as_ref().map_or(0.0, |l| f32::from(l.width));
        let new = || Row {
            width: 0.0,
            pieces: Vec::new(),
            chords: false,
        };
        let mut rows = vec![new()];
        // Where the words and the last chord of the row end.
        let (mut words_end, mut chord_end) = (0.0_f32, 0.0_f32);
        for group in groups(line) {
            let shaped: Vec<_> = group
                .iter()
                .map(|s| {
                    // A space at the end of a row must not make it wrap.
                    let bare = wide(&self.shape(s.words.trim_end(), false, window));
                    let words = self.shape(&s.words, false, window);
                    (words, self.shape(&s.chord, true, window), bare)
                })
                .collect();
            loop {
                let (mut x, mut chord_x, mut far) = (words_end, chord_end, 0.0_f32);
                let mut places = Vec::new();
                for (words, chord, bare) in &shaped {
                    if chord.is_some() && chord_x > 0.0 {
                        x = x.max(chord_x + gap);
                    }
                    places.push(x);
                    if chord.is_some() {
                        chord_x = x + wide(chord);
                        far = far.max(chord_x);
                    }
                    far = far.max(x + bare);
                    x += wide(words);
                }
                let row = rows.last_mut().expect("there is always one");
                if far > width && !row.pieces.is_empty() {
                    rows.push(new());
                    (words_end, chord_end) = (0.0, 0.0);
                    continue;
                }
                row.width = row.width.max(far);
                for ((words, chord, _), x) in shaped.into_iter().zip(places) {
                    row.chords |= chord.is_some();
                    row.pieces.push(Piece { x, words, chord });
                }
                (words_end, chord_end) = (x, chord_x);
                break;
            }
        }
        rows
    }

    fn chord_height(&self) -> f32 {
        self.size * CHORD_SIZE * 1.15
    }

    fn height(&self, row: &Row) -> f32 {
        let words = self.size * self.style.line_spacing;
        let only_chords = row.chords && row.pieces.iter().all(|p| p.words.is_none());
        match (row.chords, only_chords) {
            (true, true) => self.chord_height() * 1.3,
            (true, false) => self.chord_height() + words,
            _ => words,
        }
    }
}

fn paint(
    lines: &[Vec<Sung>],
    style: &TextStyle,
    bounds: Bounds<Pixels>,
    slide_h: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let pad = slide_h * style.padding;
    let width = (f32::from(bounds.size.width) - pad * 2.0).max(1.0);
    let room = (f32::from(bounds.size.height) - pad * 2.0).max(1.0);
    let mut scale = 1.0_f32;
    let (look, rows, used) = loop {
        let look = Look {
            style,
            size: (style.size * slide_h * scale).max(1.0),
            chord: color(),
        };
        let rows: Vec<Row> = lines
            .iter()
            .flat_map(|line| look.rows(line, width, window))
            .collect();
        let used: f32 = rows.iter().map(|r| look.height(r)).sum();
        let widest = rows.iter().map(|r| r.width).fold(0.0, f32::max);
        if used <= room && widest <= width || scale <= SMALLEST {
            break (look, rows, used);
        }
        scale = (scale * 0.94).max(SMALLEST);
    };
    let spare = (room - used).max(0.0);
    let mut y = f32::from(bounds.origin.y)
        + pad
        + match style.valign {
            VAlign::Top => 0.0,
            VAlign::Middle => spare / 2.0,
            VAlign::Bottom => spare,
        };
    for row in &rows {
        let spare = width - row.width;
        let left = f32::from(bounds.origin.x)
            + pad
            + match style.align {
                HAlign::Left => 0.0,
                HAlign::Center => spare / 2.0,
                HAlign::Right => spare,
            };
        let above = if row.chords { look.chord_height() } else { 0.0 };
        let mut put = |line: &Option<ShapedLine>, x: f32, y: f32, high: f32| {
            if let Some(line) = line {
                let at = point(px(left + x), px(y));
                let _ = line.paint(at, px(high), TextAlign::Left, None, window, cx);
            }
        };
        for piece in &row.pieces {
            put(&piece.chord, piece.x, y, above);
            put(
                &piece.words,
                piece.x,
                y + above,
                look.size * style.line_spacing,
            );
        }
        y += look.height(row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_with_a_chord_inside_stays_together() {
        let sung = |chord: &str, words: &str| Sung {
            chord: chord.into(),
            words: words.into(),
        };
        let line = [
            sung("G", "Morning "),
            sung("D", "li"),
            sung("Em", "ght and "),
            sung("C", ""),
            sung("G", ""),
        ];
        let all = groups(&line);
        assert_eq!(all.len(), 5);
        assert_eq!(all[1], [sung("D", "li"), sung("Em", "ght ")]);
        assert_eq!(all[2], [sung("", "and ")]);
        assert_eq!(all[4], [sung("G", "")]);
    }
}
