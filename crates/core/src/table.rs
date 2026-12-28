//! How a table looks: its design, the sizes of its rows and columns, cells
//! that look different from the design, borders, and merged cells.

use std::collections::BTreeMap;

use crate::data::{number, on};
use crate::{
    Color, DataBox, Element, ElementKind, HAlign, Rect, Run, RunFormat, Shape, ShapeKind, TextBox,
    TextStyle, VAlign,
};

/// The looks a table can start from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TableDesign {
    /// A colored heading over cells that lighten what is behind them.
    #[default]
    Shaded,
    /// The heading's color, faint, behind all cells.
    Tinted,
    /// A line around every cell.
    Grid,
    /// Lines between the rows only.
    Lines,
    /// Dark words on white cells.
    Light,
    /// Only the words.
    Plain,
}

/// A line along one side of a cell. A width of 0 is no line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    /// Its color.
    pub color: Color,
    /// How thick it is, as a share of the slide's height.
    pub width: f32,
}

impl Edge {
    /// No line, whatever the design says.
    pub const NONE: Edge = Edge {
        color: Color::BLACK,
        width: 0.0,
    };
}

/// The sides of a cell, in the order of [`CellLook::edges`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Above it.
    Top,
    /// At its right.
    Right,
    /// Under it.
    Bottom,
    /// At its left.
    Left,
}

/// How one cell differs from the table's design.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CellLook {
    /// What is behind its words; see-through for nothing.
    pub fill: Option<Color>,
    /// How all of its words differ.
    pub words: RunFormat,
    /// Left to right placement.
    pub align: Option<HAlign>,
    /// Top to bottom placement.
    pub valign: Option<VAlign>,
    /// The lines around it: top, right, bottom, left.
    pub edges: [Option<Edge>; 4],
    /// Its words in pieces, when parts of them have a format of their own.
    /// Only used while they say the same as the cell.
    pub runs: Vec<Run>,
}

/// Cells next to each other, from the first row and column to the last,
/// both included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellRange {
    /// Its rows.
    pub rows: (usize, usize),
    /// Its columns.
    pub columns: (usize, usize),
}

impl CellRange {
    /// The cells between two corners, in any order.
    pub fn between(a: (usize, usize), b: (usize, usize)) -> Self {
        CellRange {
            rows: (a.0.min(b.0), a.0.max(b.0)),
            columns: (a.1.min(b.1), a.1.max(b.1)),
        }
    }

    /// Whether the cell is one of them.
    pub fn has(&self, row: usize, column: usize) -> bool {
        (self.rows.0..=self.rows.1).contains(&row)
            && (self.columns.0..=self.columns.1).contains(&column)
    }

    /// Whether it is a single cell.
    pub fn is_one(&self) -> bool {
        self.rows.0 == self.rows.1 && self.columns.0 == self.columns.1
    }

    /// Every cell, row by row.
    pub fn each(self) -> impl Iterator<Item = (usize, usize)> {
        (self.rows.0..=self.rows.1)
            .flat_map(move |r| (self.columns.0..=self.columns.1).map(move |c| (r, c)))
    }

    fn meets(&self, other: &CellRange) -> bool {
        self.rows.0 <= other.rows.1
            && other.rows.0 <= self.rows.1
            && self.columns.0 <= other.columns.1
            && other.columns.0 <= self.columns.1
    }

    /// The smallest range with both.
    fn with(&self, other: &CellRange) -> CellRange {
        CellRange {
            rows: (self.rows.0.min(other.rows.0), self.rows.1.max(other.rows.1)),
            columns: (
                self.columns.0.min(other.columns.0),
                self.columns.1.max(other.columns.1),
            ),
        }
    }
}

/// How a table looks, besides its words' style and its color.
#[derive(Debug, Clone, PartialEq)]
pub struct TableLook {
    /// What it starts from.
    pub design: TableDesign,
    /// Every other row is a little different.
    pub banded: bool,
    /// The first column stands out.
    pub first_column: bool,
    /// The last row stands out, as totals do.
    pub last_row: bool,
    /// How wide the columns are, as shares of the table. Empty makes them as
    /// wide as their words need.
    pub widths: Vec<f32>,
    /// How high the rows are, as shares of the table. Empty makes them all
    /// the same.
    pub heights: Vec<f32>,
    /// Cells that look different, by row and column.
    pub cells: BTreeMap<(usize, usize), CellLook>,
    /// Cells that are one. The first one's words show.
    pub merged: Vec<CellRange>,
}

impl Default for TableLook {
    fn default() -> Self {
        TableLook {
            design: TableDesign::Shaded,
            banded: true,
            first_column: false,
            last_row: false,
            widths: Vec::new(),
            heights: Vec::new(),
            cells: BTreeMap::new(),
            merged: Vec::new(),
        }
    }
}

/// A cell and where it is.
#[derive(Debug, Clone, PartialEq)]
pub struct CellPlace {
    /// The cells it covers: more than one when they are merged.
    pub range: CellRange,
    /// Where it is on the slide.
    pub bounds: Rect,
    /// Where its words go.
    pub inside: Rect,
}

/// The least a row or column can be, as a share of the average one.
const LEAST: f32 = 0.2;

/// What a table's design says about one cell.
struct Base {
    fill: Option<Color>,
    color: Color,
    bold: bool,
}

/// Shares that add up to 1: `given` when there is one for each of `count`.
fn shares(given: &[f32], count: usize, otherwise: impl Fn(usize) -> f32) -> Vec<f32> {
    let fine = given.len() == count && given.iter().all(|s| s.is_finite() && *s > 0.0);
    let all: Vec<f32> = (0..count)
        .map(|n| if fine { given[n] } else { otherwise(n) })
        .collect();
    let sum: f32 = all.iter().sum();
    all.into_iter().map(|s| s / sum.max(1e-6)).collect()
}

fn see_through(color: Color, a: u8) -> Color {
    Color { a, ..color }
}

impl DataBox {
    /// How many rows and columns `rows` has, at least one of each.
    pub fn shape_of(rows: &[Vec<String>]) -> (usize, usize) {
        let wide = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        (rows.len().max(1), wide)
    }

    /// How wide the columns of a table are, as shares of it.
    pub fn column_shares(&self, rows: &[Vec<String>]) -> Vec<f32> {
        let (_, wide) = DataBox::shape_of(rows);
        shares(&self.table.widths, wide, |n| {
            // As wide as the longest cell needs, within reason.
            let longest = rows
                .iter()
                .enumerate()
                .filter(|(r, _)| self.merged_at(*r, n).is_none())
                .filter_map(|(_, row)| row.get(n))
                .flat_map(|c| c.lines())
                .map(|c| c.chars().count());
            (longest.max().unwrap_or(0) as f32).clamp(4.0, 30.0)
        })
    }

    /// How high the rows of a table are, as shares of it.
    pub fn row_shares(&self, rows: &[Vec<String>]) -> Vec<f32> {
        shares(&self.table.heights, rows.len().max(1), |_| 1.0)
    }

    /// The merged cells that this cell is one of.
    pub fn merged_at(&self, row: usize, column: usize) -> Option<CellRange> {
        let all = self.table.merged.iter();
        all.copied().find(|m| m.has(row, column))
    }

    /// `range` with all of the merged cells that it touches.
    pub fn whole_range(&self, mut range: CellRange) -> CellRange {
        loop {
            let grown = self
                .table
                .merged
                .iter()
                .filter(|m| m.meets(&range))
                .fold(range, |all, m| all.with(m));
            if grown == range {
                return range;
            }
            range = grown;
        }
    }

    /// The room kept free beside the words of a cell, and above and below
    /// them, in a row this high.
    fn cell_gaps(&self, row: f32, aspect: f32) -> (f32, f32) {
        (
            (row * 0.25).min(self.style.size * 0.5) / aspect,
            (row * 0.08).min(self.style.size * 0.25),
        )
    }

    /// Makes one column as wide as its words need, or one row as high, and
    /// leaves the others as they are: the table at `b` grows or shrinks to
    /// the size returned, up to `most`. `measure` says how wide and high the
    /// words of a cell are when they have this much width, or all they want.
    pub fn fit_line(
        &mut self,
        rows: &[Vec<String>],
        (column, line): (bool, usize),
        (b, most): (Rect, f32),
        aspect: f32,
        mut measure: impl FnMut(&TextBox, Option<f32>) -> (f32, f32),
    ) -> f32 {
        let (shares, full) = if column {
            (self.column_shares(rows), b.width)
        } else {
            (self.row_shares(rows), b.height)
        };
        let mut sizes: Vec<f32> = shares.iter().map(|s| s * full).collect();
        let Some(now) = sizes.get(line).copied() else {
            return full;
        };
        // Room for a letter or two when there are no words.
        let mut need = if column {
            self.style.size / aspect * 2.0
        } else {
            self.style.size
        };
        for place in self.cell_places(rows, b, aspect) {
            let (from, to) = if column {
                place.range.columns
            } else {
                place.range.rows
            };
            if (from, to) != (line, line) {
                continue;
            }
            let words = self.cell_words(rows, place.range.rows.0, place.range.columns.0);
            if words.text().trim().is_empty() {
                continue;
            }
            need = need.max(if column {
                let (gap, _) = self.cell_gaps(place.bounds.height, aspect);
                measure(&words, None).0 + 2.0 * gap
            } else {
                // The most that a row of any height keeps free.
                measure(&words, Some(place.inside.width)).1 + self.style.size * 0.5
            });
        }
        let others = full - now;
        sizes[line] = need.min((most - others).max(0.01));
        let all = sizes.iter().sum();
        if column {
            self.table.widths = sizes;
        } else {
            self.table.heights = sizes;
        }
        all
    }

    /// Where the cells of a table at `b` are, on a slide `aspect` times as
    /// wide as it is high. Merged cells are there once.
    pub fn cell_places(&self, rows: &[Vec<String>], b: Rect, aspect: f32) -> Vec<CellPlace> {
        let (high, wide) = DataBox::shape_of(rows);
        let lines = |shares: Vec<f32>, from: f32, size: f32| {
            let mut at = from;
            let mut out = vec![from];
            for share in shares {
                at += share * size;
                out.push(at);
            }
            out
        };
        let xs = lines(self.column_shares(rows), b.x, b.width);
        let ys = lines(self.row_shares(rows), b.y, b.height);
        let last = CellRange::between((0, 0), (high - 1, wide - 1));
        last.each()
            .filter_map(|(r, c)| {
                let range = match self.merged_at(r, c) {
                    Some(m) if (m.rows.0, m.columns.0) != (r, c) => return None,
                    Some(m) => m,
                    None => CellRange::between((r, c), (r, c)),
                };
                let (right, bottom) = (
                    xs[(range.columns.1 + 1).min(wide)],
                    ys[(range.rows.1 + 1).min(high)],
                );
                let bounds = Rect::new(xs[c], ys[r], right - xs[c], bottom - ys[r]);
                let (gap, over) = self.cell_gaps(ys[r + 1] - ys[r], aspect);
                let gap = gap.min(bounds.width * 0.2);
                let inside = Rect::new(
                    bounds.x + gap,
                    bounds.y + over,
                    (bounds.width - 2.0 * gap).max(0.001),
                    (bounds.height - 2.0 * over).max(0.001),
                );
                Some(CellPlace {
                    range,
                    bounds,
                    inside,
                })
            })
            .collect()
    }

    /// What the design says about a cell of a table with `high` rows.
    fn base(&self, row: usize, column: usize, high: usize) -> Base {
        let look = &self.table;
        let head = self.heading && row == 0;
        let last = look.last_row && row + 1 == high && !head;
        let first = look.first_column && column == 0;
        let odd = look.banded && row % 2 == 1;
        let ink = Color::rgb(7, 22, 41);
        let filled_head = !matches!(look.design, TableDesign::Lines | TableDesign::Plain);
        let fill = if head {
            filled_head.then_some(self.color)
        } else {
            let plus = if first || last { 34 } else { 0 };
            match look.design {
                TableDesign::Shaded => Some(see_through(
                    Color::WHITE,
                    if odd || !look.banded { 14 } else { 34 } + plus,
                )),
                TableDesign::Tinted => {
                    Some(see_through(self.color, if odd { 40 } else { 80 } + plus))
                }
                TableDesign::Grid | TableDesign::Lines => {
                    let seen = if look.banded && !odd { 20 } else { 0 } + plus;
                    (seen > 0).then_some(see_through(Color::WHITE, seen))
                }
                TableDesign::Light if first || last => Some(Color::rgb(0xd3, 0xdd, 0xe8)),
                TableDesign::Light if odd => Some(Color::rgb(0xea, 0xef, 0xf5)),
                TableDesign::Light => Some(Color::WHITE),
                TableDesign::Plain => None,
            }
        };
        let color = match look.design {
            _ if head && filled_head => on(self.color),
            TableDesign::Lines if head => self.color,
            TableDesign::Light => ink,
            _ => self.style.color,
        };
        Base {
            fill,
            color,
            bold: head || first || last,
        }
    }

    /// The line the design has above row `row`, or at the left of column
    /// `row` when `upright`. `count` is how many there are.
    fn base_edge(&self, upright: bool, at: usize, count: usize) -> Option<Edge> {
        let look = &self.table;
        let thin = |color, a, width: f32| {
            Some(Edge {
                color: see_through(color, a),
                width: width / 1080.0,
            })
        };
        let under_head = !upright && self.heading && at == 1;
        let over_last = !upright && look.last_row && at + 1 == count;
        match look.design {
            TableDesign::Grid => thin(Color::WHITE, 150, 2.0),
            TableDesign::Lines if under_head || over_last => thin(self.color, 255, 4.0),
            TableDesign::Lines if !upright && at > 0 => thin(Color::WHITE, 90, 2.0),
            TableDesign::Light if !upright && !under_head && at > 0 => {
                thin(Color::rgb(0xb4, 0xc2, 0xd1), 255, 2.0)
            }
            TableDesign::Shaded | TableDesign::Tinted if over_last => thin(self.color, 255, 4.0),
            _ => None,
        }
    }

    /// The words of a cell with everything that says how they look.
    pub fn cell_words(&self, rows: &[Vec<String>], row: usize, column: usize) -> TextBox {
        let text = rows
            .get(row)
            .and_then(|r| r.get(column))
            .map_or("", String::as_str);
        let look = self.table.cells.get(&(row, column));
        let base = self.base(row, column, rows.len());
        // Numbers end below each other, and so do their names.
        let below = &rows[usize::from(self.heading).min(rows.len().saturating_sub(1))..];
        let mut filled = below
            .iter()
            .filter_map(|r| r.get(column))
            .filter(|c| !c.trim().is_empty())
            .peekable();
        let counts = filled.peek().is_some() && filled.all(|c| number(c).is_some());
        let own = look.map(|l| l.words.clone()).unwrap_or_default();
        let mut words = TextBox::plain(text);
        words.style = TextStyle {
            font: own.font.or(self.style.font.clone()),
            size: own.size.unwrap_or(self.style.size),
            color: own.color.unwrap_or(match look.and_then(|l| l.fill) {
                // Readable on a color of the cell's own.
                Some(fill) if fill.a > 127 => on(fill),
                _ => base.color,
            }),
            bold: own.bold.unwrap_or(self.style.bold || base.bold),
            italic: own.italic.unwrap_or(self.style.italic),
            underline: own.underline.unwrap_or(self.style.underline),
            align: look.and_then(|l| l.align).unwrap_or(if counts {
                HAlign::Right
            } else {
                HAlign::Left
            }),
            valign: look.and_then(|l| l.valign).unwrap_or(VAlign::Middle),
            line_spacing: 1.0,
            shrink_to_fit: true,
            padding: 0.0,
            ..self.style.clone()
        };
        if let Some(look) = look {
            let said: String = look.runs.iter().map(|r| r.text.as_str()).collect();
            if !look.runs.is_empty() && said == text {
                words.runs = look.runs.clone();
            }
        }
        words
    }

    /// Puts `words` in a cell, with the formats of their parts. What the
    /// whole box says about its look stays as it is.
    pub fn set_cell_words(&mut self, row: usize, column: usize, words: &TextBox) {
        let Some(cells) = self.rows.get_mut(row) else {
            return;
        };
        if cells.len() <= column {
            cells.resize(column + 1, String::new());
        }
        cells[column] = words.text();
        let formatted = words.runs.iter().any(|r| r.format != RunFormat::default());
        let runs = if formatted {
            words.runs.clone()
        } else {
            Vec::new()
        };
        self.edit_cells(CellRange::between((row, column), (row, column)), |look| {
            look.runs = runs.clone()
        });
    }

    /// Changes how cells look. Cells that look like the design again are
    /// not kept.
    pub fn edit_cells(&mut self, range: CellRange, change: impl Fn(&mut CellLook)) {
        for at in range.each() {
            let look = self.table.cells.entry(at).or_default();
            change(look);
            if *look == CellLook::default() {
                self.table.cells.remove(&at);
            }
        }
    }

    /// The line along a side of a cell: its own, or the design's.
    pub fn edge_of(
        &self,
        rows: &[Vec<String>],
        (row, column): (usize, usize),
        side: Side,
    ) -> Option<Edge> {
        let (high, wide) = DataBox::shape_of(rows);
        let edge = match side {
            Side::Top => self.edge_between(false, row, column, (high, wide)),
            Side::Bottom => self.edge_between(false, row + 1, column, (high, wide)),
            Side::Left => self.edge_between(true, column, row, (high, wide)),
            Side::Right => self.edge_between(true, column + 1, row, (high, wide)),
        };
        edge.filter(|e| e.width > 0.0)
    }

    /// The line above row `at` in column `along`, or, when `upright`, left
    /// of column `at` in row `along`.
    fn edge_between(
        &self,
        upright: bool,
        at: usize,
        along: usize,
        (high, wide): (usize, usize),
    ) -> Option<Edge> {
        let cell = |at: usize| if upright { (along, at) } else { (at, along) };
        let (before, after) = if upright {
            (Side::Right, Side::Left)
        } else {
            (Side::Bottom, Side::Top)
        };
        let own = |at: usize, side: Side| self.table.cells.get(&cell(at))?.edges[side as usize];
        let count = if upright { wide } else { high };
        (at < count)
            .then(|| own(at, after))
            .flatten()
            .or_else(|| at.checked_sub(1).and_then(|at| own(at, before)))
            .or_else(|| self.base_edge(upright, at, count))
    }

    /// Sets the line along one side of a cell. `None` goes back to the
    /// design's.
    pub fn set_edge(&mut self, (row, column): (usize, usize), side: Side, edge: Option<Edge>) {
        let (high, wide) = DataBox::shape_of(&self.rows);
        let beside = match side {
            Side::Top => row.checked_sub(1).map(|r| (r, column, Side::Bottom)),
            Side::Left => column.checked_sub(1).map(|c| (row, c, Side::Right)),
            Side::Bottom => (row + 1 < high).then_some((row + 1, column, Side::Top)),
            Side::Right => (column + 1 < wide).then_some((row, column + 1, Side::Left)),
        };
        // The cell on the other side of the line has the same one.
        for (r, c, side) in std::iter::once((row, column, side)).chain(beside) {
            self.edit_cells(CellRange::between((r, c), (r, c)), |look| {
                look.edges[side as usize] = edge
            });
        }
    }

    /// Draws a table at `b`.
    pub(crate) fn table(&self, rows: &[Vec<String>], b: Rect, aspect: f32, out: &mut Vec<Element>) {
        let (high, wide) = DataBox::shape_of(rows);
        let places = self.cell_places(rows, b, aspect);
        let solid = |rect: Rect, color: Color| {
            Element::new(
                ElementKind::Shape(Shape::filled(ShapeKind::Rectangle, color)),
                rect,
            )
        };
        // Cells beside each other with the same color are one shape, so
        // that nothing shows between them.
        let mut strips: Vec<(CellRange, Rect, Color)> = Vec::new();
        for place in &places {
            let (r, c) = (place.range.rows.0, place.range.columns.0);
            let own = self.table.cells.get(&(r, c)).and_then(|l| l.fill);
            let Some(fill) = own.or(self.base(r, c, high).fill).filter(|f| f.a > 0) else {
                continue;
            };
            match strips.last_mut() {
                Some((range, rect, color))
                    if *color == fill
                        && range.rows == place.range.rows
                        && range.columns.1 + 1 == c =>
                {
                    range.columns.1 = place.range.columns.1;
                    rect.width = place.bounds.x + place.bounds.width - rect.x;
                }
                _ => strips.push((place.range, place.bounds, fill)),
            }
        }
        out.extend(strips.into_iter().map(|(_, rect, fill)| solid(rect, fill)));

        let mut xs = vec![b.x];
        for share in self.column_shares(rows) {
            xs.push(xs[xs.len() - 1] + share * b.width);
        }
        let mut ys = vec![b.y];
        for share in self.row_shares(rows) {
            ys.push(ys[ys.len() - 1] + share * b.height);
        }
        for upright in [false, true] {
            let (across, along) = if upright { (wide, high) } else { (high, wide) };
            for at in 0..=across {
                let mut open: Option<(usize, Edge)> = None;
                for n in 0..=along {
                    // Not through merged cells.
                    let inside = at > 0 && n < along && at < across && {
                        let (r, c) = if upright { (n, at) } else { (at, n) };
                        let (pr, pc) = if upright { (n, at - 1) } else { (at - 1, n) };
                        self.merged_at(r, c).is_some_and(|m| m.has(pr, pc))
                    };
                    let edge = (n < along && !inside)
                        .then(|| self.edge_between(upright, at, n, (high, wide)))
                        .flatten()
                        .filter(|e| e.width > 0.0 && e.color.a > 0);
                    if open.map(|(_, e)| e) == edge {
                        continue;
                    }
                    if let Some((from, e)) = open {
                        let (half_x, half_y) = (e.width / 2.0 / aspect, e.width / 2.0);
                        // Corners are closed.
                        let rect = if upright {
                            Rect::new(
                                xs[at] - half_x,
                                ys[from] - half_y,
                                half_x * 2.0,
                                ys[n] - ys[from] + half_y * 2.0,
                            )
                        } else {
                            Rect::new(
                                xs[from] - half_x,
                                ys[at] - half_y,
                                xs[n] - xs[from] + half_x * 2.0,
                                half_y * 2.0,
                            )
                        };
                        out.push(solid(rect, e.color));
                    }
                    open = edge.map(|e| (n, e));
                }
            }
        }

        for place in places {
            let words = self.cell_words(rows, place.range.rows.0, place.range.columns.0);
            if !words.text().is_empty() {
                out.push(Element::new(ElementKind::Text(words), place.inside));
            }
        }
    }

    // Rows and columns.

    /// Adds an empty row (or a column, when `column`) before `at`, that
    /// looks like the one at `like`. Rows keep the size they had against
    /// each other.
    pub fn insert_line(&mut self, column: bool, at: usize, like: usize) {
        let (high, wide) = DataBox::shape_of(&self.rows);
        let at = at.min(if column { wide } else { high });
        if column {
            for row in &mut self.rows {
                row.resize(wide, String::new());
                row.insert(at, String::new());
            }
        } else {
            self.rows.insert(at, vec![String::new(); wide]);
        }
        let look = &mut self.table;
        let sizes = if column {
            &mut look.widths
        } else {
            &mut look.heights
        };
        if let Some(size) = sizes.get(like).copied() {
            sizes.insert(at.min(sizes.len()), size);
        }
        let mut cells = BTreeMap::new();
        for ((r, c), cell) in std::mem::take(&mut look.cells) {
            let line = if column { c } else { r };
            let key = |line| if column { (r, line) } else { (line, c) };
            if line == like {
                let copy = CellLook {
                    runs: Vec::new(),
                    ..cell.clone()
                };
                cells.insert(key(at), copy);
            }
            cells.insert(key(if line >= at { line + 1 } else { line }), cell);
        }
        look.cells = cells;
        for merged in &mut look.merged {
            let span = if column {
                &mut merged.columns
            } else {
                &mut merged.rows
            };
            if span.0 >= at {
                span.0 += 1;
            }
            if span.1 >= at {
                span.1 += 1;
            }
        }
    }

    /// Takes out rows (or columns) `from` to `to`. The last one stays.
    pub fn remove_lines(&mut self, column: bool, (from, to): (usize, usize)) {
        for at in (from..=to).rev() {
            let (high, wide) = DataBox::shape_of(&self.rows);
            let count = if column { wide } else { high };
            if count <= 1 || at >= count {
                continue;
            }
            if column {
                for row in &mut self.rows {
                    if at < row.len() {
                        row.remove(at);
                    }
                }
            } else {
                self.rows.remove(at);
            }
            let look = &mut self.table;
            let sizes = if column {
                &mut look.widths
            } else {
                &mut look.heights
            };
            if at < sizes.len() {
                sizes.remove(at);
            }
            look.cells = std::mem::take(&mut look.cells)
                .into_iter()
                .filter_map(|((r, c), cell)| {
                    let line = if column { c } else { r };
                    let line = match line.cmp(&at) {
                        std::cmp::Ordering::Less => line,
                        std::cmp::Ordering::Equal => return None,
                        std::cmp::Ordering::Greater => line - 1,
                    };
                    Some((if column { (r, line) } else { (line, c) }, cell))
                })
                .collect();
            look.merged.retain_mut(|merged| {
                let span = if column {
                    &mut merged.columns
                } else {
                    &mut merged.rows
                };
                if span.0 == at && span.1 == at {
                    return false;
                }
                if span.0 > at {
                    span.0 -= 1;
                }
                if span.1 >= at {
                    span.1 -= 1;
                }
                !merged.is_one()
            });
        }
    }

    /// Moves the line after row (or column) `line` by `by`, a share of the
    /// table. The two beside it take from each other.
    pub fn move_line(&mut self, rows: &[Vec<String>], column: bool, line: usize, by: f32) {
        let mut sizes = if column {
            self.column_shares(rows)
        } else {
            self.row_shares(rows)
        };
        if line + 1 >= sizes.len() {
            return;
        }
        let both = sizes[line] + sizes[line + 1];
        let least = (LEAST / sizes.len() as f32).min(both / 2.0);
        sizes[line] = (sizes[line] + by).clamp(least, both - least);
        sizes[line + 1] = both - sizes[line];
        if column {
            self.table.widths = sizes;
        } else {
            self.table.heights = sizes;
        }
    }

    /// Makes rows (or columns) `from` to `to` the same size.
    pub fn even_lines(&mut self, rows: &[Vec<String>], column: bool, (from, to): (usize, usize)) {
        let mut sizes = if column {
            self.column_shares(rows)
        } else {
            self.row_shares(rows)
        };
        let to = to.min(sizes.len() - 1);
        if from > to {
            return;
        }
        let some = &mut sizes[from..=to];
        let each = some.iter().sum::<f32>() / some.len() as f32;
        some.fill(each);
        if column {
            self.table.widths = sizes;
        } else {
            self.table.heights = sizes;
        }
    }

    /// Makes cells one. The words of all of them end up in it.
    pub fn merge(&mut self, range: CellRange) {
        let range = self.whole_range(range);
        if range.is_one() {
            return;
        }
        let first = (range.rows.0, range.columns.0);
        let mut texts = Vec::new();
        for (r, c) in range.each() {
            if let Some(cell) = self.rows.get_mut(r).and_then(|row| row.get_mut(c)) {
                let text = std::mem::take(cell);
                if !text.trim().is_empty() {
                    texts.push(text);
                }
            }
        }
        if let Some(row) = self.rows.get_mut(first.0) {
            if row.len() <= first.1 {
                row.resize(first.1 + 1, String::new());
            }
            row[first.1] = texts.join("\n");
        }
        self.table.merged.retain(|m| !m.meets(&range));
        self.table.merged.push(range);
    }

    /// Makes merged cells separate again.
    pub fn split(&mut self, range: CellRange) {
        self.table.merged.retain(|m| !m.meets(&range));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(rows: &[&[&str]]) -> DataBox {
        DataBox {
            rows: rows
                .iter()
                .map(|r| r.iter().map(|c| c.to_string()).collect())
                .collect(),
            ..DataBox::default()
        }
    }

    fn drawn(d: &DataBox) -> Vec<Element> {
        d.parts(&d.rows, Rect::FULL, 0.0, 1.0)
    }

    fn says(d: &DataBox) -> Vec<String> {
        drawn(d).iter().filter_map(Element::words).collect()
    }

    fn cell(r: usize, c: usize) -> CellRange {
        CellRange::between((r, c), (r, c))
    }

    #[test]
    fn fitting_a_column_leaves_the_others_as_they_are() {
        let mut data = DataBox::default();
        let rows = data.rows.clone();
        data.table.widths = vec![0.5, 0.3, 0.2];
        let b = Rect::new(0.1, 0.1, 0.6, 0.5);
        // Every letter a hundredth of the slide wide.
        let measure =
            |words: &TextBox, _: Option<f32>| (words.text().chars().count() as f32 * 0.01, 0.05);
        let all = data.fit_line(&rows, (true, 0), (b, 0.9), 1.0, measure);
        let widths: Vec<f32> = data.column_shares(&rows).iter().map(|s| s * all).collect();
        assert!((widths[1] - 0.18).abs() < 1e-4 && (widths[2] - 0.12).abs() < 1e-4);
        // "Spring" and the room beside it.
        assert!(widths[0] > 0.06 && widths[0] < 0.12, "{widths:?}");
        // Doing it again changes nothing.
        let again = Rect { width: all, ..b };
        let same = data.fit_line(&rows, (true, 0), (again, 0.9), 1.0, measure);
        assert!((same - all).abs() < 1e-4);
        // The words of the widest column don't push the table off the slide.
        let long = |_: &TextBox, _: Option<f32>| (3.0, 0.05);
        let most = data.fit_line(&rows, (true, 1), (again, 0.9), 1.0, long);
        assert!((most - 0.9).abs() < 1e-4);
    }

    #[test]
    fn merged_cells_are_one_and_say_everything() {
        let mut d = table(&[&["a", "b", "c"], &["d", "e", "f"]]);
        d.merge(CellRange::between((0, 1), (0, 0)));
        assert_eq!(says(&d), ["a\nb", "c", "d", "e", "f"]);
        let place = &d.cell_places(&d.rows, Rect::FULL, 1.0)[0];
        assert!((place.bounds.width - 2.0 / 3.0).abs() < 1e-4);
        // Choosing a part of them chooses them all.
        let whole = d.whole_range(CellRange::between((0, 1), (1, 1)));
        assert_eq!(whole, CellRange::between((0, 0), (1, 1)));
        d.split(cell(0, 1));
        assert_eq!(says(&d), ["a\nb", "c", "d", "e", "f"]);
        assert!(d.table.merged.is_empty());
    }

    #[test]
    fn looks_and_merged_cells_move_with_their_rows_and_columns() {
        let mut d = table(&[&["a", "b"], &["c", "d"], &["e", "f"]]);
        let red = Color::rgb(200, 0, 0);
        d.edit_cells(cell(1, 1), |l| l.fill = Some(red));
        d.merge(CellRange::between((1, 0), (2, 0)));
        d.table.heights = vec![0.5, 0.25, 0.25];
        d.insert_line(false, 1, 0);
        assert_eq!(d.rows[1], ["", ""]);
        assert_eq!(d.table.heights, [0.5, 0.5, 0.25, 0.25]);
        assert_eq!(d.table.cells[&(2, 1)].fill, Some(red));
        assert_eq!(d.table.merged, [CellRange::between((2, 0), (3, 0))]);
        // In the middle of merged cells it becomes one of them.
        d.insert_line(false, 3, 2);
        assert_eq!(d.table.merged, [CellRange::between((2, 0), (4, 0))]);
        assert_eq!(d.table.cells[&(3, 1)].fill, Some(red));
        d.insert_line(true, 0, 0);
        assert_eq!(d.table.merged, [CellRange::between((2, 1), (4, 1))]);
        d.remove_lines(true, (0, 0));
        d.remove_lines(false, (1, 3));
        assert_eq!(d.rows.len(), 2);
        assert!(d.table.merged.is_empty());
        assert!(d.table.cells.is_empty());
        // One row stays.
        d.remove_lines(false, (0, 5));
        assert_eq!(d.rows.len(), 1);
    }

    #[test]
    fn lines_move_and_stay_inside() {
        let mut d = table(&[&["a", "b"], &["c", "d"]]);
        let rows = d.rows.clone();
        d.move_line(&rows, true, 0, 0.25);
        assert_eq!(d.table.widths, [0.75, 0.25]);
        d.move_line(&rows, true, 0, 9.0);
        assert!(d.table.widths[1] > 0.05);
        d.even_lines(&rows, true, (0, 1));
        assert_eq!(d.table.widths, [0.5, 0.5]);
        d.move_line(&rows, false, 1, 0.2);
        assert!(d.table.heights.is_empty());
    }

    #[test]
    fn a_line_belongs_to_both_cells_and_not_through_merged_ones() {
        let mut d = table(&[&["a", "b"], &["c", "d"]]);
        d.table.design = TableDesign::Plain;
        let count = |d: &DataBox| {
            let shapes = drawn(d).into_iter().filter(|e| e.words().is_none());
            shapes.count()
        };
        assert_eq!(count(&d), 0);
        let red = Edge {
            color: Color::rgb(200, 0, 0),
            width: 0.01,
        };
        d.set_edge((0, 0), Side::Bottom, Some(red));
        assert_eq!(d.edge_of(&d.rows, (1, 0), Side::Top), Some(red));
        assert_eq!(count(&d), 1);
        // Two beside each other are one line.
        d.set_edge((1, 1), Side::Top, Some(red));
        assert_eq!(count(&d), 1);
        d.set_edge((1, 0), Side::Top, Some(Edge::NONE));
        assert_eq!(d.edge_of(&d.rows, (0, 0), Side::Bottom), None);
        d.merge(CellRange::between((0, 1), (1, 1)));
        assert_eq!(count(&d), 0);
        // A grid: three lines each way, one of them in two without the part
        // in the merged cells.
        d.table.cells.clear();
        d.table.design = TableDesign::Grid;
        d.table.banded = false;
        d.heading = false;
        assert_eq!(count(&d), 6);
    }

    #[test]
    fn parts_of_a_cell_keep_their_format() {
        let mut d = table(&[&["Name", "Doors open"], &["x", "1"]]);
        let mut words = d.cell_words(&d.rows, 0, 1);
        assert_eq!(words.style.align, HAlign::Right);
        assert!(words.style.bold);
        words.format_range(0, 5, |f| f.italic = Some(true));
        d.set_cell_words(0, 1, &words);
        assert_eq!(d.cell_words(&d.rows, 0, 1).runs.len(), 2);
        // Another text, for example from a file, has no part of it.
        d.rows[0][1] = "Closed".into();
        assert_eq!(d.cell_words(&d.rows, 0, 1).runs.len(), 1);
        d.edit_cells(cell(1, 0), |l| {
            l.words.bold = Some(true);
            l.align = Some(HAlign::Center);
        });
        let words = d.cell_words(&d.rows, 1, 0);
        assert!(words.style.bold && words.style.align == HAlign::Center);
    }
}
