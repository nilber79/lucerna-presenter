//! What slide elements look like: text boxes with formatted words,
//! pictures and shapes, and slide fills. Sizes are shares of the slide's
//! height so a design looks the same at any output resolution.

use crate::model::Rect;

/// An sRGB color with alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    /// Red, 0 to 255.
    pub r: u8,
    /// Green, 0 to 255.
    pub g: u8,
    /// Blue, 0 to 255.
    pub b: u8,
    /// Opacity, 0 (clear) to 255 (solid).
    pub a: u8,
}

impl Color {
    /// Solid white.
    pub const WHITE: Color = Color::rgb(255, 255, 255);
    /// Solid black.
    pub const BLACK: Color = Color::rgb(0, 0, 0);

    /// A solid color.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Color { r, g, b, a: 255 }
    }

    /// `#rrggbb`, or `#rrggbbaa` when not solid.
    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }

    /// Reads `#rgb`, `#rrggbb` or `#rrggbbaa` (the `#` may be left out).
    pub fn from_hex(text: &str) -> Option<Self> {
        let hex = text.trim().trim_start_matches('#');
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        match hex.len() {
            3 => {
                let digit = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok().map(|d| d * 17);
                Some(Color::rgb(digit(0)?, digit(1)?, digit(2)?))
            }
            6 => Some(Color::rgb(byte(0)?, byte(2)?, byte(4)?)),
            8 => Some(Color {
                r: byte(0)?,
                g: byte(2)?,
                b: byte(4)?,
                a: byte(6)?,
            }),
            _ => None,
        }
    }
}

/// Left to right placement of lines in a text box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HAlign {
    /// Lines start at the left edge.
    Left,
    /// Lines are centered.
    #[default]
    Center,
    /// Lines end at the right edge.
    Right,
}

/// Top to bottom placement of the text in its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VAlign {
    /// At the top.
    Top,
    /// In the middle.
    #[default]
    Middle,
    /// At the bottom.
    Bottom,
}

/// How the lines of a text box are marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListKind {
    /// Plain lines.
    #[default]
    None,
    /// A bullet before each line.
    Bullets,
    /// 1., 2., 3. before each line.
    Numbers,
}

/// Ends a row without ending the line: in a list, what follows gets no
/// bullet or number of its own.
pub const SOFT_BREAK: char = '\u{2028}';

/// The size words have when nothing else says: 7.5 % of the slide's height.
pub const DEFAULT_TEXT_SIZE: f32 = 0.075;

/// The shadow words have until another color is chosen.
pub const SHADOW: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 170,
};

/// How far a shadow lies from its words until that is changed.
pub const SHADOW_DISTANCE: f32 = 0.06;

/// How a whole text box looks. Parts of the words can differ through
/// [`RunFormat`].
#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    /// Font family; `None` is the app's own font.
    pub font: Option<String>,
    /// Height of the words as a share of the slide's height.
    pub size: f32,
    /// Color of the words.
    pub color: Color,
    /// Heavy words.
    pub bold: bool,
    /// Slanted words.
    pub italic: bool,
    /// Underlined words.
    pub underline: bool,
    /// Left to right placement.
    pub align: HAlign,
    /// Top to bottom placement.
    pub valign: VAlign,
    /// Line height as a multiple of the words' size.
    pub line_spacing: f32,
    /// Bullets or numbers before each line. Tabs at a line's start put it
    /// that many levels under the lines before it.
    pub list: ListKind,
    /// Where tabs go, as shares of the width words have in the box. Empty
    /// lines the columns up by what is in them.
    pub tabs: Vec<f32>,
    /// A shadow under the words, so they read over pictures.
    pub shadow: Option<Color>,
    /// How far it lies from them, as a share of the words' size.
    pub shadow_distance: f32,
    /// Make the words smaller when they don't fit the box.
    pub shrink_to_fit: bool,
    /// Words that move on their own.
    pub scroll: Option<Scroll>,
    /// A line around every letter.
    pub outline: Option<Color>,
    /// How thick that line is, as a share of the words' size.
    pub outline_width: f32,
    /// What is behind the words.
    pub fill: Option<Color>,
    /// The line around the box.
    pub border: Option<Color>,
    /// How thick that line is, as a share of the slide's height.
    pub border_width: f32,
    /// How round the box's corners are, as a share of the slide's height.
    pub corner_radius: f32,
    /// Room between the box's edges and its words, as a share of the
    /// slide's height.
    pub padding: f32,
}

impl TextStyle {
    /// Takes the background and border away.
    pub fn remove_panel(&mut self) {
        self.fill = None;
        self.border = None;
    }

    /// The box behind the words as a shape, if it has any.
    pub fn panel(&self) -> Option<Shape> {
        (self.fill.is_some() || self.border.is_some()).then_some(Shape {
            kind: ShapeKind::RoundedRectangle,
            fill: self.fill,
            border: self.border,
            border_width: self.border_width,
            corner_radius: self.corner_radius,
            opacity: 1.0,
        })
    }
}

/// Words that run through their box over and over.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scroll {
    /// Up the box, as credits do, rather than to the left in one line.
    pub up: bool,
    /// How far they move in a second, as a share of the slide's height.
    pub speed: f32,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            font: None,
            size: DEFAULT_TEXT_SIZE,
            color: Color::WHITE,
            bold: true,
            italic: false,
            underline: false,
            align: HAlign::Center,
            valign: VAlign::Middle,
            line_spacing: 1.25,
            list: ListKind::None,
            tabs: Vec::new(),
            shadow: None,
            shadow_distance: SHADOW_DISTANCE,
            shrink_to_fit: true,
            scroll: None,
            outline: None,
            outline_width: 0.05,
            fill: None,
            border: None,
            border_width: 0.004,
            corner_radius: 0.0,
            padding: 0.02,
        }
    }
}

/// How part of a text box differs from the box's [`TextStyle`]. `None`
/// means "as the box".
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunFormat {
    /// Font family.
    pub font: Option<String>,
    /// Size, as a share of the slide's height. A line takes the size of
    /// its largest words.
    pub size: Option<f32>,
    /// Color.
    pub color: Option<Color>,
    /// Heavy.
    pub bold: Option<bool>,
    /// Slanted.
    pub italic: Option<bool>,
    /// Underlined.
    pub underline: Option<bool>,
}

impl RunFormat {
    /// Forgets what is the same as the box, so it follows the box again.
    pub fn follow(&mut self, style: &TextStyle) {
        if self.font == style.font {
            self.font = None;
        }
        if self.size == Some(style.size) {
            self.size = None;
        }
        if self.color == Some(style.color) {
            self.color = None;
        }
        if self.bold == Some(style.bold) {
            self.bold = None;
        }
        if self.italic == Some(style.italic) {
            self.italic = None;
        }
        if self.underline == Some(style.underline) {
            self.underline = None;
        }
    }
}

/// How the address of a QR code starts. It stands where a picture's file
/// does; the rest is what the code opens.
const QR: &str = "qr://";

/// The address of the QR code that opens `text`, for [`Picture::path`]. A
/// web address typed without its start ("example.com/give") gets it, since
/// phones only open whole ones.
pub fn qr_address(text: &str) -> String {
    let host = text.split('/').next().unwrap_or_default();
    let ending = host.rsplit('.').next().unwrap_or_default();
    let web = host.contains('.')
        && ending.len() >= 2
        && ending.chars().all(|c| c.is_ascii_alphabetic())
        && !text.contains([' ', ':', '@']);
    let start = if web { "https://" } else { "" };
    format!("{QR}{start}{text}")
}

/// What the QR code at `path` opens, if it is one.
pub fn qr_text(path: &str) -> Option<&str> {
    path.strip_prefix(QR)
}

/// Some words that share one format.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// The words; `\n` ends a line.
    pub text: String,
    /// How they differ from the box.
    pub format: RunFormat,
}

impl Run {
    /// Words with the box's format.
    pub fn plain(text: impl Into<String>) -> Self {
        Run {
            text: text.into(),
            format: RunFormat::default(),
        }
    }
}

/// A text box's words and look.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextBox {
    /// The words, in pieces that share a format. Never two neighbours with
    /// the same format, and no empty pieces, once [`TextBox::tidy`] ran.
    pub runs: Vec<Run>,
    /// The look of the whole box.
    pub style: TextStyle,
}

impl TextBox {
    /// Plain words in the default look.
    pub fn plain(text: impl Into<String>) -> Self {
        let mut out = TextBox {
            runs: vec![Run::plain(text)],
            style: TextStyle::default(),
        };
        out.tidy();
        out
    }

    /// All the words, without formats.
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }

    /// Replaces bytes `start..end` of [`TextBox::text`] with `with`. The new
    /// words take the format of the words just before them (or just after,
    /// at the start). Out of range values are clamped.
    pub fn replace_range(&mut self, start: usize, end: usize, with: &str) {
        let total = self.text().len();
        let end = end.min(total);
        let start = start.min(end);
        let format = self.format_at(start);
        let mut out: Vec<Run> = Vec::new();
        let mut at = 0;
        let mut inserted = false;
        for run in std::mem::take(&mut self.runs) {
            let (run_start, run_end) = (at, at + run.text.len());
            at = run_end;
            // The part of this run before the replaced range.
            if run_start < start {
                let keep = start.min(run_end) - run_start;
                out.push(Run {
                    text: run.text[..keep].to_string(),
                    format: run.format.clone(),
                });
            }
            if !inserted && run_end >= start {
                out.push(Run {
                    text: with.to_string(),
                    format: format.clone(),
                });
                inserted = true;
            }
            // The part after it.
            if run_end > end {
                let from = end.max(run_start) - run_start;
                out.push(Run {
                    text: run.text[from..].to_string(),
                    format: run.format,
                });
            }
        }
        if !inserted {
            out.push(Run {
                text: with.to_string(),
                format,
            });
        }
        self.runs = out;
        self.tidy();
    }

    /// Changes the words to `text`, keeping the formats of the parts that
    /// stay the same at the start and the end.
    pub fn set_text(&mut self, text: &str) {
        let old = self.text();
        if old == text {
            return;
        }
        // The same number of lines: each changes by itself, so the formats
        // between two changes stay.
        if old.matches('\n').count() == text.matches('\n').count() && old.contains('\n') {
            let mut end = old.len();
            for (was, now) in old.split('\n').rev().zip(text.split('\n').rev()) {
                let start = end - was.len();
                let prefix = common_prefix(was, now);
                let suffix = common_suffix(&was[prefix..], &now[prefix..]);
                if was != now {
                    let with = &now[prefix..now.len() - suffix];
                    self.replace_range(start + prefix, end - suffix, with);
                }
                end = start.saturating_sub(1);
            }
            return;
        }
        let prefix = common_prefix(&old, text);
        let suffix = common_suffix(&old[prefix..], &text[prefix..]);
        self.replace_range(
            prefix,
            old.len() - suffix,
            &text[prefix..text.len() - suffix],
        );
    }

    /// The format of the words at byte `at` (the words before it, if any).
    pub fn format_at(&self, at: usize) -> RunFormat {
        let mut pos = 0;
        for run in &self.runs {
            let end = pos + run.text.len();
            if at == 0 || (at > pos && at <= end) {
                return run.format.clone();
            }
            pos = end;
        }
        self.runs
            .last()
            .map(|r| r.format.clone())
            .unwrap_or_default()
    }

    /// Applies `change` to the format of bytes `start..end`.
    pub fn format_range(&mut self, start: usize, end: usize, change: impl Fn(&mut RunFormat)) {
        let mut out = Vec::new();
        let mut at = 0;
        for run in std::mem::take(&mut self.runs) {
            let (run_start, run_end) = (at, at + run.text.len());
            at = run_end;
            let a = start.clamp(run_start, run_end) - run_start;
            let b = end.clamp(run_start, run_end) - run_start;
            if a >= b {
                out.push(run);
                continue;
            }
            if a > 0 {
                out.push(Run {
                    text: run.text[..a].to_string(),
                    format: run.format.clone(),
                });
            }
            let mut format = run.format.clone();
            change(&mut format);
            out.push(Run {
                text: run.text[a..b].to_string(),
                format,
            });
            if b < run.text.len() {
                out.push(Run {
                    text: run.text[b..].to_string(),
                    format: run.format,
                });
            }
        }
        self.runs = out;
        self.tidy();
    }

    /// Drops empty pieces and joins neighbours with the same format. Keeps
    /// one empty piece when there are no words, so the box keeps a format.
    pub fn tidy(&mut self) {
        let mut out: Vec<Run> = Vec::new();
        for run in std::mem::take(&mut self.runs) {
            if run.text.is_empty() {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.format == run.format => last.text.push_str(&run.text),
                _ => out.push(run),
            }
        }
        if out.is_empty() {
            out.push(Run::plain(""));
        }
        self.runs = out;
    }

    /// The lines of the box, each as its runs (with the `\n` taken out).
    /// An empty line has no runs.
    pub fn lines(&self) -> Vec<Vec<Run>> {
        let mut lines = vec![Vec::new()];
        for run in &self.runs {
            for (i, part) in run.text.split('\n').enumerate() {
                if i > 0 {
                    lines.push(Vec::new());
                }
                if !part.is_empty() {
                    lines.last_mut().expect("one line").push(Run {
                        text: part.to_string(),
                        format: run.format.clone(),
                    });
                }
            }
        }
        lines
    }
}

fn common_prefix(a: &str, b: &str) -> usize {
    a.char_indices()
        .zip(b.chars())
        .find(|((_, x), y)| x != y)
        .map_or(a.len().min(b.len()), |((i, _), _)| i)
        .min(b.len())
}

fn common_suffix(a: &str, b: &str) -> usize {
    let mut n = 0;
    for (x, y) in a.chars().rev().zip(b.chars().rev()) {
        if x != y {
            break;
        }
        n += x.len_utf8();
    }
    n
}

/// How a picture fills its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PictureFit {
    /// Covers the whole box; edges may be cut off.
    #[default]
    Fill,
    /// Shows the whole picture; the box may have empty bands.
    Fit,
    /// Stretched to the box's shape.
    Stretch,
}

/// A picture on a slide.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// The picture file. Shown as it is on disk, so a changed file shows
    /// its new look.
    pub path: String,
    /// How it fills its box.
    pub fit: PictureFit,
    /// The part of the picture that is used, as shares of its width and
    /// height. [`Rect::FULL`] uses all of it.
    pub crop: Rect,
    /// 0 (invisible) to 1 (solid).
    pub opacity: f32,
    /// Corner rounding as a share of the slide's height.
    pub corner_radius: f32,
}

impl Picture {
    /// The whole picture, filling its box.
    pub fn new(path: impl Into<String>) -> Self {
        Picture {
            path: path.into(),
            fit: PictureFit::Fill,
            crop: Rect::FULL,
            opacity: 1.0,
            corner_radius: 0.0,
        }
    }
}

/// The outline of a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShapeKind {
    /// A rectangle.
    #[default]
    Rectangle,
    /// A rectangle with rounded corners.
    RoundedRectangle,
    /// An ellipse touching the box's edges.
    Ellipse,
    /// A straight line across the box's longer side, through its middle.
    Line,
    /// A slice of such an ellipse, from one place around it to another, in
    /// ten-thousandths of the way around from the top. Only charts have them.
    Slice(u16, u16),
}

/// The outline of a slice of an ellipse, `across` by `down` in size: its
/// middle and points along its edge.
pub fn slice_points(from: u16, to: u16, across: f32, down: f32) -> Vec<(f32, f32)> {
    let (rx, ry) = (across / 2.0, down / 2.0);
    let turn = |at: f32| at / 10_000.0 * std::f32::consts::TAU;
    let (from, to) = (f32::from(from), f32::from(to));
    let steps = ((to - from) / 100.0).ceil().max(1.0);
    let edge = (0..=steps as u32).map(|n| {
        let at = turn(from + (to - from) * n as f32 / steps);
        (rx + rx * at.sin(), ry - ry * at.cos())
    });
    std::iter::once((rx, ry)).chain(edge).collect()
}

/// A shape on a slide, mostly for color bands and boxes behind words.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// Its outline.
    pub kind: ShapeKind,
    /// Its inside color; `None` leaves it see-through.
    pub fill: Option<Color>,
    /// The color of its edge; `None` for no edge.
    pub border: Option<Color>,
    /// The edge's thickness (or the line's) as a share of the slide's
    /// height.
    pub border_width: f32,
    /// Corner rounding of a rounded rectangle, as a share of the slide's
    /// height.
    pub corner_radius: f32,
    /// 0 (invisible) to 1 (solid).
    pub opacity: f32,
}

impl Shape {
    /// A solid shape of one color.
    pub fn filled(kind: ShapeKind, color: Color) -> Self {
        Shape {
            kind,
            fill: (kind != ShapeKind::Line).then_some(color),
            border: (kind == ShapeKind::Line).then_some(color),
            border_width: 0.006,
            corner_radius: 0.03,
            opacity: 1.0,
        }
    }
}

/// What fills a slide behind everything else (a background video or
/// picture still goes on top of it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    /// One color.
    Color(Color),
    /// A blend from one color to another.
    Gradient {
        /// The first color.
        from: Color,
        /// The last color.
        to: Color,
        /// Direction in degrees: 0 runs bottom to top, 90 left to right,
        /// 180 top to bottom.
        angle: f32,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bold() -> RunFormat {
        RunFormat {
            bold: Some(true),
            ..RunFormat::default()
        }
    }

    fn boxed(runs: &[(&str, bool)]) -> TextBox {
        TextBox {
            runs: runs
                .iter()
                .map(|(t, b)| Run {
                    text: t.to_string(),
                    format: if *b { bold() } else { RunFormat::default() },
                })
                .collect(),
            style: TextStyle::default(),
        }
    }

    #[test]
    fn qr_codes_open_whole_addresses() {
        let opens = |typed: &str| qr_text(&qr_address(typed)).unwrap().to_string();
        assert_eq!(opens("example.com/give"), "https://example.com/give");
        assert_eq!(opens("http://example.com"), "http://example.com");
        assert_eq!(opens("me@example.com"), "me@example.com");
        assert_eq!(opens("Version 3.5"), "Version 3.5");
        assert_eq!(opens("3.5"), "3.5");
        assert_eq!(qr_text("/photos/a.png"), None);
    }

    #[test]
    fn colors_read_and_write_as_hex() {
        assert_eq!(
            Color::from_hex("#f5a623"),
            Some(Color::rgb(0xf5, 0xa6, 0x23))
        );
        assert_eq!(Color::from_hex("fff"), Some(Color::WHITE));
        assert_eq!(Color::from_hex("#00000080").map(|c| c.a), Some(0x80));
        assert_eq!(Color::from_hex("#12345"), None);
        assert_eq!(Color::from_hex("#gggggg"), None);
        assert_eq!(Color::rgb(1, 2, 3).to_hex(), "#010203");
    }

    #[test]
    fn changing_words_keeps_the_formats_around_them() {
        let mut text = boxed(&[("Welcome ", false), ("Pastor", true), (" Ann", false)]);
        text.set_text("Welcome Pastor Bob");
        assert_eq!(text.text(), "Welcome Pastor Bob");
        assert_eq!(
            text.runs[1],
            Run {
                text: "Pastor".into(),
                format: bold()
            }
        );
        assert_eq!(text.runs[2].text, " Bob");
        // Typing at the end of the bold word keeps it bold.
        text.replace_range(14, 14, "s");
        assert_eq!(text.runs[1].text, "Pastors");
        text.set_text("");
        assert_eq!(text.runs, vec![Run::plain("")]);
    }

    #[test]
    fn formatting_part_of_the_words_splits_and_joins_runs() {
        let mut text = TextBox::plain("one two three");
        text.format_range(4, 7, |f| f.bold = Some(true));
        assert_eq!(text.runs.len(), 3);
        assert_eq!(
            text.runs[1],
            Run {
                text: "two".into(),
                format: bold()
            }
        );
        text.format_range(0, 13, |f| f.bold = None);
        assert_eq!(text.runs, vec![Run::plain("one two three")]);
    }

    #[test]
    fn lines_that_change_keep_the_formats_between_them() {
        let mut text = boxed(&[("one\n", false), ("two", true), ("\nthree", false)]);
        text.set_text("\tone\n\ttwo\n\tthree");
        assert_eq!(text.text(), "\tone\n\ttwo\n\tthree");
        let bold_ones: String = text
            .runs
            .iter()
            .filter(|r| r.format.bold == Some(true))
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(bold_ones.trim(), "two");
    }

    #[test]
    fn lines_split_runs_at_line_breaks() {
        let text = boxed(&[("a\nb", false), ("c\n", true)]);
        let lines = text.lines();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], vec![Run::plain("a")]);
        assert_eq!(lines[1].len(), 2);
        assert!(lines[2].is_empty());
    }
}
