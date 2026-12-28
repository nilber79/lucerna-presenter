//! Tables in the designer, as other programs have them: cells are selected
//! and typed in right on the slide, the lines between them are dragged, and
//! the Table tab of the ribbon has the rest.

use crate::language::{t, tf, tr};
use gpui::{
    AnyElement, App, ClipboardItem, Context, CursorStyle, Div, ElementId, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Point, Window, div, prelude::*, px,
};
use lucerna_core::{
    CellLook, CellPlace, CellRange, Color, DataBox, DataLook, Edge, Element, ElementKind, HAlign,
    Rect, RunFormat, Side, Slide, TableDesign, TableLook, TextBox, TextStyle, VAlign,
    cells_from_text,
};

use crate::{
    guides::FULL,
    operator::OperatorWindow,
    present::tooltip_view,
    sheets::{self, MOST_COLUMNS, MOST_ROWS},
    slide,
    slide_editor::{HexTarget, turned_by},
    text_edit::EditorEvent,
    theme,
    toolbar::{menu_tool, tool, tools},
    ui::{choice, switch},
};

/// Cells selected in a table on the slide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CellPick {
    /// The table, by its place on the slide.
    pub element: usize,
    /// Where the selection started: the cell that is typed in.
    pub from: (usize, usize),
    /// Where it ends.
    pub to: (usize, usize),
}

/// A line between two rows or columns being dragged.
pub(crate) struct LineDrag {
    element: usize,
    column: bool,
    line: usize,
    start: Point<Pixels>,
    /// The table as it was.
    before: DataBox,
    item: lucerna_core::Item,
    moved: bool,
}

/// What new lines around cells look like.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pen {
    pub color: Color,
    /// In pixels of a slide 1080 high.
    pub width: f32,
}

impl Default for Pen {
    fn default() -> Self {
        Pen {
            color: Color::WHITE,
            width: 3.0,
        }
    }
}

impl Pen {
    fn edge(self) -> Edge {
        Edge {
            color: self.color,
            width: self.width / FULL.1,
        }
    }
}

/// Which lines of the selected cells a choice in the Borders menu is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lines {
    All,
    Outside,
    Inside,
    One(Side),
}

const SIDES: [Side; 4] = [Side::Top, Side::Right, Side::Bottom, Side::Left];

const DESIGNS: [(TableDesign, &str); 6] = [
    (TableDesign::Shaded, tr!("Shaded")),
    (TableDesign::Tinted, tr!("Tinted")),
    (TableDesign::Grid, tr!("Grid")),
    (TableDesign::Lines, tr!("Lines")),
    (TableDesign::Light, tr!("Light")),
    (TableDesign::Plain, tr!("Plain")),
];

/// The table in an element, when it is one and not a chart.
pub(crate) fn table_in(element: &Element) -> Option<&DataBox> {
    match &element.kind {
        ElementKind::Data(data) if data.look == DataLook::Table => Some(data),
        _ => None,
    }
}

fn data_mut(element: &mut Element) -> Option<&mut DataBox> {
    match &mut element.kind {
        ElementKind::Data(data) => Some(data),
        _ => None,
    }
}

/// Whether `side` of the cells of `place` is at the edge of `range`.
fn at_edge(place: CellRange, range: CellRange, side: Side) -> bool {
    match side {
        Side::Top => place.rows.0 == range.rows.0,
        Side::Bottom => place.rows.1 == range.rows.1,
        Side::Left => place.columns.0 == range.columns.0,
        Side::Right => place.columns.1 == range.columns.1,
    }
}

/// Sets the lines `which` of the cells in `range`.
fn draw_lines(data: &mut DataBox, range: CellRange, which: Lines, edge: Option<Edge>) {
    for (r, c) in range.each() {
        let cell = CellRange::between((r, c), (r, c));
        for side in SIDES {
            let outer = at_edge(cell, range, side);
            let wanted = match which {
                Lines::All => true,
                Lines::Outside => outer,
                Lines::Inside => !outer,
                Lines::One(one) => side == one && outer,
            };
            if wanted {
                data.set_edge((r, c), side, edge);
            }
        }
    }
}

/// Gives cells the format that `part` sets: their words, and the pieces of
/// them that have a format of their own.
pub(crate) fn format_cells(
    data: &mut DataBox,
    range: Option<CellRange>,
    whole: impl Fn(&mut TextStyle),
    part: impl Fn(&mut RunFormat, &TextStyle),
) {
    let style = data.style.clone();
    let change = |look: &mut CellLook| {
        part(&mut look.words, &style);
        for run in &mut look.runs {
            part(&mut run.format, &style);
        }
        if look.runs.iter().all(|r| r.format == look.words) {
            look.runs.clear();
        }
    };
    if let Some(range) = range {
        return data.edit_cells(range, change);
    }
    whole(&mut data.style);
    if data.look != DataLook::Table {
        return;
    }
    // The design colors words and makes some bold; what is chosen for the
    // whole table goes for those too.
    let mut asked = RunFormat::default();
    part(&mut asked, &style);
    if asked.color.is_some() || asked.bold.is_some() {
        let (high, wide) = DataBox::shape_of(&sheets::rows(data));
        data.edit_cells(CellRange::between((0, 0), (high - 1, wide - 1)), change);
    } else {
        let own: Vec<_> = data.table.cells.keys().copied().collect();
        for at in own {
            data.edit_cells(CellRange::between(at, at), change);
        }
    }
}

/// What the color of a table is in its design.
fn color_says(look: &TableLook) -> &'static str {
    match look.design {
        TableDesign::Tinted => t("Color of the heading row and, lighter, the other rows"),
        TableDesign::Lines => t("Color of the heading\u{2019}s words and the line below it"),
        TableDesign::Plain => t("Color of the design (this one has none)"),
        _ => t("Color of the heading row"),
    }
}

impl OperatorWindow {
    /// The selected table and its place on the slide.
    fn picked_table(&self, cx: &App) -> Option<(usize, Element)> {
        let [index] = self.picked(cx)[..] else {
            return None;
        };
        let element = self.design_slide(cx)?.elements.get(index)?.clone();
        table_in(&element)?;
        Some((index, element))
    }

    /// The cells selected in the selected table, with all of the merged
    /// cells among them.
    pub(crate) fn picked_cells(&self, cx: &App) -> Option<(usize, CellRange)> {
        let pick = self.design.as_ref()?.cells?;
        let (index, element) = self.picked_table(cx).filter(|(i, _)| *i == pick.element)?;
        let data = table_in(&element)?;
        let (high, wide) = DataBox::shape_of(&sheets::rows(data));
        let inside = |(r, c): (usize, usize)| (r.min(high - 1), c.min(wide - 1));
        let range = CellRange::between(inside(pick.from), inside(pick.to));
        Some((index, data.whole_range(range)))
    }

    /// The cell whose words are being typed, or the only one selected.
    pub(crate) fn one_cell(&self, cx: &App) -> Option<(usize, (usize, usize))> {
        let (index, range) = self.picked_cells(cx)?;
        let pick = self.design.as_ref()?.cells?;
        (pick.from == pick.to).then_some((index, (range.rows.0, range.columns.0)))
    }

    /// The words of the selected text box, or of the cell that is selected
    /// or typed in.
    pub(crate) fn words_in(&self, element: &Element, cx: &App) -> Option<TextBox> {
        if let Some(text) = element.text_box() {
            return Some(text.clone());
        }
        let data = table_in(element)?;
        let (_, (row, column)) = self.one_cell(cx)?;
        Some(data.cell_words(&sheets::rows(data), row, column))
    }

    /// How the words of the selected cells look (the first one's), or of
    /// the whole table or chart.
    pub(crate) fn data_look(&self, element: &Element, cx: &App) -> Option<TextStyle> {
        let ElementKind::Data(data) = &element.kind else {
            return None;
        };
        let cell = table_in(element).and_then(|_| self.picked_cells(cx));
        Some(match cell {
            Some((_, range)) => {
                let (row, column) = (range.rows.0, range.columns.0);
                let words = data.cell_words(&sheets::rows(data), row, column);
                self.chosen_look(&words, cx)
            }
            None => {
                // The whole table shows the format its cells share.
                let mut style = data.style.clone();
                if let Some(look) = data.table.cells.get(&(1, 0)) {
                    style.bold = look.words.bold.unwrap_or(style.bold);
                    style.color = look.words.color.unwrap_or(style.color);
                }
                style
            }
        })
    }

    /// Changes the words of a cell.
    pub(crate) fn edit_cell_words(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut TextBox),
    ) {
        let Some((_, (row, column))) = self.one_cell(cx) else {
            return;
        };
        self.edit_data(cx, |d| {
            if d.file.is_empty() {
                let mut words = d.cell_words(&d.rows, row, column);
                change(&mut words);
                d.set_cell_words(row, column, &words);
            }
        });
    }

    /// Places the words of the selected cells, or of all cells.
    pub(crate) fn align_cells(
        &mut self,
        across: Option<HAlign>,
        up_down: Option<VAlign>,
        cx: &mut Context<Self>,
    ) {
        self.edit_picked_cells(cx, |data, range| {
            data.edit_cells(range, |look| {
                look.align = across.or(look.align);
                look.valign = up_down.or(look.valign);
            })
        });
    }

    /// Changes the table with the range of the selected cells: all of them
    /// when the table itself is selected.
    fn edit_picked_cells(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut DataBox, CellRange),
    ) {
        let range = self.picked_cells(cx).map(|(_, range)| range);
        self.edit_data(cx, |d| {
            let (high, wide) = DataBox::shape_of(&sheets::rows(d));
            let all = CellRange::between((0, 0), (high - 1, wide - 1));
            change(d, range.unwrap_or(all));
        });
    }

    /// The cell at a place in the window.
    pub(crate) fn cell_at(&self, element: &Element, at: Point<Pixels>) -> Option<(usize, usize)> {
        let data = table_in(element)?;
        let canvas = self.design.as_ref()?.canvas_bounds();
        let (width, height) = (f32::from(canvas.size.width), f32::from(canvas.size.height));
        let b = element.bounds;
        let middle = (b.x + b.width / 2.0, b.y + b.height / 2.0);
        let from = at - canvas.origin;
        let (x, y) = turned_by(
            (
                f32::from(from.x) - middle.0 * width,
                f32::from(from.y) - middle.1 * height,
            ),
            -element.turn,
        );
        let (x, y) = (middle.0 + x / width, middle.1 + y / height);
        let places = data.cell_places(&sheets::rows(data), b, slide::ASPECT);
        let near = |p: &CellPlace| {
            let beside = |at: f32, from: f32, size: f32| (from - at).max(at - from - size).max(0.0);
            beside(x, p.bounds.x, p.bounds.width) + beside(y, p.bounds.y, p.bounds.height)
        };
        places
            .iter()
            .min_by(|a, b| near(a).total_cmp(&near(b)))
            .map(|p| (p.range.rows.0, p.range.columns.0))
    }

    /// Selects a cell of table `index` and starts typing in it: at `click`,
    /// or over all of its words. Cells from a file are only selected.
    pub(crate) fn open_cell(
        &mut self,
        index: usize,
        cell: (usize, usize),
        click: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        self.commit_typing(cx);
        let element = self
            .design_slide(cx)
            .and_then(|s| s.elements.get(index).cloned());
        let Some(data) = element.as_ref().and_then(table_in) else {
            return;
        };
        let words = data.cell_words(&data.rows, cell.0, cell.1).text();
        let typed = data.file.is_empty();
        let Some(design) = self.design.as_mut() else {
            return;
        };
        design.selected = Some(index);
        design.also.clear();
        design.chosen = None;
        design.variables = None;
        design.cells = Some(CellPick {
            element: index,
            from: cell,
            to: cell,
        });
        design.editing_words = typed.then_some(index);
        design.typed_long = words.len();
        self.design_words.update(cx, |e, cx| {
            e.in_table = true;
            e.set_text(&words, cx);
            e.begin_at(click, cx);
        });
        cx.notify();
    }

    /// A click in a table: on the cell there.
    pub(crate) fn click_cell(
        &mut self,
        index: usize,
        click: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let element = self
            .design_slide(cx)
            .and_then(|s| s.elements.get(index).cloned());
        let Some(element) = element else {
            return;
        };
        let cell = click.and_then(|at| self.cell_at(&element, at));
        self.open_cell(index, cell.unwrap_or_default(), click, cx);
        let typing = self
            .design
            .as_ref()
            .is_some_and(|d| d.editing_words.is_some());
        let handle = if typing {
            gpui::Focusable::focus_handle(self.design_words.read(cx), cx)
        } else {
            self.focus.clone()
        };
        window.focus(&handle, cx);
    }

    /// Tab in a cell: on to the next one, or the one before. After the last
    /// cell comes a new row.
    pub(crate) fn next_cell(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let Some((index, (row, column))) = self.one_cell(cx) else {
            return;
        };
        let element = self
            .design_slide(cx)
            .and_then(|s| s.elements.get(index).cloned());
        let Some(data) = element.as_ref().and_then(table_in) else {
            return;
        };
        let rows = sheets::rows(data);
        let places = data.cell_places(&rows, Rect::FULL, 1.0);
        let firsts: Vec<_> = places
            .iter()
            .map(|p| (p.range.rows.0, p.range.columns.0))
            .collect();
        let now = firsts.iter().position(|c| *c == (row, column)).unwrap_or(0);
        let next = if forward {
            firsts.get(now + 1).copied()
        } else {
            Some(firsts[now.saturating_sub(1)])
        };
        match next {
            Some(cell) => self.open_cell(index, cell, None, cx),
            None if rows.len() < MOST_ROWS && data.file.is_empty() => {
                self.insert_lines(false, true, cx);
                self.open_cell(index, (rows.len(), 0), None, cx);
            }
            None => self.open_cell(index, (row, column), None, cx),
        }
    }

    /// Enter in a cell: on to the one below, if there is one.
    fn cell_below(&mut self, cx: &mut Context<Self>) {
        let Some((index, range)) = self.picked_cells(cx) else {
            return;
        };
        let Some((_, element)) = self.picked_table(cx) else {
            return;
        };
        let rows = table_in(&element).map(sheets::rows).unwrap_or_default();
        if range.rows.1 + 1 < DataBox::shape_of(&rows).0 {
            self.open_cell(index, (range.rows.1 + 1, range.columns.0), None, cx);
        }
    }

    /// Moves the selection from cell to cell. False when no cell is
    /// selected.
    pub(crate) fn step_cell(&mut self, across: i32, down: i32, cx: &mut Context<Self>) -> bool {
        let Some((index, range)) = self.picked_cells(cx) else {
            return false;
        };
        let Some((_, element)) = self.picked_table(cx) else {
            return false;
        };
        let rows = table_in(&element).map(sheets::rows).unwrap_or_default();
        let (high, wide) = DataBox::shape_of(&rows);
        let step = |(from, to): (usize, usize), by: i32, count: usize| match by {
            1.. => (to + 1).min(count - 1),
            0 => from,
            _ => from.saturating_sub(1),
        };
        let cell = (
            step(range.rows, down, high),
            step(range.columns, across, wide),
        );
        if let Some(design) = self.design.as_mut() {
            design.cells = Some(CellPick {
                element: index,
                from: cell,
                to: cell,
            });
        }
        cx.notify();
        true
    }

    /// Selects the cells from the first one to the one at `at`.
    fn reach_cell(
        &mut self,
        element: &Element,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cell) = self.cell_at(element, at) else {
            return;
        };
        let Some(pick) = self.design.as_ref().and_then(|d| d.cells) else {
            return;
        };
        if pick.to == cell {
            return;
        }
        self.commit_typing(cx);
        if let Some(design) = self.design.as_mut() {
            design.editing_words = None;
            design.chosen = None;
            design.variables = None;
            design.cells = Some(CellPick { to: cell, ..pick });
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Takes the words out of the selected cells. False when none are.
    pub(crate) fn empty_cells(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((_, range)) = self.picked_cells(cx) else {
            return false;
        };
        self.edit_data(cx, |d| {
            if d.file.is_empty() {
                for (r, c) in range.each() {
                    d.set_cell_words(r, c, &TextBox::plain(""));
                }
            }
        });
        true
    }

    /// Copies the words of the selected cells, as spreadsheets do.
    pub(crate) fn copy_cells(&mut self, cx: &mut Context<Self>) -> bool {
        let (Some((_, range)), Some((_, element))) = (self.picked_cells(cx), self.picked_table(cx))
        else {
            return false;
        };
        let rows = table_in(&element).map(sheets::rows).unwrap_or_default();
        let quoted = |text: &str| {
            if text.contains(['\t', '\n', '"']) {
                format!("\"{}\"", text.replace('"', "\"\""))
            } else {
                text.to_string()
            }
        };
        let lines: Vec<String> = (range.rows.0..=range.rows.1)
            .map(|r| {
                let cell = |c| rows.get(r).and_then(|row| row.get(c));
                (range.columns.0..=range.columns.1)
                    .map(|c| quoted(cell(c).map_or("", String::as_str)))
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect();
        cx.write_to_clipboard(ClipboardItem::new_string(lines.join("\n")));
        true
    }

    /// Puts copied cells in the table, from the first selected cell on.
    /// The table grows when they don't fit. False when `text` isn't cells
    /// or no cell is selected.
    pub(crate) fn paste_in_cells(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let Some((index, range)) = self.picked_cells(cx) else {
            return false;
        };
        let typing = self
            .design
            .as_ref()
            .is_some_and(|d| d.editing_words.is_some());
        if typing && !text.contains('\t') {
            return false;
        }
        let pasted = if text.contains('\t') {
            cells_from_text(text)
        } else {
            vec![vec![text.trim_end().to_string()]]
        };
        self.edit_data(cx, |d| {
            if !d.file.is_empty() {
                return;
            }
            for (r, row) in pasted.iter().enumerate() {
                for (c, cell) in row.iter().enumerate() {
                    let (r, c) = (range.rows.0 + r, range.columns.0 + c);
                    if r >= MOST_ROWS || c >= MOST_COLUMNS {
                        continue;
                    }
                    let (high, wide) = DataBox::shape_of(&d.rows);
                    if r >= high {
                        d.insert_line(false, high, high - 1);
                    }
                    if c >= wide {
                        d.insert_line(true, wide, wide - 1);
                    }
                    d.set_cell_words(r, c, &TextBox::plain(cell.as_str()));
                }
            }
        });
        if typing {
            // Typing goes on in the first of them.
            if let Some(design) = self.design.as_mut() {
                design.editing_words = None;
            }
            self.open_cell(index, (range.rows.0, range.columns.0), None, cx);
        }
        true
    }

    /// Changes the table and goes on typing in the cell that was typed in,
    /// if one was: its words may be elsewhere now.
    pub(crate) fn and_go_on(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        let typing = self
            .design
            .as_ref()
            .is_some_and(|d| d.editing_words.is_some());
        self.commit_typing(cx);
        change(self, cx);
        if typing && let Some((index, cell)) = self.one_cell(cx) {
            // What was typed is in the table, and the editor's words are not
            // this cell's any more.
            if let Some(design) = self.design.as_mut() {
                design.editing_words = None;
            }
            self.open_cell(index, cell, None, cx);
            self.design_words.update(cx, |e, cx| e.cursor_to_end(cx));
        }
    }

    // Rows, columns and lines.

    /// Adds a row or column before or after the selected cells.
    pub(crate) fn insert_lines(&mut self, column: bool, after: bool, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let range = self.picked_cells(cx).map(|(_, range)| range);
        self.edit_selected(cx, |e| {
            let b = e.bounds;
            let Some(d) = data_mut(e).filter(|d| d.file.is_empty()) else {
                return;
            };
            let (high, wide) = DataBox::shape_of(&d.rows);
            let count = if column { wide } else { high };
            if count >= if column { MOST_COLUMNS } else { MOST_ROWS } {
                return;
            }
            let (from, to) = match range {
                Some(r) if column => r.columns,
                Some(r) => r.rows,
                None => (0, count - 1),
            };
            let like = if after { to } else { from };
            // The rows keep their height while the slide has room.
            let taller = b.height * (1.0 + d.row_shares(&d.rows)[like.min(high - 1)]);
            d.insert_line(column, if after { to + 1 } else { from }, like);
            if !column && b.y + taller <= 1.0 {
                e.bounds.height = taller;
            }
        });
        // The same cells stay selected.
        if !after && let Some(pick) = self.design.as_mut().and_then(|d| d.cells.as_mut()) {
            for at in [&mut pick.from, &mut pick.to] {
                if column {
                    at.1 += 1;
                } else {
                    at.0 += 1;
                }
            }
        }
    }

    /// Takes out the rows or columns of the selected cells.
    pub(crate) fn remove_picked_lines(&mut self, column: bool, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let Some((_, range)) = self.picked_cells(cx) else {
            return;
        };
        self.edit_selected(cx, |e| {
            let height = e.bounds.height;
            let Some(d) = data_mut(e).filter(|d| d.file.is_empty()) else {
                return;
            };
            let (high, _) = DataBox::shape_of(&d.rows);
            let lines = if column { range.columns } else { range.rows };
            let gone: f32 = d.row_shares(&d.rows)[lines.0..=lines.1.min(high - 1)]
                .iter()
                .sum();
            d.remove_lines(column, lines);
            if !column && gone < 0.999 {
                e.bounds.height = height * (1.0 - gone);
            }
        });
        if let Some(design) = self.design.as_mut() {
            let at = (range.rows.0, range.columns.0);
            design.cells = design.cells.map(|pick| CellPick {
                from: at,
                to: at,
                ..pick
            });
        }
        cx.notify();
    }

    /// Makes the column at the left of a line as wide as its words need, or
    /// the row above it as high.
    fn fit_line(&mut self, at: (bool, usize), window: &mut Window, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        if let Some(design) = self.design.as_mut() {
            design.line = None;
        }
        self.edit_selected(cx, |e| {
            let b = e.bounds;
            let Some(d) = data_mut(e) else {
                return;
            };
            let rows = sheets::rows(d);
            // Not past the edge of the slide, unless it is there already.
            let most = if at.0 {
                (1.0 - b.x).max(b.width)
            } else {
                (1.0 - b.y).max(b.height)
            };
            let size = d.fit_line(&rows, at, (b, most), slide::ASPECT, |words, width| {
                slide::words_size(words, width, window)
            });
            if at.0 {
                e.bounds.width = size;
            } else {
                e.bounds.height = size;
            }
        });
    }

    /// Sets how high the selected rows are, or how wide the columns, in
    /// pixels. The table grows or shrinks with them.
    fn size_lines(&mut self, column: bool, to: f32, cx: &mut Context<Self>) {
        let range = self.picked_cells(cx).map(|(_, range)| range);
        self.edit_selected(cx, |e| {
            let b = e.bounds;
            let Some(d) = data_mut(e) else {
                return;
            };
            let rows = sheets::rows(d);
            let (shares, size, full) = if column {
                (d.column_shares(&rows), b.width, FULL.0)
            } else {
                (d.row_shares(&rows), b.height, FULL.1)
            };
            let last = shares.len() - 1;
            let (from, until) = match range {
                Some(r) if column => r.columns,
                Some(r) => r.rows,
                None => (0, last),
            };
            let mut sizes: Vec<f32> = shares.iter().map(|s| s * size).collect();
            sizes[from.min(last)..=until.min(last)].fill((to / full).clamp(0.01, 1.0));
            let all: f32 = sizes.iter().sum();
            if column {
                d.table.widths = sizes;
                e.bounds.width = all;
            } else {
                d.table.heights = sizes;
                e.bounds.height = all;
            }
        });
    }

    fn start_line(
        &mut self,
        index: usize,
        (column, line): (bool, usize),
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.commit_typing(cx);
        let slide = self.design_slide(cx);
        let data = slide.and_then(|s| table_in(s.elements.get(index)?).cloned());
        let (Some(before), Some(item)) = (data, self.design_item(cx)) else {
            return;
        };
        if let Some(design) = self.design.as_mut() {
            design.line = Some(LineDrag {
                element: index,
                column,
                line,
                start: event.position,
                before,
                item,
                moved: false,
            });
        }
        cx.notify();
    }

    /// Follows the mouse with the line taken hold of. False without one.
    pub(crate) fn drag_line(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let slide = self.design_slide(cx);
        let Some(design) = self.design.as_mut() else {
            return false;
        };
        let canvas = design.canvas_bounds();
        let Some(drag) = design.line.as_mut() else {
            return false;
        };
        let Some(mut slide) = slide else {
            return true;
        };
        let Some(element) = slide.elements.get_mut(drag.element) else {
            return true;
        };
        let b = element.bounds;
        let by = position - drag.start;
        let (moved, size) = if drag.column {
            (f32::from(by.x), b.width * f32::from(canvas.size.width))
        } else {
            (f32::from(by.y), b.height * f32::from(canvas.size.height))
        };
        if !drag.moved && moved.abs() < 2.0 {
            return true;
        }
        let first = !std::mem::replace(&mut drag.moved, true);
        let mut data = drag.before.clone();
        let rows = sheets::rows(&data);
        data.move_line(&rows, drag.column, drag.line, moved / size.max(1.0));
        element.kind = ElementKind::Data(data);
        let (cursor, item) = (design.cursor, drag.item.clone());
        if first {
            design.undo.push((cursor, item));
            design.redo.clear();
        }
        self.work()
            .clone()
            .update(cx, |d, cx| d.set_slide(cursor, slide, cx));
        cx.notify();
        true
    }

    /// The color of lines, for new ones and those the cells have.
    pub(crate) fn pen_color(&mut self, color: Color, cx: &mut Context<Self>) {
        self.ui.pen.color = color;
        self.redraw_lines(cx);
    }

    /// Gives the lines around the selected cells the pen's look.
    fn redraw_lines(&mut self, cx: &mut Context<Self>) {
        let edge = self.ui.pen.edge();
        self.edit_picked_cells(cx, |d, range| {
            let rows = sheets::rows(d);
            for cell in range.each() {
                for side in SIDES {
                    if d.edge_of(&rows, cell, side).is_some() {
                        d.set_edge(cell, side, Some(edge));
                    }
                }
            }
        });
        cx.notify();
    }

    /// What is behind the selected cells.
    pub(crate) fn fill_cells(&mut self, color: Option<Color>, cx: &mut Context<Self>) {
        let none = Color {
            a: 0,
            ..Color::BLACK
        };
        self.edit_picked_cells(cx, |d, range| {
            d.edit_cells(range, |look| look.fill = Some(color.unwrap_or(none)))
        });
    }

    // On the canvas.

    /// What lies over the selected table: the selected cells, and the lines
    /// that can be dragged.
    pub(crate) fn table_overlay(
        &self,
        element: &Element,
        index: usize,
        canvas: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(data) = table_in(element) else {
            return Vec::new();
        };
        let (width, height) = (f32::from(canvas.width), f32::from(canvas.height));
        let rows = sheets::rows(data);
        let b = element.bounds;
        let mut out = Vec::new();
        let place = |r: Rect| {
            div()
                .absolute()
                .left(px(r.x * width))
                .top(px(r.y * height))
                .w(px(r.width * width))
                .h(px(r.height * height))
        };
        if let Some((_, range)) = self.picked_cells(cx) {
            let element_now = element.clone();
            let moving = element.clone();
            out.push(
                place(crate::slide_editor::reach(element))
                    .id("table-cells")
                    .cursor(CursorStyle::Arrow)
                    .capture_any_mouse_down(cx.listener(|this, _, _, _| {
                        if let Some(design) = this.design.as_mut() {
                            design.reaching = true;
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if e.modifiers.shift {
                                this.reach_cell(&element_now, e.position, window, cx);
                            } else {
                                this.click_cell(index, Some(e.position), window, cx);
                            }
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, window, cx| {
                        let Some(design) = this.design.as_mut() else {
                            return;
                        };
                        if e.pressed_button != Some(MouseButton::Left) {
                            design.reaching = false;
                        } else if design.reaching && design.line.is_none() {
                            this.reach_cell(&moving, e.position, window, cx);
                        }
                    }))
                    .into_any_element(),
            );
            let picked = data
                .cell_places(&rows, b, slide::ASPECT)
                .into_iter()
                .filter(|p| range.has(p.range.rows.0, p.range.columns.0))
                .map(|p| p.bounds)
                .reduce(|a, b| {
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    let right = (a.x + a.width).max(b.x + b.width);
                    let bottom = (a.y + a.height).max(b.y + b.height);
                    Rect::new(x, y, right - x, bottom - y)
                });
            if let Some(picked) = picked {
                if element.turn == 0.0 {
                    out.push(
                        place(picked)
                            .border_2()
                            .border_color(theme::preview_blue())
                            .when(self.one_cell(cx).is_none(), |d| {
                                d.bg(theme::preview_blue().opacity(0.25))
                            })
                            .into_any_element(),
                    );
                } else {
                    let mut turned = element.clone();
                    turned.bounds = picked.carried(b, element.turn, slide::ASPECT);
                    out.push(
                        crate::slide_editor::outline(&turned, canvas, theme::preview_blue())
                            .into_any_element(),
                    );
                }
            }
        }
        if element.turn != 0.0 || element.locked {
            return out;
        }
        const GRIP: f32 = 6.0;
        for column in [true, false] {
            let shares = if column {
                data.column_shares(&rows)
            } else {
                data.row_shares(&rows)
            };
            let mut at = 0.0;
            for (line, share) in shares[..shares.len() - 1].iter().enumerate() {
                at += share;
                let grip = div()
                    .id(ElementId::Name(
                        format!("table-line-{column}-{line}").into(),
                    ))
                    .absolute();
                let grip = if column {
                    grip.left(px((b.x + at * b.width) * width - GRIP / 2.0))
                        .top(px(b.y * height))
                        .w(px(GRIP))
                        .h(px(b.height * height))
                        .cursor(CursorStyle::ResizeColumn)
                } else {
                    grip.left(px(b.x * width))
                        .top(px((b.y + at * b.height) * height - GRIP / 2.0))
                        .w(px(b.width * width))
                        .h(px(GRIP))
                        .cursor(CursorStyle::ResizeRow)
                };
                out.push(
                    grip.hover(|s| s.bg(theme::preview_blue().opacity(0.6)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                window.focus(&this.focus, cx);
                                if e.click_count == 2 {
                                    return this.fit_line((column, line), window, cx);
                                }
                                this.start_line(index, (column, line), e, cx);
                            }),
                        )
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// The cell being typed in, as a text box on the slide.
    pub(crate) fn typed_cell(&self, element: &Element, cx: &App) -> Option<Element> {
        let data = table_in(element)?;
        let (_, (row, column)) = self.one_cell(cx)?;
        let place = data
            .cell_places(&data.rows, element.bounds, slide::ASPECT)
            .into_iter()
            .find(|p| p.range.has(row, column))?;
        let words = data.cell_words(&data.rows, row, column);
        let inside = place
            .inside
            .carried(element.bounds, element.turn, slide::ASPECT);
        let mut cell = Element::new(ElementKind::Text(words), inside);
        cell.set_turn(element.turn);
        Some(cell)
    }

    // The ribbon's tab.

    /// Whether the Table tab has something to work on.
    pub(crate) fn table_is_picked(&self, cx: &App) -> bool {
        self.picked_table(cx).is_some()
    }

    pub(crate) fn table_tab(&self, s: &Slide, cx: &mut Context<Self>) -> Vec<Div> {
        let picked = self.picked(cx);
        let Some((data, bounds)) = picked
            .first()
            .and_then(|i| s.elements.get(*i))
            .and_then(|e| Some((table_in(e)?.clone(), e.bounds)))
        else {
            return Vec::new();
        };
        vec![
            self.line_tools(&data, cx),
            self.option_tools(&data, cx),
            self.design_tools(&data, cx),
            self.cell_tools(&data, cx),
            self.size_tools(&data, bounds, cx),
        ]
    }

    fn line_tools(&self, data: &DataBox, cx: &mut Context<Self>) -> Div {
        let cells = self.picked_cells(cx).map(|(_, r)| r);
        let (high, wide) = DataBox::shape_of(&data.rows);
        let own = data.file.is_empty();
        let add = |id: &'static str, tip: &'static str, column: bool, after: bool| {
            let can = own
                && if column {
                    wide < MOST_COLUMNS
                } else {
                    high < MOST_ROWS
                };
            tool(id, id, tip, false, can).when(can, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.and_go_on(cx, |this, cx| this.insert_lines(column, after, cx))
                }))
            })
        };
        let some = own && cells.is_some();
        let take = |id: &'static str, tip: &'static str, column: bool, can: bool| {
            let can = can && some;
            let tip = if some {
                tip.to_string()
            } else {
                tf("{tip}: click in a cell first", &[&tip])
            };
            tool(id, id, tip, false, can).when(can, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.and_go_on(cx, |this, cx| this.remove_picked_lines(column, cx))
                }))
            })
        };
        let (join, split) = self.can_merge(data, cx);
        tools(
            t("Rows and columns"),
            div()
                .child(add("row-above", t("Insert a row above"), false, false))
                .child(add("row-below", t("Insert a row below"), false, true))
                .child(take("row-delete", t("Delete the row"), false, high > 1))
                .child(
                    tool(
                        "cells-merge",
                        "cells-merge",
                        if join {
                            t("Merge the selected cells")
                        } else {
                            t("Merge cells: drag over the cells first")
                        },
                        false,
                        join,
                    )
                    .when(join, |d| {
                        d.on_click(cx.listener(|this, _, _, cx| this.merge_picked(cx)))
                    }),
                ),
            div()
                .child(add(
                    "column-left",
                    t("Insert a column to the left"),
                    true,
                    false,
                ))
                .child(add(
                    "column-right",
                    t("Insert a column to the right"),
                    true,
                    true,
                ))
                .child(take(
                    "column-delete",
                    t("Delete the column"),
                    true,
                    wide > 1,
                ))
                .child(
                    tool(
                        "cells-split",
                        "cells-split",
                        t("Split merged cells"),
                        false,
                        split,
                    )
                    .when(split, |d| {
                        d.on_click(cx.listener(|this, _, _, cx| this.split_picked(cx)))
                    }),
                ),
        )
    }

    /// Whether the selected cells can be merged, and whether there are
    /// merged ones among them.
    pub(crate) fn can_merge(&self, data: &DataBox, cx: &App) -> (bool, bool) {
        let own = data.file.is_empty();
        let Some((_, cells)) = self.picked_cells(cx).filter(|_| own) else {
            return (false, false);
        };
        (
            !cells.is_one() && !data.table.merged.contains(&cells),
            cells.each().any(|(r, c)| data.merged_at(r, c).is_some()),
        )
    }

    pub(crate) fn merge_picked(&mut self, cx: &mut Context<Self>) {
        self.edit_picked_cells(cx, |d, range| d.merge(range));
        if let Some((_, range)) = self.picked_cells(cx)
            && let Some(pick) = self.design.as_mut().and_then(|d| d.cells.as_mut())
        {
            pick.from = (range.rows.0, range.columns.0);
            pick.to = pick.from;
        }
    }

    pub(crate) fn split_picked(&mut self, cx: &mut Context<Self>) {
        self.and_go_on(cx, |this, cx| {
            this.edit_picked_cells(cx, |d, range| d.split(range))
        })
    }

    /// Back from the cells to the table as a whole.
    pub(crate) fn leave_cells(&mut self, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        if let Some(design) = self.design.as_mut()
            && design.cells.take().is_some()
        {
            design.editing_words = None;
        }
    }

    /// Which rows and columns stand out.
    fn option_tools(&self, data: &DataBox, cx: &mut Context<Self>) -> Div {
        let one = |id: &'static str, name: &'static str, on: bool, change: fn(&mut DataBox)| {
            switch(id, name, on)
                .w(px(122.0))
                .on_click(cx.listener(move |this, _, _, cx| this.edit_data(cx, change)))
        };
        let look = &data.table;
        tools(
            t("Style options"),
            div()
                .child(one("table-heading", t("Heading row"), data.heading, |d| {
                    d.heading = !d.heading
                }))
                .child(one(
                    "table-first",
                    t("First column"),
                    look.first_column,
                    |d| d.table.first_column = !d.table.first_column,
                )),
            div()
                .child(one("table-last", t("Total row"), look.last_row, |d| {
                    d.table.last_row = !d.table.last_row
                }))
                .child(one("table-banded", t("Banded rows"), look.banded, |d| {
                    d.table.banded = !d.table.banded
                })),
        )
    }

    /// Little tables to choose a design from, and its color.
    fn design_tools(&self, data: &DataBox, cx: &mut Context<Self>) -> Div {
        const WIDE: f32 = 50.0;
        const HIGH: f32 = 29.0;
        let samples = DESIGNS.map(|(design, name)| {
            let mut sample = DataBox {
                rows: vec![vec![String::new(); 3]; 4],
                heading: data.heading,
                color: data.color,
                ..DataBox::default()
            };
            sample.table.design = design;
            sample.table.banded = data.table.banded;
            sample.table.first_column = data.table.first_column;
            sample.table.last_row = data.table.last_row;
            let place = Rect::new(0.06, 0.08, 0.88, 0.84);
            // Lines as thick as on a slide would not show this small.
            let parts = sample.parts(&sample.rows, place, 0.0, WIDE / HIGH);
            let small = parts.into_iter().map(|mut part| {
                let b = &mut part.bounds;
                let least = 1.0 / HIGH;
                if b.height < least {
                    b.height = least;
                }
                if b.width < 1.0 / WIDE {
                    b.width = 1.0 / WIDE;
                }
                slide::draw(&part, WIDE, HIGH)
            });
            let on = data.table.design == design;
            div()
                .id(ElementId::Name(format!("table-design-{name}").into()))
                .relative()
                .flex_none()
                .w(px(WIDE))
                .h(px(HIGH))
                .rounded_sm()
                .overflow_hidden()
                .border_1()
                .border_color(if on {
                    theme::preview_blue()
                } else {
                    theme::line_strong()
                })
                .when(on, |d| d.bg(theme::selected()))
                .cursor_pointer()
                .hover(|s| s.border_color(theme::mist()))
                .tooltip(move |_, cx| tooltip_view(t(name).into(), cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.edit_data(cx, |d| d.table.design = design)
                }))
                .children(small)
        });
        let changed = !data.table.cells.is_empty();
        let [a, b, c, d, e, f] = samples;
        tools(
            t("Table design"),
            div()
                .gap_1()
                .child(a)
                .child(b)
                .child(c)
                .child(self.color_tool(
                    "table-color",
                    (HexTarget::Data, Some(data.color)),
                    (color_says(&data.table), Some("palette")),
                    true,
                    None,
                    cx,
                )),
            div().gap_1().child(d).child(e).child(f).child(
                tool(
                    "table-clear",
                    "format-clear",
                    t("Clear formatting: every cell looks like the design again"),
                    false,
                    changed,
                )
                .when(changed, |d| {
                    d.on_click(
                        cx.listener(|this, _, _, cx| this.edit_data(cx, |d| d.table.cells.clear())),
                    )
                }),
            ),
        )
    }

    /// Fill and borders of the selected cells.
    fn cell_tools(&self, data: &DataBox, cx: &mut Context<Self>) -> Div {
        let first = self
            .picked_cells(cx)
            .map_or((0, 0), |(_, r)| (r.rows.0, r.columns.0));
        let fill = data.table.cells.get(&first).and_then(|l| l.fill);
        let pen = self.ui.pen;
        let kinds = [
            (t("All borders"), Lines::All, true),
            (t("Outside borders"), Lines::Outside, true),
            (t("Inside borders"), Lines::Inside, true),
            (t("Top border"), Lines::One(Side::Top), true),
            (t("Bottom border"), Lines::One(Side::Bottom), true),
            (t("Left border"), Lines::One(Side::Left), true),
            (t("Right border"), Lines::One(Side::Right), true),
            (t("No borders"), Lines::All, false),
        ];
        let mut choices: Vec<_> = kinds
            .into_iter()
            .map(|(name, which, drawn)| {
                choice(name, move |this: &mut Self, _, cx| {
                    let edge = if drawn {
                        this.ui.pen.edge()
                    } else {
                        Edge::NONE
                    };
                    this.edit_picked_cells(cx, |d, range| draw_lines(d, range, which, Some(edge)))
                })
            })
            .collect();
        choices.push(choice(t("As in the design"), |this: &mut Self, _, cx| {
            this.edit_picked_cells(cx, |d, range| draw_lines(d, range, Lines::All, None))
        }));
        let open = self.ui.menu.as_deref() == Some("cell-borders");
        tools(
            t("Cells"),
            div()
                .child(self.color_tool(
                    "cell-fill",
                    (HexTarget::CellFill, fill.filter(|c| c.a > 0)),
                    (t("Fill color of the cells"), Some("fill")),
                    true,
                    None,
                    cx,
                ))
                .child(self.menu_under(
                    "cell-borders",
                    menu_tool(
                        "cell-borders-button",
                        "borders",
                        t("Borders of the selected cells"),
                        (false, open),
                        true,
                    ),
                    choices,
                    cx,
                ))
                .child(self.color_tool(
                    "cell-line",
                    (HexTarget::CellLine, Some(pen.color)),
                    (t("Border color"), Some("pencil")),
                    true,
                    None,
                    cx,
                )),
            div().child(
                div()
                    .id("border-width-tip")
                    .tooltip(|_, cx| tooltip_view(t("Border width").into(), cx))
                    .child(self.stepper(
                        "border-width",
                        (pen.width, 1.0),
                        tf("{} px", &[&format!("{:.0}", pen.width)]),
                        cx,
                        |this, to, cx| {
                            this.ui.pen.width = to.round().clamp(1.0, 40.0);
                            this.redraw_lines(cx);
                        },
                    )),
            ),
        )
    }

    /// How large the rows and columns are.
    fn size_tools(&self, data: &DataBox, bounds: Rect, cx: &mut Context<Self>) -> Div {
        let rows = sheets::rows(data);
        let first = self
            .picked_cells(cx)
            .map_or((0, 0), |(_, r)| (r.rows.0, r.columns.0));
        let part = |column: bool, cx: &mut Context<Self>| {
            let (id, name, icon, tip, now) = if column {
                (
                    "column-width",
                    t("Width"),
                    "columns-even",
                    t("Make the columns the same width"),
                    data.column_shares(&rows)[first.1] * bounds.width * FULL.0,
                )
            } else {
                (
                    "row-height",
                    t("Height"),
                    "rows-even",
                    t("Make the rows the same height"),
                    data.row_shares(&rows)[first.0] * bounds.height * FULL.1,
                )
            };
            div()
                .child(
                    div()
                        .w(px(44.0))
                        .text_size(px(12.0))
                        .text_color(theme::mist())
                        .child(name),
                )
                .child(self.stepper(
                    id,
                    (now, 5.0),
                    tf("{now} px", &[&format!("{:.0}", now)]),
                    cx,
                    move |this, to, cx| this.size_lines(column, to, cx),
                ))
                .child(tool(icon, icon, tip, false, true).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let one = this.one_cell(cx).is_some();
                        this.edit_picked_cells(cx, |d, range| {
                            let rows = sheets::rows(d);
                            let (high, wide) = DataBox::shape_of(&rows);
                            // One cell means the whole table.
                            let lines = match (one, column) {
                                (true, true) => (0, wide - 1),
                                (true, false) => (0, high - 1),
                                (false, true) => range.columns,
                                (false, false) => range.rows,
                            };
                            d.even_lines(&rows, column, lines);
                        })
                    },
                )))
        };
        tools(t("Row and column size"), part(false, cx), part(true, cx))
    }

    /// Tab, Shift+Tab and Enter while a cell is typed in. True when that was
    /// it.
    pub(crate) fn cell_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) -> bool {
        match event {
            EditorEvent::Tab(forward) => self.next_cell(forward, cx),
            EditorEvent::Entered if self.design_words.read(cx).in_table => self.cell_below(cx),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(r: usize, c: usize) -> CellRange {
        CellRange::between((r, c), (r, c))
    }

    #[test]
    fn borders_go_where_the_menu_says() {
        let pen = Some(Pen::default().edge());
        let mut data = DataBox::default();
        data.table.design = TableDesign::Plain;
        let range = CellRange::between((0, 0), (1, 1));
        let has = |d: &DataBox, at, side| d.edge_of(&d.rows, at, side).is_some();
        draw_lines(&mut data, range, Lines::Outside, pen);
        assert!(has(&data, (0, 0), Side::Top) && has(&data, (1, 1), Side::Right));
        assert!(!has(&data, (0, 0), Side::Right) && !has(&data, (2, 2), Side::Bottom));
        draw_lines(&mut data, range, Lines::Inside, pen);
        assert!(has(&data, (0, 0), Side::Right) && has(&data, (0, 0), Side::Bottom));
        draw_lines(&mut data, range, Lines::All, Some(Edge::NONE));
        assert!(!has(&data, (0, 0), Side::Top) && !has(&data, (0, 0), Side::Right));
        draw_lines(&mut data, range, Lines::All, None);
        assert!(data.table.cells.is_empty());
    }

    #[test]
    fn a_format_goes_to_the_chosen_cells_or_to_all() {
        let red = Color::rgb(200, 0, 0);
        let whole = |s: &mut TextStyle| s.color = red;
        let part = |f: &mut RunFormat, _: &TextStyle| f.color = Some(red);
        let mut data = DataBox::default();
        format_cells(&mut data, Some(one(1, 1)), whole, part);
        assert_eq!(data.table.cells.len(), 1);
        assert_eq!(data.cell_words(&data.rows, 1, 1).style.color, red);
        format_cells(&mut data, None, whole, part);
        // The heading too, which has a color from the design.
        assert_eq!(data.cell_words(&data.rows, 0, 1).style.color, red);
        // A size is the table's, so that new cells have it.
        let mut data = DataBox::default();
        format_cells(&mut data, None, |s| s.size = 0.1, |f, _| f.size = Some(0.1));
        assert!(data.table.cells.is_empty());
        assert_eq!(data.style.size, 0.1);
    }
}
