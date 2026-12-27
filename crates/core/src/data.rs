//! Tables and charts on slides. One holds rows of cells and how to show
//! them; [`DataBox::parts`] makes the boxes, words and shapes to draw, so
//! that everything that draws slides can draw them.

use crate::{
    Color, Element, ElementKind, HAlign, Rect, Shape, ShapeKind, TextBox, TextStyle, VAlign,
};

/// How the rows are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DataLook {
    /// Cells in rows and columns.
    #[default]
    Table,
    /// Bars that stand up, one for each row.
    Columns,
    /// Bars that lie, one for each row.
    Bars,
    /// A line from row to row.
    Line,
    /// Slices of a circle, one for each row.
    Pie,
}

/// A table or chart. In a chart the first column names the rows, and each
/// column after it has numbers to show.
#[derive(Debug, Clone, PartialEq)]
pub struct DataBox {
    /// How it is shown.
    pub look: DataLook,
    /// The cells. With a `file`, what was read from it last.
    pub rows: Vec<Vec<String>>,
    /// The file (CSV) or web address the cells come from; empty when they
    /// are typed.
    pub file: String,
    /// The first row names the columns.
    pub heading: bool,
    /// Charts say the numbers too.
    pub numbers: bool,
    /// How the words look.
    pub style: TextStyle,
    /// The color of the heading, and of the first numbers in a chart.
    pub color: Color,
}

/// The colors after the first one.
const COLORS: [Color; 7] = [
    Color::rgb(0x5b, 0x9b, 0xf5),
    Color::rgb(0x4f, 0xbf, 0x8a),
    Color::rgb(0xf0, 0x67, 0x5f),
    Color::rgb(0xb5, 0x8b, 0xf0),
    Color::rgb(0x4f, 0xc3, 0xd9),
    Color::rgb(0xf2, 0x8c, 0x4b),
    Color::rgb(0xa9, 0xb8, 0xc9),
];

/// How much of the room of one row its bars take.
const BARS: f32 = 0.72;

impl Default for DataBox {
    fn default() -> Self {
        let rows = [
            ["", "2025", "2026"],
            ["Spring", "40", "55"],
            ["Fall", "48", "62"],
        ];
        DataBox {
            look: DataLook::Table,
            rows: rows.map(|r| r.map(String::from).to_vec()).to_vec(),
            file: String::new(),
            heading: true,
            numbers: true,
            style: TextStyle {
                size: 0.045,
                bold: false,
                ..TextStyle::default()
            },
            color: Color::rgb(0xf5, 0xa6, 0x23),
        }
    }
}

/// The number in a cell: "$1,250" is 1250 and "45%" is 45.
fn number(cell: &str) -> Option<f32> {
    let bare: String = cell
        .trim()
        .chars()
        .filter(|c| !matches!(c, ',' | '$' | '%' | '€' | '£' | ' ' | '\u{a0}'))
        .collect();
    bare.replace('\u{2212}', "-")
        .parse()
        .ok()
        .filter(|n: &f32| n.is_finite())
}

/// Dark or light, whichever reads better on `color`.
fn on(color: Color) -> Color {
    let light =
        0.299 * f32::from(color.r) + 0.587 * f32::from(color.g) + 0.114 * f32::from(color.b);
    if light > 140.0 {
        Color::rgb(7, 22, 41)
    } else {
        Color::WHITE
    }
}

/// Cells written as text: with tabs, as spreadsheets copy them, or else as
/// CSV with commas or semicolons.
pub fn cells_from_text(text: &str) -> Vec<Vec<String>> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let first = text.lines().next().unwrap_or_default();
    let count = |c: char| first.matches(c).count();
    let between = if first.contains('\t') {
        '\t'
    } else if count(';') > count(',') {
        ';'
    } else {
        ','
    };
    let mut rows = vec![vec![String::new()]];
    let mut quoted = false;
    let mut chars = text.trim_end_matches('\n').chars().peekable();
    while let Some(c) = chars.next() {
        let row = rows.last_mut().expect("there is always a row");
        let cell = row.last_mut().expect("a row always has a cell");
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            c if c == between && !quoted => row.push(String::new()),
            '\n' if !quoted => rows.push(vec![String::new()]),
            c => cell.push(c),
        }
    }
    for cell in rows.iter_mut().flatten() {
        *cell = cell.trim().to_string();
    }
    rows.retain(|r| r.iter().any(|c| !c.is_empty()));
    rows
}

/// What a chart shows, taken from the cells.
struct Series<'a> {
    /// The rows' names.
    labels: Vec<&'a str>,
    /// The columns' names.
    names: Vec<&'a str>,
    /// For each row, the number in each column.
    values: Vec<Vec<f32>>,
    /// The same as they are written.
    written: Vec<Vec<&'a str>>,
}

impl DataBox {
    /// The cells as text: a line for each row, with tabs between cells.
    pub fn text(&self) -> String {
        let rows: Vec<String> = self.rows.iter().map(|r| r.join("\t")).collect();
        rows.join("\n")
    }

    /// The color of the numbers in column `n`, or of slice `n`.
    fn paint(&self, n: usize) -> Color {
        match n % (COLORS.len() + 1) {
            0 => self.color,
            n => COLORS[n - 1],
        }
    }

    fn series<'a>(&self, rows: &'a [Vec<String>]) -> Series<'a> {
        let wide = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let cell = |row: &'a Vec<String>, n: usize| row.get(n).map_or("", String::as_str);
        let names = match rows.first().filter(|_| self.heading) {
            Some(row) => (1..wide).map(|n| cell(row, n)).collect(),
            None => vec![""; wide - 1],
        };
        let rows = &rows[usize::from(self.heading).min(rows.len())..];
        Series {
            labels: rows.iter().map(|r| cell(r, 0)).collect(),
            names,
            values: rows
                .iter()
                .map(|r| {
                    (1..wide)
                        .map(|n| number(cell(r, n)).unwrap_or(0.0))
                        .collect()
                })
                .collect(),
            written: rows
                .iter()
                .map(|r| (1..wide).map(|n| cell(r, n)).collect())
                .collect(),
        }
    }

    /// A box with `text`, whose letters are at most `size` high.
    fn words(&self, text: &str, at: Rect, size: f32, align: HAlign, color: Color) -> Element {
        let mut words = TextBox::plain(text);
        words.style = TextStyle {
            size: self.style.size.min(size),
            align,
            valign: VAlign::Middle,
            color,
            line_spacing: 1.0,
            shrink_to_fit: true,
            padding: 0.0,
            ..self.style.clone()
        };
        Element::new(ElementKind::Text(words), at)
    }

    /// What to draw for `rows` at `bounds`, turned by `turn` degrees, on a
    /// slide `aspect` times as wide as it is high.
    pub fn parts(
        &self,
        rows: &[Vec<String>],
        bounds: Rect,
        turn: f32,
        aspect: f32,
    ) -> Vec<Element> {
        let mut out = Vec::new();
        if rows.is_empty() || bounds.width <= 0.0 || bounds.height <= 0.0 {
            return out;
        }
        if self.look == DataLook::Table {
            self.table(rows, bounds, aspect, &mut out);
        } else {
            let series = self.series(rows);
            if !series.labels.is_empty() && !series.names.is_empty() {
                match self.look {
                    DataLook::Pie => self.pie(&series, bounds, aspect, &mut out),
                    _ => self.chart(&series, bounds, aspect, &mut out),
                }
            }
        }
        if turn != 0.0 {
            let (sin, cos) = turn.to_radians().sin_cos();
            let middle = (
                bounds.x + bounds.width / 2.0,
                bounds.y + bounds.height / 2.0,
            );
            for part in &mut out {
                let b = &mut part.bounds;
                let x = (b.x + b.width / 2.0 - middle.0) * aspect;
                let y = b.y + b.height / 2.0 - middle.1;
                b.x = middle.0 + (x * cos - y * sin) / aspect - b.width / 2.0;
                b.y = middle.1 + x * sin + y * cos - b.height / 2.0;
                let turned = part.turn + turn;
                part.set_turn(turned);
            }
        }
        out
    }

    fn table(&self, rows: &[Vec<String>], b: Rect, aspect: f32, out: &mut Vec<Element>) {
        let wide = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        // Columns are as wide as their longest cell needs, within reason.
        let long: Vec<f32> = (0..wide)
            .map(|n| {
                let longest = rows
                    .iter()
                    .filter_map(|r| r.get(n))
                    .map(|c| c.chars().count());
                (longest.max().unwrap_or(0) as f32).clamp(4.0, 30.0)
            })
            .collect();
        let all: f32 = long.iter().sum();
        let high = b.height / rows.len() as f32;
        let gap = (high * 0.25).min(self.style.size * 0.5) / aspect;
        for (n, row) in rows.iter().enumerate() {
            let y = b.y + high * n as f32;
            let head = self.heading && n == 0;
            let fill = if head {
                self.color
            } else {
                Color {
                    a: if n % 2 == 0 { 34 } else { 14 },
                    ..Color::WHITE
                }
            };
            out.push(Element::new(
                ElementKind::Shape(Shape::filled(ShapeKind::Rectangle, fill)),
                Rect::new(b.x, y, b.width, high),
            ));
            let mut x = b.x;
            for (column, long) in long.iter().enumerate() {
                let width = b.width * long / all;
                let text = row.get(column).map_or("", String::as_str);
                if !text.is_empty() {
                    // Numbers end below each other, and so do their names.
                    let below = &rows[usize::from(self.heading).min(rows.len() - 1)..];
                    let count = below
                        .iter()
                        .filter_map(|r| r.get(column))
                        .filter(|c| !c.is_empty())
                        .all(|c| number(c).is_some());
                    let align = if count { HAlign::Right } else { HAlign::Left };
                    let color = if head {
                        on(self.color)
                    } else {
                        self.style.color
                    };
                    let place = Rect::new(x + gap, y, (width - 2.0 * gap).max(0.001), high);
                    let mut words = self.words(text, place, high * 0.62, align, color);
                    if let Some(words) = words.text_box_mut() {
                        words.style.bold |= head;
                    }
                    out.push(words);
                }
                x += width;
            }
        }
    }

    /// The names of the colors in a row, at the top of `b`. Gives what is
    /// left of `b`.
    fn legend(&self, names: &[&str], b: Rect, aspect: f32, out: &mut Vec<Element>) -> Rect {
        if names.len() < 2 {
            return b;
        }
        let high = (self.style.size * 1.7).min(b.height * 0.15);
        let each = b.width / names.len() as f32;
        let dot = high * 0.45;
        for (n, name) in names.iter().enumerate() {
            let x = b.x + each * n as f32;
            out.push(Element::new(
                ElementKind::Shape(Shape::filled(ShapeKind::Ellipse, self.paint(n))),
                Rect::new(x, b.y + (high - dot) / 2.0, dot / aspect, dot),
            ));
            let from = dot * 1.5 / aspect;
            let place = Rect::new(x + from, b.y, (each - from).max(0.001), high);
            out.push(self.words(name, place, high * 0.62, HAlign::Left, self.style.color));
        }
        let used = high * 1.2;
        Rect::new(b.x, b.y + used, b.width, b.height - used)
    }

    /// Columns, bars and lines.
    fn chart(&self, series: &Series, b: Rect, aspect: f32, out: &mut Vec<Element>) {
        let b = self.legend(&series.names, b, aspect, out);
        let all = || series.values.iter().flatten().copied();
        let (low, high) = (all().fold(0.0, f32::min), all().fold(0.0, f32::max));
        let span = if high > low { high - low } else { 1.0 };
        let many = series.labels.len() as f32;
        let lying = self.look == DataLook::Bars;
        // The band with the rows' names, and the room for the numbers.
        let size = self.style.size;
        let (names, said) = if lying {
            (
                b.width * 0.26,
                if self.numbers { b.width * 0.12 } else { 0.0 },
            )
        } else {
            let said = if self.numbers { size * 1.5 } else { 0.0 };
            ((size * 1.8).min(b.height * 0.2), said.min(b.height * 0.2))
        };
        let plot = if lying {
            Rect::new(b.x + names, b.y, b.width - names - said, b.height)
        } else {
            Rect::new(b.x, b.y + said, b.width, b.height - names - said)
        };
        // How far along the plot a number is, from its start.
        let along = |value: f32| (value - low) / span;
        let each = if lying { plot.height } else { plot.width } / many;
        let color = self.style.color;
        let mut before: Vec<Option<(f32, f32)>> = vec![None; series.names.len()];
        for (row, label) in series.labels.iter().enumerate() {
            let start = each * row as f32;
            let place = if lying {
                Rect::new(b.x, plot.y + start, names * 0.92, each)
            } else {
                Rect::new(plot.x + start, plot.y + plot.height, each, names)
            };
            let align = if lying { HAlign::Right } else { HAlign::Center };
            out.push(self.words(label, place, each.min(names.max(size)) * 0.7, align, color));
            let bar = each * BARS / series.names.len() as f32;
            for (n, value) in series.values[row].iter().enumerate() {
                let (zero, to) = (along(0.0), along(*value));
                let (from, reach) = (zero.min(to), (to - zero).abs().max(0.002));
                let at = start + each * (1.0 - BARS) / 2.0 + bar * n as f32;
                let said_at = if self.look == DataLook::Line {
                    let x = plot.x + start + each / 2.0;
                    let y = plot.y + plot.height * (1.0 - to);
                    if let Some(last) = before[n].replace((x, y)) {
                        out.push(self.stroke(last, (x, y), self.paint(n), aspect));
                    }
                    Rect::new(plot.x + start, y - size * 1.5, each, size * 1.3)
                } else {
                    let place = if lying {
                        Rect::new(
                            plot.x + plot.width * from,
                            plot.y + at,
                            plot.width * reach,
                            bar,
                        )
                    } else {
                        let y = plot.y + plot.height * (1.0 - from - reach);
                        Rect::new(plot.x + at, y, bar, plot.height * reach)
                    };
                    out.push(Element::new(
                        ElementKind::Shape(Shape::filled(ShapeKind::Rectangle, self.paint(n))),
                        place,
                    ));
                    if lying {
                        let x = place.x + place.width + said * 0.08;
                        Rect::new(x, place.y, said * 0.92, bar)
                    } else {
                        Rect::new(place.x, place.y - said, bar, said)
                    }
                };
                let written = series.written[row][n];
                if self.numbers && !written.is_empty() {
                    let align = if lying { HAlign::Left } else { HAlign::Center };
                    out.push(self.words(written, said_at, said_at.height * 0.8, align, color));
                }
            }
        }
        if self.look == DataLook::Line {
            // The dots lie over the lines.
            let dot = size * 0.4;
            for (row, values) in series.values.iter().enumerate() {
                for (n, value) in values.iter().enumerate() {
                    let x = plot.x + each * (row as f32 + 0.5);
                    let y = plot.y + plot.height * (1.0 - along(*value));
                    out.push(Element::new(
                        ElementKind::Shape(Shape::filled(ShapeKind::Ellipse, self.paint(n))),
                        Rect::new(x - dot / aspect / 2.0, y - dot / 2.0, dot / aspect, dot),
                    ));
                }
            }
        }
        let thin = 0.004;
        let line = if lying {
            let x = plot.x + plot.width * along(0.0);
            Rect::new(x - thin / aspect / 2.0, plot.y, thin / aspect, plot.height)
        } else {
            let y = plot.y + plot.height * (1.0 - along(0.0));
            Rect::new(plot.x, y - thin / 2.0, plot.width, thin)
        };
        let soft = Color { a: 150, ..color };
        out.push(Element::new(
            ElementKind::Shape(Shape::filled(ShapeKind::Rectangle, soft)),
            line,
        ));
    }

    /// A straight line between two places.
    fn stroke(&self, from: (f32, f32), to: (f32, f32), color: Color, aspect: f32) -> Element {
        let (across, down) = ((to.0 - from.0) * aspect, to.1 - from.1);
        let long = across.hypot(down);
        let thick = 0.008;
        let mut line = Element::new(
            ElementKind::Shape(Shape::filled(ShapeKind::Rectangle, color)),
            Rect::new(
                (from.0 + to.0 - long / aspect) / 2.0,
                (from.1 + to.1 - thick) / 2.0,
                long / aspect,
                thick,
            ),
        );
        line.set_turn(down.atan2(across).to_degrees());
        line
    }

    fn pie(&self, series: &Series, b: Rect, aspect: f32, out: &mut Vec<Element>) {
        let values: Vec<f32> = series.values.iter().map(|v| v[0].max(0.0)).collect();
        let all: f32 = values.iter().sum();
        if all <= 0.0 {
            return;
        }
        let across = b.height.min(b.width * aspect * 0.55);
        let circle = Rect::new(
            b.x,
            b.y + (b.height - across) / 2.0,
            across / aspect,
            across,
        );
        let mut from = 0.0;
        let high = b.height / values.len() as f32;
        let high = high.min(self.style.size * 1.7);
        let top = b.y + (b.height - high * values.len() as f32) / 2.0;
        let x = circle.x + circle.width * 1.08;
        let dot = high * 0.45;
        for (n, value) in values.iter().enumerate() {
            let to = from + value / all;
            let part = |at: f32| (at * 10_000.0).round() as u16;
            let kind = ShapeKind::Slice(part(from), part(to));
            out.push(Element::new(
                ElementKind::Shape(Shape::filled(kind, self.paint(n))),
                circle,
            ));
            from = to;
            let y = top + high * n as f32;
            out.push(Element::new(
                ElementKind::Shape(Shape::filled(ShapeKind::Ellipse, self.paint(n))),
                Rect::new(x, y + (high - dot) / 2.0, dot / aspect, dot),
            ));
            let text = if self.numbers {
                format!("{} {:.0}%", series.labels[n], value / all * 100.0)
            } else {
                series.labels[n].to_string()
            };
            let left = x + dot * 1.6 / aspect;
            let place = Rect::new(left, y, (b.x + b.width - left).max(0.001), high);
            out.push(self.words(&text, place, high * 0.62, HAlign::Left, self.style.color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Rect = Rect {
        x: 0.1,
        y: 0.1,
        width: 0.8,
        height: 0.8,
    };

    #[test]
    fn cells_come_from_spreadsheets_and_csv_files() {
        assert_eq!(
            cells_from_text("a\tb, c\n1\t2\n"),
            [["a", "b, c"], ["1", "2"]]
        );
        assert_eq!(
            cells_from_text("\u{feff}Name,Said\r\nAnn,\"Yes, \"\"now\"\"\"\r\n\r\n"),
            [["Name", "Said"], ["Ann", "Yes, \"now\""]]
        );
        assert_eq!(cells_from_text("a;b\n1,5;2"), [["a", "b"], ["1,5", "2"]]);
    }

    #[test]
    fn numbers_are_read_as_people_write_them() {
        assert_eq!(number("$1,250"), Some(1250.0));
        assert_eq!(number(" 45% "), Some(45.0));
        assert_eq!(number("-3.5"), Some(-3.5));
        assert_eq!(number("Spring"), None);
    }

    #[test]
    fn every_look_stays_inside_its_box() {
        for look in [
            DataLook::Table,
            DataLook::Columns,
            DataLook::Bars,
            DataLook::Line,
            DataLook::Pie,
        ] {
            let data = DataBox {
                look,
                ..DataBox::default()
            };
            let parts = data.parts(&data.rows, ALL, 0.0, 16.0 / 9.0);
            assert!(parts.len() > 5, "{look:?}");
            for part in parts.iter().filter(|p| p.turn == 0.0) {
                let b = part.bounds;
                assert!(
                    b.x > 0.08 && b.y > 0.08 && b.x + b.width < 0.92 && b.y + b.height < 0.92,
                    "{look:?}: {b:?}"
                );
            }
        }
    }

    #[test]
    fn a_higher_number_has_a_longer_bar() {
        let data = DataBox {
            look: DataLook::Columns,
            ..DataBox::default()
        };
        let bars: Vec<f32> = data
            .parts(&data.rows, ALL, 0.0, 16.0 / 9.0)
            .iter()
            .filter(|p| matches!(&p.kind, ElementKind::Shape(s) if s.kind == ShapeKind::Rectangle))
            .map(|p| p.bounds.height)
            .collect();
        // Spring 40 and 55, fall 48 and 62, and the line under them.
        assert_eq!(bars.len(), 5);
        assert!((bars[1] / bars[0] - 55.0 / 40.0).abs() < 0.01);
        assert!(bars[3] > bars[1]);
    }
}
