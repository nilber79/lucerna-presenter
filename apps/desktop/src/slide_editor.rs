//! The slide editor on the Prepare screen: a slide's text boxes, pictures
//! and shapes are placed and changed on a canvas, with a panel of settings
//! for whatever is selected, and undo and redo for every change.

use crate::language::{t, tf};
use std::{cell::RefCell, rc::Rc};

use gpui::{
    App, Bounds, Context, Div, ElementId, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PathPromptOptions, Pixels, Point, Stateful, Window, actions, div, prelude::*, px,
};
use lucerna_core::{
    BoxContent, Color, Cursor, Element, ElementKind, Fill, Item, Picture, Rect, RunFormat, Shape,
    Slide, TextBox, TextStyle, keep_names, name_copies,
};

use crate::{
    document::Document,
    guides::FULL,
    operator::OperatorWindow,
    slide,
    table_edit::{CellPick, LineDrag, format_cells, table_in},
    text_edit::{self, EditorEvent},
    theme,
    variable_list::VariableList,
};

/// The key context while a slide is being designed.
pub const CONTEXT: &str = "SlideDesign";

actions!(
    slide_design,
    [
        /// Move the selection a little to the left.
        NudgeLeft,
        /// Move the selection a little to the right.
        NudgeRight,
        /// Move the selection a little up.
        NudgeUp,
        /// Move the selection a little down.
        NudgeDown,
        /// Move the selection further to the left.
        NudgeLeftFar,
        /// Move the selection further to the right.
        NudgeRightFar,
        /// Move the selection further up.
        NudgeUpFar,
        /// Move the selection further down.
        NudgeDownFar,
        /// Delete the selection.
        DeleteElement,
        /// Copy the selection on the same slide.
        DuplicateElement,
        /// Undo the last change.
        Undo,
        /// Redo the last undone change.
        Redo,
        /// Select nothing.
        Deselect,
        /// Take what is selected away, to paste it elsewhere.
        CutElements,
        /// Copy what is selected, to paste on this or another slide.
        CopyElements,
        /// Paste what was copied.
        PasteElements,
        /// Select everything on the slide.
        SelectAll,
        /// Bold or not.
        Bold,
        /// Italic or not.
        Italic,
        /// Underlined or not.
        Underline,
    ]
);

/// What other programs get of copied things: their words, or what they are
/// when they have none.
pub(crate) fn words_of(elements: &[Element]) -> String {
    let words: Vec<String> = elements
        .iter()
        .filter_map(Element::words)
        .filter(|w| !w.trim().is_empty())
        .collect();
    if !words.is_empty() {
        return words.join("\n");
    }
    match elements {
        [_] => t("1 thing from a slide").into(),
        many => tf("{} things from a slide", &[&many.len()]),
    }
}

/// Binds the editor's keys. Call after the show keys, so these win while
/// a slide is being designed.
pub fn bind_keys(cx: &mut App) {
    let ctx = Some(CONTEXT);
    #[cfg(target_os = "macos")]
    let (undo, redo, redo2, dup, cut, copy, paste, all, bold, italic, underline) = (
        "cmd-z",
        "cmd-shift-z",
        "cmd-y",
        "cmd-d",
        "cmd-x",
        "cmd-c",
        "cmd-v",
        "cmd-a",
        "cmd-b",
        "cmd-i",
        "cmd-u",
    );
    #[cfg(not(target_os = "macos"))]
    let (undo, redo, redo2, dup, cut, copy, paste, all, bold, italic, underline) = (
        "ctrl-z",
        "ctrl-shift-z",
        "ctrl-y",
        "ctrl-d",
        "ctrl-x",
        "ctrl-c",
        "ctrl-v",
        "ctrl-a",
        "ctrl-b",
        "ctrl-i",
        "ctrl-u",
    );
    cx.bind_keys([
        KeyBinding::new("left", NudgeLeft, ctx),
        KeyBinding::new("right", NudgeRight, ctx),
        KeyBinding::new("up", NudgeUp, ctx),
        KeyBinding::new("down", NudgeDown, ctx),
        KeyBinding::new("shift-left", NudgeLeftFar, ctx),
        KeyBinding::new("shift-right", NudgeRightFar, ctx),
        KeyBinding::new("shift-up", NudgeUpFar, ctx),
        KeyBinding::new("shift-down", NudgeDownFar, ctx),
        KeyBinding::new("delete", DeleteElement, ctx),
        KeyBinding::new("backspace", DeleteElement, ctx),
        KeyBinding::new("escape", Deselect, ctx),
        KeyBinding::new(undo, Undo, ctx),
        KeyBinding::new(redo, Redo, ctx),
        KeyBinding::new(redo2, Redo, ctx),
        KeyBinding::new(dup, DuplicateElement, ctx),
        KeyBinding::new(cut, CutElements, ctx),
        KeyBinding::new(copy, CopyElements, ctx),
        KeyBinding::new(paste, PasteElements, ctx),
        KeyBinding::new(all, SelectAll, ctx),
        KeyBinding::new(bold, Bold, ctx),
        KeyBinding::new(italic, Italic, ctx),
        KeyBinding::new(underline, Underline, ctx),
        // Not show keys while designing.
        KeyBinding::new("space", gpui::NoAction, ctx),
        KeyBinding::new("pageup", gpui::NoAction, ctx),
        KeyBinding::new("pagedown", gpui::NoAction, ctx),
    ]);
}

/// A nudge, in pixels of a slide 1920 wide; Shift moves ten times as far.
const NUDGE: f32 = 1.0;

/// The smallest an element can be made, as a share of the slide.
const SMALLEST: f32 = 0.01;

/// What a drag on the canvas is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handle {
    Move,
    /// The knob above the box that turns it.
    Turn,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Handle {
    const RESIZE: [Handle; 8] = [
        Handle::TopLeft,
        Handle::Top,
        Handle::TopRight,
        Handle::Right,
        Handle::BottomRight,
        Handle::Bottom,
        Handle::BottomLeft,
        Handle::Left,
    ];

    /// Where the handle sits on the box, as shares of its width and height.
    fn spot(self) -> (f32, f32) {
        match self {
            Handle::Move | Handle::Turn => (0.5, 0.5),
            Handle::Left => (0.0, 0.5),
            Handle::Right => (1.0, 0.5),
            Handle::Top => (0.5, 0.0),
            Handle::Bottom => (0.5, 1.0),
            Handle::TopLeft => (0.0, 0.0),
            Handle::TopRight => (1.0, 0.0),
            Handle::BottomLeft => (0.0, 1.0),
            Handle::BottomRight => (1.0, 1.0),
        }
    }

    /// The box after the mouse moved `dx`, `dy` (shares of the slide), if it
    /// is turned by `degrees`. The side across from the handle stays where
    /// it is on the slide.
    fn apply_turned(self, r: Rect, dx: f32, dy: f32, degrees: f32) -> Rect {
        if degrees == 0.0 || matches!(self, Handle::Move | Handle::Turn) {
            return self.apply(r, dx, dy);
        }
        // Along the box's own sides, in heights of the slide.
        let (along, down) = turned_by((dx * slide::ASPECT, dy), -degrees);
        let sized = self.apply(r, along / slide::ASPECT, down);
        // The middle moved that way inside the box; on the slide it moves
        // along the turned sides.
        let middle = |r: Rect| (r.x + r.width / 2.0, r.y + r.height / 2.0);
        let (was, now) = (middle(r), middle(sized));
        let (mx, my) = turned_by(((now.0 - was.0) * slide::ASPECT, now.1 - was.1), degrees);
        Rect {
            x: was.0 + mx / slide::ASPECT - sized.width / 2.0,
            y: was.1 + my - sized.height / 2.0,
            ..sized
        }
    }

    /// The box after the mouse moved `dx`, `dy` (shares of the slide).
    fn apply(self, r: Rect, dx: f32, dy: f32) -> Rect {
        let (mut left, mut top) = (r.x, r.y);
        let (mut right, mut bottom) = (r.x + r.width, r.y + r.height);
        match self {
            Handle::Move => {
                return Rect {
                    x: r.x + dx,
                    y: r.y + dy,
                    ..r
                };
            }
            Handle::Left | Handle::TopLeft | Handle::BottomLeft => {
                left = (left + dx).min(right - SMALLEST);
            }
            Handle::Right | Handle::TopRight | Handle::BottomRight => {
                right = (right + dx).max(left + SMALLEST);
            }
            _ => {}
        }
        match self {
            Handle::Top | Handle::TopLeft | Handle::TopRight => {
                top = (top + dy).min(bottom - SMALLEST);
            }
            Handle::Bottom | Handle::BottomLeft | Handle::BottomRight => {
                bottom = (bottom + dy).max(top + SMALLEST);
            }
            _ => {}
        }
        Rect {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }
}

#[derive(Debug, Clone)]
struct Drag {
    handle: Handle,
    element: usize,
    start: Point<Pixels>,
    original: Rect,
    /// How far it was turned.
    turn: f32,
    /// It can't move: only a click counts.
    locked: bool,
    /// Other selected elements that move with it.
    others: Vec<(usize, Rect)>,
    /// The item before the drag, put on the undo list once it moves.
    before: Item,
    moved: bool,
    /// Picked up by the edge of the box being typed in: a click there
    /// selects the box instead of its words.
    edge: bool,
}

/// `(x, y)` turned clockwise about the origin.
pub(crate) fn turned_by((x, y): (f32, f32), degrees: f32) -> (f32, f32) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

/// What an element is turned to while its knob is dragged to `to` from its
/// middle: every 15 degrees with `steps`, else held at every 45 when near.
fn turn_to(to: (f32, f32), steps: bool, hold: bool) -> f32 {
    let degrees = to.0.atan2(-to.1).to_degrees().rem_euclid(360.0);
    if steps {
        return (degrees / 15.0).round() * 15.0;
    }
    let near = (degrees / 45.0).round() * 45.0;
    if hold && (degrees - near).abs() < 3.0 {
        near
    } else {
        degrees.round()
    }
}

/// The box around an element as it is seen, turned.
pub(crate) fn reach(e: &Element) -> Rect {
    e.bounds.turned(e.turn, slide::ASPECT)
}

/// Whether any of an element lies outside the slide.
fn sticks_out(e: &Element) -> bool {
    let b = reach(e);
    b.x < 0.0 || b.y < 0.0 || b.x + b.width > 1.0 || b.y + b.height > 1.0
}

/// How far the slide's elements reach past its edges (left, top, right and
/// bottom), as parts of its size, at most one slide each way.
pub(crate) fn spill(s: &Slide) -> [f32; 4] {
    let mut out = [0.0_f32; 4];
    for b in s.elements.iter().filter(|e| !e.hidden).map(reach) {
        let past = [-b.x, -b.y, b.x + b.width - 1.0, b.y + b.height - 1.0];
        for (out, past) in out.iter_mut().zip(past) {
            *out = out.max(past.min(1.0));
        }
    }
    out
}

/// The slide editor's state while it is open.
pub(crate) struct Design {
    /// The slide being designed.
    pub cursor: Cursor,
    /// The selected element, by index: the one the settings panel shows.
    pub(crate) selected: Option<usize>,
    /// Other elements selected with it (Shift+click, groups).
    pub(crate) also: Vec<usize>,
    /// Guide lines shown while a drag snaps: (upright, position).
    guides: Vec<(bool, f32)>,
    drag: Option<Drag>,
    /// Earlier versions of what was edited, newest last.
    pub undo: Vec<(Cursor, Item)>,
    pub redo: Vec<(Cursor, Item)>,
    /// Where the canvas was last drawn, in window coordinates.
    canvas: Rc<RefCell<Bounds<Pixels>>>,
    /// The text box whose words are being typed on the canvas.
    pub(crate) editing_words: Option<usize>,
    /// Words chosen in a text box (element, bytes): word settings change
    /// only them until "Whole box".
    pub(crate) chosen: Option<(usize, std::ops::Range<usize>)>,
    /// The cells selected in the selected table.
    pub(crate) cells: Option<CellPick>,
    /// The mouse went down on a cell, and selects more when it moves on.
    pub(crate) reaching: bool,
    /// The line between rows or columns being dragged.
    pub(crate) line: Option<LineDrag>,
    /// The list of variables that a typed brace opened.
    pub(crate) variables: Option<VariableList>,
    /// How long the words being typed were before the last change.
    pub(crate) typed_long: usize,
}

/// What a typed color code changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HexTarget {
    /// The chords over a song's words.
    Chords,
    /// Behind a text box's words.
    BoxFill,
    /// The line around a text box.
    BoxBorder,
    /// The line around its letters.
    Outline,
    /// The shadow under the words.
    Shadow,
    Words,
    ShapeInside,
    ShapeEdge,
    Slide,
    /// The heading of a table, or the first color of a chart.
    Data,
    /// Behind the selected cells of a table.
    CellFill,
    /// The lines around them.
    CellLine,
    /// What moves in an effect.
    Effect,
    /// The bars of the audience's polls.
    Audience,
    /// A stage light in a scene, by the scene and the light.
    Light(u32, u32),
    /// The two ends of the slide's blend.
    BlendFrom,
    BlendTo,
}

/// Puts typed words in a text box, or in a cell of a table.
fn put_words(element: &mut Element, cell: Option<(usize, usize)>, text: &str) {
    if let Some(words) = element.text_box_mut() {
        words.set_text(text);
    }
    if let (ElementKind::Data(data), Some((row, column))) = (&mut element.kind, cell) {
        let mut words = data.cell_words(&data.rows, row, column);
        if words.text() == text {
            return;
        }
        // The columns don't move under what is typed.
        data.table.widths = data.column_shares(&data.rows);
        words.set_text(text);
        data.set_cell_words(row, column, &words);
    }
}

impl Design {
    pub fn new(cursor: Cursor) -> Self {
        Design {
            cursor,
            selected: None,
            also: Vec::new(),
            guides: Vec::new(),
            drag: None,
            undo: Vec::new(),
            redo: Vec::new(),
            canvas: Rc::default(),
            editing_words: None,
            chosen: None,
            cells: None,
            reaching: false,
            line: None,
            variables: None,
            typed_long: 0,
        }
    }

    /// Where the slide was last drawn.
    pub(crate) fn canvas_bounds(&self) -> Bounds<Pixels> {
        *self.canvas.borrow()
    }

    /// The same, for what is painted after it.
    pub(crate) fn canvas_cell(&self) -> Rc<RefCell<Bounds<Pixels>>> {
        self.canvas.clone()
    }
}

impl OperatorWindow {
    /// Opens the slide editor on the slide at `cursor`.
    pub(crate) fn open_design(&mut self, cursor: Cursor, cx: &mut Context<Self>) {
        self.ui.strip_scroll.scroll_to_item(cursor.slide);
        let keep = self.design.take().map(|d| (d.undo, d.redo));
        let mut design = Design::new(cursor);
        if let Some((undo, redo)) = keep {
            design.undo = undo;
            design.redo = redo;
        }
        self.design = Some(design);
        cx.notify();
    }

    pub(crate) fn design_slide(&self, cx: &App) -> Option<Slide> {
        let design = self.design.as_ref()?;
        let p = self.work().read(cx).presentation();
        p.items
            .get(design.cursor.item)?
            .slides
            .get(design.cursor.slide)
            .cloned()
    }

    /// The item being designed.
    pub(crate) fn design_item(&self, cx: &App) -> Option<Item> {
        let index = self.design.as_ref()?.cursor.item;
        let p = self.work().read(cx).presentation();
        p.items.get(index).cloned()
    }

    /// Changes the slide being designed, keeping the change for undo.
    pub(crate) fn design_edit(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Slide, Option<usize>),
    ) {
        self.commit_typing(cx);
        self.change_slide(false, cx, change);
    }

    fn change_slide(
        &mut self,
        typing: bool,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Slide, Option<usize>),
    ) {
        let Some(before) = self.design_slide(cx) else {
            return;
        };
        let Some(design) = self.design.as_mut() else {
            return;
        };
        let mut after = before.clone();
        change(&mut after, design.selected);
        if after == before {
            return;
        }
        if design.selected.is_some_and(|i| i >= after.elements.len()) {
            design.selected = None;
        }
        let len = after.elements.len();
        design.also.retain(|i| *i < len);
        // What was typed is on the slide by now. When that box moved in the
        // list or went, typing is over.
        if let Some(i) = design.editing_words
            && (len != before.elements.len()
                || after.elements.get(i).and_then(Element::words)
                    != before.elements.get(i).and_then(Element::words))
            && !typing
        {
            design.editing_words = None;
        }
        let cursor = design.cursor;
        self.undoable(cx, |document, cx| document.set_slide(cursor, after, cx));
    }

    /// Changes the item being designed with one step to undo.
    pub(crate) fn undoable(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Document, &mut Context<Document>),
    ) {
        let Some(before) = self.design_item(cx) else {
            // The slide editor isn't open: nothing to undo with, but the
            // change counts.
            self.work().clone().update(cx, change);
            return;
        };
        self.work().clone().update(cx, change);
        let after = self.design_item(cx);
        if after.as_ref() == Some(&before) {
            return;
        }
        let Some(design) = self.design.as_mut() else {
            return;
        };
        design.undo.push((design.cursor, before));
        if design.undo.len() > 200 {
            design.undo.remove(0);
        }
        design.redo.clear();
        let count = after.map_or(1, |i| i.slides.len());
        design.cursor.slide = design.cursor.slide.min(count.saturating_sub(1));
        cx.notify();
    }

    /// Every selected element, in stacking order.
    pub(crate) fn picked(&self, cx: &App) -> Vec<usize> {
        let Some(design) = self.design.as_ref() else {
            return Vec::new();
        };
        let len = self.design_slide(cx).map_or(0, |s| s.elements.len());
        let mut all: Vec<usize> = design
            .selected
            .iter()
            .chain(&design.also)
            .copied()
            .collect();
        all.retain(|i| *i < len);
        all.sort_unstable();
        all.dedup();
        all
    }

    /// Changes every selected element.
    pub(crate) fn edit_picked(&mut self, cx: &mut Context<Self>, change: impl Fn(&mut Element)) {
        let picked = self.picked(cx);
        self.design_edit(cx, |slide, _| {
            for i in &picked {
                if let Some(e) = slide.elements.get_mut(*i) {
                    change(e);
                }
            }
        });
    }

    /// Changes the boxes of the selected elements that aren't locked.
    pub(crate) fn arrange(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut [Rect])) {
        let picked = self.picked(cx);
        self.design_edit(cx, |slide, _| {
            let movable: Vec<usize> = picked
                .iter()
                .copied()
                .filter(|i| slide.elements.get(*i).is_some_and(|e| !e.locked))
                .collect();
            let was: Vec<Rect> = movable.iter().map(|i| reach(&slide.elements[*i])).collect();
            let mut rects = was.clone();
            change(&mut rects);
            for ((i, r), was) in movable.into_iter().zip(rects).zip(was) {
                slide.elements[i].bounds.x += r.x - was.x;
                slide.elements[i].bounds.y += r.y - was.y;
            }
        });
    }

    /// Turns the selected elements by `degrees` more, or (`None`) sets them
    /// upright. A group turns as one.
    pub(crate) fn turn_picked(&mut self, degrees: Option<f32>, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let picked = self.picked(cx);
        self.design_edit(cx, |slide, _| {
            let movable: Vec<usize> = picked
                .iter()
                .copied()
                .filter(|i| slide.elements.get(*i).is_some_and(|e| !e.locked))
                .collect();
            let group = movable.first().and_then(|i| slide.elements[*i].group);
            let one = group.is_some() && movable.iter().all(|i| slide.elements[*i].group == group);
            let around: Vec<Rect> = movable.iter().map(|i| reach(&slide.elements[*i])).collect();
            let around = union(&around).filter(|_| one);
            for i in movable {
                let e = &mut slide.elements[i];
                let Some(degrees) = degrees else {
                    e.turn = 0.0;
                    continue;
                };
                e.set_turn(e.turn + degrees);
                if let Some(all) = around {
                    let (mx, my) = (all.x + all.width / 2.0, all.y + all.height / 2.0);
                    let b = &mut e.bounds;
                    let from = (
                        (b.x + b.width / 2.0 - mx) * slide::ASPECT,
                        b.y + b.height / 2.0 - my,
                    );
                    let (x, y) = turned_by(from, degrees);
                    b.x = mx + x / slide::ASPECT - b.width / 2.0;
                    b.y = my + y - b.height / 2.0;
                }
            }
        });
    }

    /// Puts copies of `copied` on the slide, selects them and returns them
    /// as they are there.
    pub(crate) fn paste_elements(
        &mut self,
        copied: Vec<Element>,
        cx: &mut Context<Self>,
    ) -> Vec<Element> {
        let layout = self.designing_layout(cx);
        let mut added = Vec::new();
        self.design_edit(cx, |slide, _| {
            let first = slide.elements.len();
            if !layout {
                keep_names(slide);
            }
            // Pasted on top of the same things, they shift so both show.
            let shift = if copied.iter().all(|c| slide.elements.contains(c)) {
                0.02
            } else {
                0.0
            };
            let next_group = slide
                .elements
                .iter()
                .filter_map(|e| e.group)
                .max()
                .unwrap_or(0)
                + 1;
            for mut e in copied {
                e.bounds.x += shift;
                e.bounds.y += shift;
                e.group = e.group.map(|_| next_group);
                slide.elements.push(e);
                added.push(slide.elements.len() - 1);
            }
            if !layout {
                name_copies(slide, first);
            }
        });
        let slide = self.design_slide(cx);
        let pasted = added
            .iter()
            .filter_map(|i| slide.as_ref()?.elements.get(*i).cloned())
            .collect();
        if let Some(design) = self.design.as_mut() {
            design.selected = added.first().copied();
            design.also = added;
        }
        cx.notify();
        pasted
    }

    pub(crate) fn select_all(&mut self, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let len = self.design_slide(cx).map_or(0, |s| s.elements.len());
        if let Some(design) = self.design.as_mut() {
            design.selected = (len > 0).then_some(0);
            design.also = (0..len).collect();
            design.editing_words = None;
        }
        cx.notify();
    }

    pub(crate) fn group_picked(&mut self, cx: &mut Context<Self>) {
        let picked = self.picked(cx);
        self.design_edit(cx, |slide, _| {
            let next = slide
                .elements
                .iter()
                .filter_map(|e| e.group)
                .max()
                .unwrap_or(0)
                + 1;
            for i in &picked {
                slide.elements[*i].group = Some(next);
            }
        });
    }

    pub(crate) fn ungroup_picked(&mut self, cx: &mut Context<Self>) {
        self.edit_picked(cx, |e| e.group = None);
    }

    /// Changes the selected element.
    pub(crate) fn edit_selected(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Element),
    ) {
        self.design_edit(cx, |slide, selected| {
            if let Some(element) = selected.and_then(|i| slide.elements.get_mut(i)) {
                change(element);
            }
        });
    }

    /// Changes the selected text box, or the cell of a table that is
    /// selected.
    pub(crate) fn edit_text(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut TextBox)) {
        if self.one_cell(cx).is_some() {
            return self.edit_cell_words(cx, change);
        }
        self.edit_selected(cx, |e| {
            if let ElementKind::Text(text) = &mut e.kind {
                change(text);
            }
        });
    }

    pub(crate) fn edit_picture(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Picture),
    ) {
        self.edit_selected(cx, |e| {
            if let ElementKind::Picture(p) = &mut e.kind {
                change(p);
            }
        });
    }

    pub(crate) fn edit_shape(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Shape)) {
        self.edit_selected(cx, |e| {
            if let ElementKind::Shape(s) = &mut e.kind {
                change(s);
            }
        });
    }

    pub(crate) fn undo_redo(&mut self, redo: bool, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let document = self.work().clone();
        let Some(design) = self.design.as_mut() else {
            return;
        };
        let (from, to) = if redo {
            (&mut design.redo, &mut design.undo)
        } else {
            (&mut design.undo, &mut design.redo)
        };
        let Some((cursor, item)) = from.pop() else {
            return;
        };
        // The row may have moved since.
        let items = &document.read(cx).presentation().items;
        let Some(index) = items.iter().position(|i| i.id == item.id) else {
            cx.notify();
            return;
        };
        let now = items[index].clone();
        to.push((Cursor::new(index, design.cursor.slide), now));
        let was = design.cursor;
        design.cursor = Cursor::new(index, cursor.slide.min(item.slides.len().max(1) - 1));
        // What was selected stays selected, and typing goes on, while it is
        // still there.
        let slide = item.slides.get(design.cursor.slide);
        let same = was == design.cursor;
        let there = |i: &usize| same && slide.is_some_and(|s| *i < s.elements.len());
        design.selected = design.selected.filter(there);
        design.also.retain(there);
        design.chosen = None;
        design.editing_words = design.editing_words.filter(there);
        let words = design
            .editing_words
            .and_then(|i| slide?.elements.get(i)?.words());
        match words {
            Some(words) => self
                .design_words
                .update(cx, |e, cx| e.set_text_in_place(&words, cx)),
            None => design.editing_words = None,
        }
        document.update(cx, |d, cx| d.set_item(index, item, cx));
        if !self.benching {
            self.selected_item = index;
        }
        cx.notify();
    }

    fn nudge(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        let way = |by: f32| (by > 0.0) as i32 - (by < 0.0) as i32;
        if self.step_cell(way(dx), way(dy), cx) {
            return;
        }
        self.edit_picked(cx, |e| {
            if !e.locked {
                e.bounds.x += dx / FULL.0;
                e.bounds.y += dy / FULL.1;
            }
        });
    }

    pub(crate) fn add_element(&mut self, kind: ElementKind, bounds: Rect, cx: &mut Context<Self>) {
        let layout = self.designing_layout(cx);
        let mut element = Element::new(kind, bounds);
        let font = crate::new_font::chosen(&self.settings, cx);
        crate::new_font::on_element(&mut element, font.as_deref());
        let mut index = 0;
        self.design_edit(cx, |slide, _| {
            slide.elements.push(element);
            if !layout {
                keep_names(slide);
            }
            index = slide.elements.len() - 1;
        });
        if let Some(design) = self.design.as_mut() {
            design.selected = Some(index);
        }
    }

    /// Adds a QR code and asks what it opens.
    pub(crate) fn add_qr_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let start = "https://";
        let picture = Picture {
            fit: lucerna_core::PictureFit::Fit,
            ..Picture::new(lucerna_core::qr_address(start))
        };
        // As wide as it is high.
        let height = 0.36;
        let width = height / crate::slide::ASPECT;
        self.add_element(
            ElementKind::Picture(picture),
            Rect {
                x: (1.0 - width) / 2.0,
                y: (1.0 - height) / 2.0,
                width,
                height,
            },
            cx,
        );
        self.edit_field(crate::ui::Field::QrText, start, window, cx);
    }

    pub(crate) fn add_picture(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Add a picture").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    let picture = Picture::new(path.to_string_lossy());
                    this.add_element(
                        ElementKind::Picture(picture),
                        Rect {
                            x: 0.3,
                            y: 0.25,
                            width: 0.4,
                            height: 0.5,
                        },
                        cx,
                    );
                });
            }
        })
        .detach();
    }

    pub(crate) fn select(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        // A number or color still being typed is for what was selected.
        self.field_event(crate::text_edit::EditorEvent::Left, cx);
        self.commit_typing(cx);
        let group_mates = index.map(|i| self.group_mates(i, cx)).unwrap_or_default();
        if let Some(design) = self.design.as_mut() {
            design.selected = index;
            design.also = group_mates;
            if design.editing_words.is_some() && design.editing_words != index {
                design.editing_words = None;
            }
            if design.chosen.as_ref().map(|c| c.0) != index {
                design.chosen = None;
            }
            design.cells = design.cells.filter(|c| Some(c.element) == index);
        }
        cx.notify();
    }

    /// The other elements in `index`'s group.
    fn group_mates(&self, index: usize, cx: &App) -> Vec<usize> {
        let Some(slide) = self.design_slide(cx) else {
            return Vec::new();
        };
        match slide.elements.get(index).and_then(|e| e.group) {
            Some(g) => (0..slide.elements.len())
                .filter(|i| *i != index && slide.elements[*i].group == Some(g))
                .collect(),
            None => Vec::new(),
        }
    }

    fn start_drag(
        &mut self,
        index: usize,
        handle: Handle,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(slide) = self.design_slide(cx) else {
            return;
        };
        let Some(element) = slide.elements.get(index) else {
            return;
        };
        let (original, turn) = (element.bounds, element.turn);
        let locked = element.locked;
        let mates = self.group_mates(index, cx);
        let picked = self.picked(cx);
        self.commit_typing(cx);
        let Some(before) = self.design_item(cx) else {
            return;
        };
        let Some(design) = self.design.as_mut() else {
            return;
        };
        if handle == Handle::Move && design.cells.take().is_some() {
            design.editing_words = None;
        }
        if handle == Handle::Move && event.modifiers.shift {
            // Shift+click adds to the selection or takes out of it.
            let mut all = picked;
            let with: Vec<usize> = std::iter::once(index).chain(mates).collect();
            if all.contains(&index) {
                all.retain(|i| !with.contains(i));
            } else {
                all.extend(with);
            }
            design.selected = all.first().copied();
            design.also = all;
            design.chosen = None;
            cx.notify();
            return;
        }
        if !picked.contains(&index) {
            design.selected = Some(index);
            design.also = mates;
            design.chosen = None;
        } else if handle == Handle::Move {
            design.selected = Some(index);
            // Taking hold of the box means the whole box.
            design.chosen = None;
        }
        let others: Vec<(usize, Rect)> = if handle == Handle::Move {
            design
                .also
                .iter()
                .chain(&picked)
                .copied()
                .filter(|i| *i != index)
                .filter_map(|i| {
                    let e = slide.elements.get(i)?;
                    (!e.locked).then_some((i, e.bounds))
                })
                .collect::<std::collections::BTreeMap<_, _>>()
                .into_iter()
                .collect()
        } else {
            Vec::new()
        };
        design.drag = (!locked || handle == Handle::Move).then_some(Drag {
            locked,
            handle,
            element: index,
            start: event.position,
            original,
            turn,
            others,
            before,
            moved: false,
            edge: false,
        });
        cx.notify();
    }

    fn drag_to(&mut self, position: Point<Pixels>, keys: gpui::Modifiers, cx: &mut Context<Self>) {
        if self.drag_line(position, cx) {
            return;
        }
        let free = keys.alt;
        let guides = self.guides(cx);
        let Some(slide) = self.design_slide(cx) else {
            return;
        };
        let Some(design) = self.design.as_mut() else {
            return;
        };
        let Some(drag) = design.drag.as_mut() else {
            return;
        };
        let canvas = *design.canvas.borrow();
        let width = f32::from(canvas.size.width).max(1.0);
        let height = f32::from(canvas.size.height).max(1.0);
        let dx = f32::from(position.x - drag.start.x);
        let dy = f32::from(position.y - drag.start.y);
        if drag.locked || (!drag.moved && dx.abs() < 3.0 && dy.abs() < 3.0) {
            return;
        }
        let first_move = !drag.moved;
        drag.moved = true;
        let (mut fx, mut fy) = (dx / width, dy / height);
        // What it snaps to: the slide's guides, the slide's edges and
        // middle, and the edges and middles of everything that isn't moving.
        let moving: Vec<usize> = std::iter::once(drag.element)
            .chain(drag.others.iter().map(|(i, _)| *i))
            .collect();
        let mut xs = vec![0.0, 0.5, 1.0];
        let mut ys = vec![0.0, 0.5, 1.0];
        for guide in guides {
            if guide.upright { &mut xs } else { &mut ys }.push(guide.at);
        }
        for (i, e) in slide.elements.iter().enumerate() {
            if !moving.contains(&i) && !e.hidden {
                xs.extend(edges_x(reach(e)));
                ys.extend(edges_y(reach(e)));
            }
        }
        design.guides.clear();
        let mut turn = drag.turn;
        if drag.handle == Handle::Turn {
            let b = drag.original;
            let middle = canvas.origin
                + gpui::point(
                    px((b.x + b.width / 2.0) * width),
                    px((b.y + b.height / 2.0) * height),
                );
            let to = position - middle;
            turn = turn_to(
                (f32::from(to.x), f32::from(to.y)),
                keys.shift,
                free == self.no_snapping,
            );
        }
        let apply = |fx, fy| {
            if drag.handle == Handle::Turn {
                drag.original
            } else {
                drag.handle.apply_turned(drag.original, fx, fy, drag.turn)
            }
        };
        let mut bounds = apply(fx, fy);
        // The sides of a turned box run along the guides only after quarter
        // turns.
        let snaps =
            drag.handle == Handle::Move || (drag.turn % 90.0 == 0.0 && drag.handle != Handle::Turn);
        if snaps && free == self.no_snapping {
            let reach_x = SNAP_PX / width;
            let reach_y = SNAP_PX / height;
            if drag.handle == Handle::Move {
                let rects: Vec<Rect> = std::iter::once((drag.element, bounds))
                    .chain(drag.others.iter().map(|(i, r)| {
                        let moved = Rect {
                            x: r.x + fx,
                            y: r.y + fy,
                            ..*r
                        };
                        (*i, moved)
                    }))
                    .map(|(i, r)| {
                        let turn = slide.elements.get(i).map_or(0.0, |e| e.turn);
                        r.turned(turn, slide::ASPECT)
                    })
                    .collect();
                if let Some(all) = union(&rects) {
                    if let Some((shift, line)) = snap_axis(edges_x(all), &xs, reach_x) {
                        fx += shift;
                        design.guides.push((true, line));
                    }
                    if let Some((shift, line)) = snap_axis(edges_y(all), &ys, reach_y) {
                        fy += shift;
                        design.guides.push((false, line));
                    }
                }
                bounds = apply(fx, fy);
            } else {
                // Only the edges the knob moves snap.
                let (edge_x, edge_y) = moving_edges(drag.handle.spot(), bounds, drag.turn);
                if let Some(e) = edge_x
                    && let Some((shift, line)) = snap_axis([e, e, e], &xs, reach_x)
                {
                    fx += shift;
                    design.guides.push((true, line));
                }
                if let Some(e) = edge_y
                    && let Some((shift, line)) = snap_axis([e, e, e], &ys, reach_y)
                {
                    fy += shift;
                    design.guides.push((false, line));
                }
                bounds = apply(fx, fy);
            }
        }
        let index = drag.element;
        let others = drag.others.clone();
        let cursor = design.cursor;
        if first_move {
            design.undo.push((cursor, drag.before.clone()));
            design.redo.clear();
        }
        let mut slide = slide;
        if let Some(element) = slide.elements.get_mut(index) {
            element.bounds = bounds;
            element.set_turn(turn);
        }
        for (i, r) in others {
            if let Some(element) = slide.elements.get_mut(i) {
                element.bounds.x = r.x + fx;
                element.bounds.y = r.y + fy;
            }
        }
        self.work()
            .clone()
            .update(cx, |d, cx| d.set_slide(cursor, slide, cx));
        cx.notify();
    }

    /// Ends a drag. A click on a text box that didn't move it starts typing
    /// there.
    fn end_drag(&mut self, up: Option<Point<Pixels>>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(design) = self.design.as_mut() else {
            return;
        };
        design.reaching = false;
        if design.line.take().is_some() {
            return cx.notify();
        }
        let Some(drag) = design.drag.take() else {
            return;
        };
        design.guides.clear();
        let one = design.also.iter().all(|i| *i == drag.element);
        if let Some(up) = up
            && drag.handle == Handle::Move
            && !drag.moved
            && !drag.edge
            && one
        {
            self.edit_words(drag.element, Some(up), window, cx);
        }
        cx.notify();
    }

    /// Starts typing a text box's words right on the slide, with the cursor
    /// at `click` or everything selected.
    pub(crate) fn edit_words(
        &mut self,
        index: usize,
        click: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_typing(cx);
        let Some(slide) = self.design_slide(cx) else {
            return;
        };
        let Some(element) = slide.elements.get(index) else {
            return;
        };
        if table_in(element).is_some() {
            return self.click_cell(index, click, window, cx);
        }
        if let ElementKind::Data(_) = element.kind {
            self.ui.popover = Some(crate::ui::Popover::Cells);
            cx.notify();
            return;
        }
        // A box that shows something else has no words of its own.
        let Some(words) = element.words().filter(|_| element.source.is_none()) else {
            return;
        };
        let Some(design) = self.design.as_mut() else {
            return;
        };
        design.selected = Some(index);
        design.also.clear();
        design.chosen = None;
        design.editing_words = Some(index);
        design.variables = None;
        design.typed_long = words.len();
        self.design_words.update(cx, |e, cx| {
            e.in_table = false;
            e.set_text(&words, cx);
            e.begin_at(click, cx);
        });
        let handle = gpui::Focusable::focus_handle(self.design_words.read(cx), cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    /// The slide as it looks while its words are being typed.
    pub(crate) fn typed_slide(&self, cx: &App) -> Option<Slide> {
        let mut slide = self.design_slide(cx)?;
        if let Some(index) = self.design.as_ref()?.editing_words {
            let text = self.design_words.read(cx).text();
            let cell = self.one_cell(cx).map(|(_, cell)| cell);
            if let Some(element) = slide.elements.get_mut(index) {
                put_words(element, cell, text);
            }
        }
        Some(slide)
    }

    /// Puts the words being typed on the slide.
    pub(crate) fn commit_typing(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.design.as_ref().and_then(|d| d.editing_words) else {
            return;
        };
        let text = self.design_words.read(cx).text().to_string();
        let cell = self.one_cell(cx).map(|(_, cell)| cell);
        self.change_slide(true, cx, |slide, _| {
            if let Some(element) = slide.elements.get_mut(index) {
                put_words(element, cell, &text);
            }
        });
    }

    pub(crate) fn design_words_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        let Some(index) = self.design.as_ref().and_then(|d| d.editing_words) else {
            return;
        };
        let handled = self.variable_list_event(event, cx);
        let long = self.design_words.read(cx).text().len();
        if let Some(design) = self.design.as_mut() {
            design.typed_long = long;
        }
        if handled || self.cell_event(event, cx) {
            return;
        }
        if matches!(event, EditorEvent::Done | EditorEvent::Left) {
            self.commit_typing(cx);
            let range = self.design_words.read(cx).selection();
            if let Some(design) = self.design.as_mut() {
                design.editing_words = None;
                // Esc selects the whole box; leaving keeps the words that
                // were selected, for the toolbar.
                design.chosen =
                    (event == EditorEvent::Left && !range.is_empty()).then_some((index, range));
            }
        }
        cx.notify();
    }

    /// Puts `text` in the selected text box, where the cursor was last, or
    /// at the end.
    pub(crate) fn insert_words(&mut self, text: &str, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let (last, at) = {
            let editor = self.design_words.read(cx);
            (editor.text().to_string(), editor.selection())
        };
        self.edit_text(cx, |t| {
            let mut words = t.text();
            if words == last && at.end <= words.len() {
                words.replace_range(at, text);
            } else {
                words.push_str(text);
            }
            t.set_text(&words);
        });
    }

    /// The words selected in the text box that is being typed in.
    pub(crate) fn typed_choice(&self, cx: &App) -> Option<std::ops::Range<usize>> {
        let range = self.design_words.read(cx).selection();
        (!range.is_empty()).then_some(range)
    }

    /// The words chosen in the selected text box, if any: the live
    /// selection while typing, else the last one.
    pub(crate) fn chosen_words(&self, cx: &App) -> Option<std::ops::Range<usize>> {
        let design = self.design.as_ref()?;
        let index = design.selected?;
        let slide = self.design_slide(cx)?;
        let len = self.words_in(slide.elements.get(index)?, cx)?.text().len();
        let range = if design.editing_words == Some(index) {
            self.design_words.read(cx).selection()
        } else {
            design.chosen.as_ref().filter(|c| c.0 == index)?.1.clone()
        };
        (!range.is_empty() && range.end <= len).then_some(range)
    }

    /// Changes a word setting: of the chosen words when there are some,
    /// else of everything in the selected boxes, words with a format of
    /// their own included.
    pub(crate) fn format_words(
        &mut self,
        cx: &mut Context<Self>,
        whole: impl Fn(&mut TextStyle),
        part: impl Fn(&mut RunFormat, &TextStyle),
    ) {
        let chosen = self.chosen_words(cx);
        self.commit_typing(cx);
        let Some(range) = chosen else {
            let cells = self.picked_cells(cx).map(|(_, range)| range);
            self.edit_picked(cx, |e| {
                if let ElementKind::Data(d) = &mut e.kind {
                    format_cells(d, cells, &whole, &part);
                }
                if let ElementKind::Text(t) = &mut e.kind {
                    whole(&mut t.style);
                    let style = t.style.clone();
                    let all = t.text().len();
                    t.format_range(0, all, |f| {
                        part(f, &style);
                        f.follow(&style);
                    });
                }
            });
            return;
        };
        self.edit_text(cx, |t| {
            let style = t.style.clone();
            t.format_range(range.start, range.end, |f| part(f, &style));
        });
    }

    /// The look of the chosen words (their first letter), or of the box.
    pub(crate) fn chosen_look(&self, text: &TextBox, cx: &App) -> TextStyle {
        let mut look = text.style.clone();
        if let Some(range) = self.chosen_words(cx) {
            let f = text.format_at(range.start + 1);
            look.font = f.font.or(look.font);
            look.size = f.size.unwrap_or(look.size);
            look.color = f.color.unwrap_or(look.color);
            look.bold = f.bold.unwrap_or(look.bold);
            look.italic = f.italic.unwrap_or(look.italic);
            look.underline = f.underline.unwrap_or(look.underline);
        }
        look
    }

    pub(crate) fn apply_color(
        &mut self,
        target: HexTarget,
        color: Option<Color>,
        cx: &mut Context<Self>,
    ) {
        match target {
            HexTarget::Words => {
                if let Some(c) = color {
                    self.format_words(cx, |s| s.color = c, |f, _| f.color = Some(c));
                }
            }
            HexTarget::BoxFill => self.edit_text(cx, |t| {
                // Picking another color keeps how much shows through.
                let seen = t.style.fill.map_or(255, |c| c.a);
                t.style.fill = color.map(|c| Color {
                    a: if c.a == 255 { seen } else { c.a },
                    ..c
                });
            }),
            HexTarget::Chords => self.color_chords(color, cx),
            HexTarget::Effect => self.edit_effect(cx, |e| e.color = color),
            HexTarget::Audience => self.color_audience(color, cx),
            HexTarget::Light(scene, light) => self.light_color((scene, light), color, cx),
            HexTarget::BoxBorder => self.edit_text(cx, |t| t.style.border = color),
            HexTarget::Outline => self.edit_text(cx, |t| t.style.outline = color),
            HexTarget::Shadow => self.edit_text(cx, |t| t.style.shadow = color),
            HexTarget::CellFill => self.fill_cells(color, cx),
            HexTarget::CellLine => {
                if let Some(c) = color {
                    self.pen_color(c, cx);
                }
            }
            HexTarget::Data => {
                if let Some(c) = color {
                    self.edit_data(cx, |d| d.color = c);
                }
            }
            HexTarget::ShapeInside => self.edit_shape(cx, |s| s.fill = color),
            HexTarget::ShapeEdge => self.edit_shape(cx, |s| s.border = color),
            HexTarget::Slide => {
                self.design_edit(cx, |slide, _| slide.fill = color.map(Fill::Color))
            }
            HexTarget::BlendFrom | HexTarget::BlendTo => self.design_edit(cx, |slide, _| {
                if let (Some(Fill::Gradient { from, to, .. }), Some(color)) =
                    (slide.fill.as_mut(), color)
                {
                    *(if target == HexTarget::BlendFrom {
                        from
                    } else {
                        to
                    }) = color;
                }
            }),
        }
    }

    /// Adds the editor's key handlers to the window's root.
    pub(crate) fn design_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        let root = if self.design.is_some() && self.screen_is_prepare() && !self.words_mode {
            root.key_context(CONTEXT)
        } else {
            root
        };
        // Escape closes an open right-click menu before it does anything else.
        let root = root
            .capture_action(cx.listener(|this, _: &Deselect, _, cx| this.close_context(cx)))
            .capture_action(cx.listener(|this, _: &text_edit::Done, _, cx| this.close_context(cx)));
        root.on_action(cx.listener(|this, _: &NudgeLeft, _, cx| this.nudge(-NUDGE, 0.0, cx)))
            .on_action(cx.listener(|this, _: &NudgeRight, _, cx| this.nudge(NUDGE, 0.0, cx)))
            .on_action(cx.listener(|this, _: &NudgeUp, _, cx| this.nudge(0.0, -NUDGE, cx)))
            .on_action(cx.listener(|this, _: &NudgeDown, _, cx| this.nudge(0.0, NUDGE, cx)))
            .on_action(
                cx.listener(|this, _: &NudgeLeftFar, _, cx| this.nudge(-NUDGE * 10.0, 0.0, cx)),
            )
            .on_action(
                cx.listener(|this, _: &NudgeRightFar, _, cx| this.nudge(NUDGE * 10.0, 0.0, cx)),
            )
            .on_action(
                cx.listener(|this, _: &NudgeUpFar, _, cx| this.nudge(0.0, -NUDGE * 10.0, cx)),
            )
            .on_action(
                cx.listener(|this, _: &NudgeDownFar, _, cx| this.nudge(0.0, NUDGE * 10.0, cx)),
            )
            .on_action(cx.listener(|this, _: &DeleteElement, _, cx| this.delete_selected(cx)))
            .on_action(cx.listener(|this, _: &DuplicateElement, _, cx| this.duplicate_selected(cx)))
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo_redo(false, cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.undo_redo(true, cx)))
            .on_action(cx.listener(|this, _: &Deselect, _, cx| {
                // From the cells to the table, and then to nothing.
                match this.design.as_mut().and_then(|d| d.cells.take()) {
                    Some(_) => cx.notify(),
                    None => this.select(None, cx),
                }
            }))
            .on_action(cx.listener(|this, _: &CutElements, _, cx| this.copy_design(true, cx)))
            .on_action(cx.listener(|this, _: &CopyElements, _, cx| this.copy_design(false, cx)))
            .on_action(cx.listener(|this, _: &PasteElements, window, cx| {
                this.paste_design(false, window, cx)
            }))
            // The text box whose words are typed on the slide hands these
            // on, because words are copied with their look.
            .on_action(cx.listener(|this, _: &text_edit::Cut, _, cx| this.copy_design(true, cx)))
            .on_action(cx.listener(|this, _: &text_edit::Copy, _, cx| this.copy_design(false, cx)))
            .on_action(cx.listener(|this, _: &text_edit::Paste, window, cx| {
                this.paste_design(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &text_edit::PastePlain, window, cx| {
                this.paste_design(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| this.select_all(cx)))
            .on_action(cx.listener(|this, _: &Bold, _, cx| this.toggle_bold(cx)))
            .on_action(cx.listener(|this, _: &Italic, _, cx| this.toggle_italic(cx)))
            .on_action(cx.listener(|this, _: &Underline, _, cx| this.toggle_underline(cx)))
    }

    pub(crate) fn delete_selected(&mut self, cx: &mut Context<Self>) {
        if self.empty_cells(cx) {
            return;
        }
        let picked = self.picked(cx);
        let layout = self.designing_layout(cx);
        self.design_edit(cx, |slide, _| {
            if !layout {
                keep_names(slide);
            }
            for i in picked.iter().rev() {
                if *i < slide.elements.len() {
                    slide.elements.remove(*i);
                }
            }
        });
        self.select(None, cx);
    }

    pub(crate) fn duplicate_selected(&mut self, cx: &mut Context<Self>) {
        let picked = self.picked(cx);
        let layout = self.designing_layout(cx);
        let mut added = Vec::new();
        self.design_edit(cx, |slide, _| {
            let first = slide.elements.len();
            if !layout {
                keep_names(slide);
            }
            let next_group = slide
                .elements
                .iter()
                .filter_map(|e| e.group)
                .max()
                .unwrap_or(0)
                + 1;
            for i in &picked {
                let mut copy = slide.elements[*i].clone();
                copy.bounds.x += 0.02;
                copy.bounds.y += 0.02;
                copy.locked = false;
                copy.group = copy.group.map(|_| next_group);
                slide.elements.push(copy);
                added.push(slide.elements.len() - 1);
            }
            if !layout {
                name_copies(slide, first);
            }
        });
        if let Some(design) = self.design.as_mut()
            && !added.is_empty()
        {
            design.selected = added.first().copied();
            design.also = added;
        }
        cx.notify();
    }

    /// Moves the selected element `by` places in the stacking order
    /// (towards the front for positive); `None` goes to the very front or
    /// back.
    pub(crate) fn restack(&mut self, by: Option<i32>, front: bool, cx: &mut Context<Self>) {
        let layout = self.designing_layout(cx);
        let mut moved_to = None;
        self.design_edit(cx, |slide, selected| {
            if !layout {
                keep_names(slide);
            }
            let Some(i) = selected.filter(|i| *i < slide.elements.len()) else {
                return;
            };
            let last = slide.elements.len() - 1;
            let to = match by {
                Some(by) => (i as i32 + by).clamp(0, last as i32) as usize,
                None if front => last,
                None => 0,
            };
            let element = slide.elements.remove(i);
            slide.elements.insert(to, element);
            moved_to = Some(to);
        });
        if moved_to.is_some() {
            self.select(moved_to, cx);
        }
    }

    pub(crate) fn design_canvas(
        &self,
        s: &Slide,
        canvas: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let design = self.design.as_ref().expect("open");
        let width = f32::from(canvas.width);
        let height = f32::from(canvas.height);
        let backdrop = self.slide_backdrop(s, cx);
        let store = design.canvas.clone();
        let me = cx.entity().downgrade();
        let dragging = design.drag.is_some() || design.line.is_some();
        // Draws nothing; keeps where the canvas is, and follows drags
        // outside it.
        let tracker = gpui::canvas(
            move |bounds, _, _| {
                *store.borrow_mut() = bounds;
            },
            move |_, (), window, _| {
                if !dragging {
                    return;
                }
                let me2 = me.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        let _ = me.update(cx, |this, cx| {
                            // A release the editor didn't see ends the drag.
                            if e.pressed_button == Some(MouseButton::Left) {
                                this.drag_to(e.position, e.modifiers, cx)
                            } else {
                                this.end_drag(None, window, cx)
                            }
                        });
                    }
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        let _ =
                            me2.update(cx, |this, cx| this.end_drag(Some(e.position), window, cx));
                    }
                });
            },
        )
        .absolute()
        .size_full();
        let mut overlay = div()
            .id("design-overlay")
            .absolute()
            .top_0()
            .left_0()
            .w(px(width))
            .h(px(height))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, window, cx| {
                    this.end_drag(Some(e.position), window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.select(None, cx);
                    window.focus(&this.focus, cx);
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down(MouseButton::Right, cx.listener(Self::open_editor_menu))
            .child(tracker)
            .children(self.guide_grips(canvas, cx));
        for (index, element) in s.elements.iter().enumerate() {
            if element.hidden {
                continue;
            }
            let b = reach(element);
            let (own, turn) = (element.bounds, element.turn);
            overlay = overlay.child(
                div()
                    .id(ElementId::Name(format!("design-el-{index}").into()))
                    .absolute()
                    .left(px(b.x * width))
                    .top(px(b.y * height))
                    .w(px(b.width * width))
                    .h(px(b.height * height))
                    .when(!element.locked, |d| d.cursor_move())
                    .when(turn == 0.0, |d| {
                        d.hover(|d| d.border_1().border_color(theme::line_strong()))
                    })
                    // Also where it hangs over the slide's edge.
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::open_editor_menu))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            // Beside a turned box is what lies under it.
                            if !this.is_on(own, turn, e.position) {
                                return;
                            }
                            cx.stop_propagation();
                            window.focus(&this.focus, cx);
                            this.start_drag(index, Handle::Move, e, cx);
                        }),
                    ),
            );
        }
        // The boxes of a stage layout can be empty just now, so they show
        // where they are.
        if self.designing_layout(cx) {
            for e in s.elements.iter().filter(|e| !e.hidden) {
                if e.turn != 0.0 {
                    overlay = overlay.child(outline(e, canvas, theme::slate()));
                    continue;
                }
                let b = e.bounds;
                overlay = overlay.child(
                    div()
                        .absolute()
                        .left(px(b.x * width))
                        .top(px(b.y * height))
                        .w(px(b.width * width))
                        .h(px(b.height * height))
                        .border_1()
                        .border_dashed()
                        .border_color(theme::slate()),
                );
            }
        }
        // The rest of a multiple selection: outlined, without knobs.
        for i in &design.also {
            if Some(*i) == design.selected {
                continue;
            }
            if let Some(e) = s.elements.get(*i) {
                overlay = overlay.child(outline(e, canvas, theme::soft_gold()));
            }
        }
        overlay = overlay.children(self.guide_lines(canvas, cx));
        for (upright, at) in &design.guides {
            let line = div().absolute().bg(theme::warm_gold());
            overlay = overlay.child(if *upright {
                line.left(px(at * width)).top_0().w(px(1.0)).h(px(height))
            } else {
                line.top(px(at * height)).left_0().h(px(1.0)).w(px(width))
            });
        }
        if let Some(index) = design.selected
            && let Some(element) = s.elements.get(index)
        {
            let b = element.bounds;
            let (x, y, w, h) = (
                b.x * width,
                b.y * height,
                b.width * width,
                b.height * height,
            );
            let editing = design.editing_words == Some(index);
            overlay = overlay.child(outline(
                element,
                canvas,
                if element.locked {
                    theme::slate()
                } else {
                    theme::preview_blue()
                },
            ));
            overlay = overlay.children(self.table_overlay(element, index, canvas, cx));
            let in_cells = self.picked_cells(cx).is_some();
            if editing || in_cells {
                // In a table, the words of one cell are typed.
                let typed = if table_in(element).is_some() {
                    self.typed_cell(element, cx)
                } else {
                    Some(element.clone())
                };
                let typed = typed.filter(|_| editing);
                let around = reach(typed.as_ref().unwrap_or(element));
                if let Some(typed) = &typed
                    && let Some(text) = typed.text_box().cloned()
                {
                    let size = gpui::size(
                        px(typed.bounds.width * width),
                        px(typed.bounds.height * height),
                    );
                    self.design_words.update(cx, |e, _| {
                        e.set_on_slide(text, height, (element.turn, size))
                    });
                }
                let (ax, ay, aw, ah) = (
                    around.x * width,
                    around.y * height,
                    around.width * width,
                    around.height * height,
                );
                // The box's edges still move it while its words are typed.
                const EDGE: f32 = 6.0;
                let edges = if element.turn == 0.0 {
                    vec![
                        (x - EDGE, y - EDGE, w + EDGE * 2.0, EDGE),
                        (x - EDGE, y + h, w + EDGE * 2.0, EDGE),
                        (x - EDGE, y, EDGE, h),
                        (x + w, y, EDGE, h),
                    ]
                } else {
                    vec![(ax - EDGE, ay - EDGE, aw + EDGE * 2.0, ah + EDGE * 2.0)]
                };
                let (ex, ey) = (EDGE / width, EDGE / height);
                let outer = Rect {
                    x: b.x - ex,
                    y: b.y - ey,
                    width: b.width + ex * 2.0,
                    height: b.height + ey * 2.0,
                };
                let turn = element.turn;
                for (n, (ex, ey, ew, eh)) in edges.into_iter().enumerate() {
                    overlay = overlay.child(
                        div()
                            .id(ElementId::Name(format!("design-edge-{n}").into()))
                            .absolute()
                            .left(px(ex))
                            .top(px(ey))
                            .w(px(ew))
                            .h(px(eh))
                            .cursor_move()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                                    if !this.is_on(outer, turn, e.position) {
                                        return;
                                    }
                                    cx.stop_propagation();
                                    window.focus(&this.focus, cx);
                                    this.start_drag(index, Handle::Move, e, cx);
                                    if let Some(drag) =
                                        this.design.as_mut().and_then(|d| d.drag.as_mut())
                                    {
                                        drag.edge = true;
                                    }
                                }),
                            ),
                    );
                }
                // Last, so that clicks on the words reach them first.
                overlay = overlay.children(typed.map(|_| {
                    div()
                        .absolute()
                        .left(px(ax))
                        .top(px(ay))
                        .w(px(aw))
                        .h(px(ah))
                        .child(self.design_words.clone())
                }));
            }
            if !element.locked && design.also.iter().all(|i| *i == index) {
                const KNOB: f32 = 9.0;
                /// How far above the box the knob that turns it is.
                const ABOVE: f32 = 26.0;
                let (mx, my) = (x + w / 2.0, y + h / 2.0);
                // Where a place given from the box's middle is seen.
                let seen = |dx: f32, dy: f32| {
                    let (dx, dy) = turned_by((dx, dy), element.turn);
                    (mx + dx, my + dy)
                };
                let turning = design
                    .drag
                    .as_ref()
                    .is_some_and(|d| d.handle == Handle::Turn);
                // Pictures of the live screen and effects can't be turned.
                let turns = !element.source.as_ref().is_some_and(BoxContent::is_picture)
                    && !matches!(element.kind, ElementKind::Effect(_));
                if turns && !editing {
                    let (tx, ty) = seen(0.0, -h / 2.0 - ABOVE);
                    let ends = [seen(0.0, -h / 2.0), (tx, ty)];
                    overlay = overlay
                        .child(strokes(vec![ends], theme::preview_blue()))
                        .child(
                            div()
                                .id("design-knob-turn")
                                .absolute()
                                .left(px(tx - 9.0))
                                .top(px(ty - 9.0))
                                .size(px(18.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .bg(theme::soft_white())
                                .border_1()
                                .border_color(theme::preview_blue())
                                .cursor_grab()
                                .when(!turning, |d| {
                                    d.tooltip(|_, cx| {
                                        crate::present::tooltip_view(
                                            t("Drag to rotate. Hold Shift for steps of 15\u{00b0}.")
                                                .into(),
                                            cx,
                                        )
                                    })
                                })
                                .child(crate::icons::icon("rotate-cw", 11.0, theme::ink()))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                                        cx.stop_propagation();
                                        window.focus(&this.focus, cx);
                                        this.start_drag(index, Handle::Turn, e, cx);
                                    }),
                                ),
                        );
                    if turning {
                        overlay = overlay.child(
                            div()
                                .absolute()
                                .left(px(tx + 16.0))
                                .top(px(ty - 12.0))
                                .px_2()
                                .py(px(2.0))
                                .rounded_md()
                                .bg(theme::raised())
                                .border_1()
                                .border_color(theme::line_strong())
                                .text_size(px(12.0))
                                .child(format!("{}\u{00b0}", element.turn)),
                        );
                    }
                }
                for handle in Handle::RESIZE {
                    let (fx, fy) = handle.spot();
                    let (kx, ky) = seen(w * (fx - 0.5), h * (fy - 0.5));
                    overlay = overlay.child(
                        div()
                            .id(ElementId::Name(format!("design-knob-{handle:?}").into()))
                            .absolute()
                            .left(px(kx - KNOB / 2.0))
                            .top(px(ky - KNOB / 2.0))
                            .w(px(KNOB))
                            .h(px(KNOB))
                            .bg(theme::soft_white())
                            .border_1()
                            .border_color(theme::preview_blue())
                            .cursor(resize_cursor(fx - 0.5, fy - 0.5, element.turn))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    window.focus(&this.focus, cx);
                                    this.start_drag(index, handle, e, cx);
                                }),
                            ),
                    );
                }
            }
        }
        // Painted with the bullet of the empty line that is being typed.
        let typed = design.editing_words.and_then(|index| {
            let at = self.design_words.read(cx).cursor_offset();
            let mut typed = s.clone();
            let text = typed.elements.get_mut(index)?.text_box_mut()?;
            *text = slide::with_marker(text, at)?;
            Some(typed)
        });
        let s = typed.as_ref().unwrap_or(s);
        // The box being typed in shows all its words just as they are typed,
        // also those that don't fit in it, and variables by their names.
        let (raw, without) = match design
            .editing_words
            .and_then(|i| Some((i, s.elements.get(i)?)))
        {
            Some((index, element)) => {
                let mut without = s.clone();
                without.elements[index].hidden = true;
                (Some(slide::draw(element, width, height)), Some(without))
            }
            None => (None, None),
        };
        let s = without.as_ref().unwrap_or(s);
        // One that is picked moves, to see what its settings do.
        let moves = self.effect_picked(cx);
        crate::visual_effects::move_all(moves);
        if moves {
            self.previews_moving.set(true);
        }
        let picture = if self.designing_overlay(cx) {
            self.overlay_picture(s, width, cx)
        } else if self.designing_layout(cx) {
            // A stage layout is shown with what it would show now.
            self.layout_picture(&lucerna_core::Layout::custom("", s), width, cx)
        } else {
            match self.ui.trying {
                None => slide::canvas_with_video(&s.elements, s.fill, backdrop, canvas),
                Some(since) => {
                    let elapsed = since.elapsed().as_millis() as u32;
                    let height = f32::from(canvas.height);
                    slide::canvas_with_video(&[], s.fill, backdrop, canvas).children(
                        s.elements
                            .iter()
                            .filter(|e| !e.hidden)
                            .map(|e| slide::draw_coming_in(e, width, height, elapsed, 1.0)),
                    )
                }
            }
        };
        // What hangs over the slide's edge or is parked beside it, faint,
        // since no output shows it. The slide itself covers the rest.
        let beside = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .opacity(0.45)
            .children(
                s.elements
                    .iter()
                    .filter(|e| !e.hidden && sticks_out(e))
                    .map(|e| slide::draw(e, width, height)),
            );
        crate::visual_effects::move_all(false);
        div()
            .id("design-canvas")
            .relative()
            .flex_none()
            .shadow_lg()
            .drag_over::<crate::media_library::MediaDrag>(|s, _, _, _| {
                s.border_color(theme::preview_blue())
            })
            .on_drop(
                cx.listener(|this, drag: &crate::media_library::MediaDrag, _, cx| {
                    this.drop_media(&drag.path, false, cx)
                }),
            )
            .drag_over::<crate::run_list::TemplateDrag>(|s, _, _, _| {
                s.border_color(theme::preview_blue())
            })
            .on_drop(
                cx.listener(|this, drag: &crate::run_list::TemplateDrag, _, cx| {
                    this.use_template(&drag.0, false, cx)
                }),
            )
            .child(beside)
            .child(picture)
            .children(raw)
            .child(overlay)
    }

    /// Whether a place in the window is on a box that is turned.
    pub(crate) fn is_on(&self, b: Rect, turn: f32, at: Point<Pixels>) -> bool {
        let Some(design) = self.design.as_ref() else {
            return false;
        };
        let canvas = *design.canvas.borrow();
        let (width, height) = (f32::from(canvas.size.width), f32::from(canvas.size.height));
        let from = at - canvas.origin;
        let from = (
            f32::from(from.x) - (b.x + b.width / 2.0) * width,
            f32::from(from.y) - (b.y + b.height / 2.0) * height,
        );
        let (x, y) = turned_by(from, -turn);
        x.abs() <= b.width * width / 2.0 + 1.0 && y.abs() <= b.height * height / 2.0 + 1.0
    }

    /// Moves the element at `from` to where `to` is now.
    pub(crate) fn move_layer(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let layout = self.designing_layout(cx);
        let mut moved = false;
        self.design_edit(cx, |slide, _| {
            if !layout {
                keep_names(slide);
            }
            if from != to && from < slide.elements.len() && to < slide.elements.len() {
                let element = slide.elements.remove(from);
                slide.elements.insert(to, element);
                moved = true;
            }
        });
        if moved {
            self.select(Some(to), cx);
        }
    }
}

/// The arrows for a knob on this side of the box's middle, as it is turned.
fn resize_cursor(x: f32, y: f32, turn: f32) -> gpui::CursorStyle {
    let (x, y) = turned_by((x, y), turn);
    let eighth = (y.atan2(x).to_degrees() / 45.0).round() as i32;
    match eighth.rem_euclid(4) {
        0 => gpui::CursorStyle::ResizeLeftRight,
        1 => gpui::CursorStyle::ResizeUpLeftDownRight,
        2 => gpui::CursorStyle::ResizeUpDown,
        _ => gpui::CursorStyle::ResizeUpRightDownLeft,
    }
}

/// Lines from place to place on the canvas.
fn strokes(lines: Vec<[(f32, f32); 2]>, color: gpui::Hsla) -> Div {
    div().absolute().top_0().left_0().size_full().child(
        gpui::canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                for [a, b] in &lines {
                    let at = |p: &(f32, f32)| bounds.origin + gpui::point(px(p.0), px(p.1));
                    let mut path = gpui::PathBuilder::stroke(px(1.0));
                    path.move_to(at(a));
                    path.line_to(at(b));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                }
            },
        )
        .size_full(),
    )
}

/// The edges of an element on a canvas of this size.
pub(crate) fn outline(e: &Element, canvas: gpui::Size<Pixels>, color: gpui::Hsla) -> Div {
    let (width, height) = (f32::from(canvas.width), f32::from(canvas.height));
    let b = e.bounds;
    let (w, h) = (b.width * width, b.height * height);
    if e.turn == 0.0 {
        return div()
            .absolute()
            .left(px(b.x * width - 1.0))
            .top(px(b.y * height - 1.0))
            .w(px(w + 2.0))
            .h(px(h + 2.0))
            .border_1()
            .border_color(color);
    }
    let middle = (b.x * width + w / 2.0, b.y * height + h / 2.0);
    let corner = |x: f32, y: f32| {
        let (x, y) = turned_by((x * w, y * h), e.turn);
        (middle.0 + x, middle.1 + y)
    };
    let corners = [
        corner(-0.5, -0.5),
        corner(0.5, -0.5),
        corner(0.5, 0.5),
        corner(-0.5, 0.5),
    ];
    let lines = (0..4).map(|n| [corners[n], corners[(n + 1) % 4]]).collect();
    strokes(lines, color)
}

/// Zooms the crop in (`by` > 1) or out around its center.
pub(crate) fn zoom_crop(p: &mut Picture, by: f32) {
    let c = p.crop;
    let (cx, cy) = (c.x + c.width / 2.0, c.y + c.height / 2.0);
    let w = (c.width / by).clamp(0.05, 1.0);
    let h = (c.height / by).clamp(0.05, 1.0);
    p.crop = Rect {
        x: (cx - w / 2.0).clamp(0.0, 1.0 - w),
        y: (cy - h / 2.0).clamp(0.0, 1.0 - h),
        width: w,
        height: h,
    };
}

/// any is within `reach`: (shift, the guide's position).
pub(crate) fn snap_axis(edges: [f32; 3], targets: &[f32], reach: f32) -> Option<(f32, f32)> {
    let mut best: Option<(f32, f32)> = None;
    for edge in edges {
        for &t in targets {
            let d = t - edge;
            if d.abs() <= reach && best.is_none_or(|(b, _)| d.abs() < b.abs()) {
                best = Some((d, t));
            }
        }
    }
    best
}

/// Where the edges are that a knob at `spot` of a box moves, as the box is
/// seen after quarter turns: the upright one and the level one.
fn moving_edges(spot: (f32, f32), bounds: Rect, turn: f32) -> (Option<f32>, Option<f32>) {
    let (x, y) = turned_by((spot.0 - 0.5, spot.1 - 0.5), turn);
    let seen = bounds.turned(turn, slide::ASPECT);
    let edge = |side: f32, from: f32, size: f32| match side {
        s if s < -0.25 => Some(from),
        s if s > 0.25 => Some(from + size),
        _ => None,
    };
    (edge(x, seen.x, seen.width), edge(y, seen.y, seen.height))
}

/// Left, center and right of a box (or top, middle and bottom).
pub(crate) fn edges_x(r: Rect) -> [f32; 3] {
    [r.x, r.x + r.width / 2.0, r.x + r.width]
}

pub(crate) fn edges_y(r: Rect) -> [f32; 3] {
    [r.y, r.y + r.height / 2.0, r.y + r.height]
}

/// The box around all of `rects`.
fn union(rects: &[Rect]) -> Option<Rect> {
    let first = *rects.first()?;
    let (mut l, mut t) = (first.x, first.y);
    let (mut r, mut b) = (first.x + first.width, first.y + first.height);
    for x in rects {
        l = l.min(x.x);
        t = t.min(x.y);
        r = r.max(x.x + x.width);
        b = b.max(x.y + x.height);
    }
    Some(Rect {
        x: l,
        y: t,
        width: r - l,
        height: b - t,
    })
}

/// Ways to line things up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Align {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

/// Lines `rects` up with the box around them, or with the slide when
/// there is only one.
pub(crate) fn align(rects: &mut [Rect], how: Align) {
    let area = if rects.len() < 2 {
        Rect::FULL
    } else {
        union(rects).unwrap_or(Rect::FULL)
    };
    for r in rects.iter_mut() {
        match how {
            Align::Left => r.x = area.x,
            Align::Center => r.x = area.x + (area.width - r.width) / 2.0,
            Align::Right => r.x = area.x + area.width - r.width,
            Align::Top => r.y = area.y,
            Align::Middle => r.y = area.y + (area.height - r.height) / 2.0,
            Align::Bottom => r.y = area.y + area.height - r.height,
        }
    }
}

/// Spreads `rects` so the gaps between them are equal, keeping the first
/// and last in place (across, or down).
pub(crate) fn space_evenly(rects: &mut [Rect], across: bool) {
    if rects.len() < 3 {
        return;
    }
    let pos = |r: &Rect| if across { r.x } else { r.y };
    let len = |r: &Rect| if across { r.width } else { r.height };
    let mut order: Vec<usize> = (0..rects.len()).collect();
    order.sort_by(|a, b| pos(&rects[*a]).total_cmp(&pos(&rects[*b])));
    let first = rects[order[0]];
    let last = rects[*order.last().expect("three")];
    let total: f32 = rects.iter().map(len).sum();
    let span = pos(&last) + len(&last) - pos(&first);
    let gap = (span - total) / (rects.len() - 1) as f32;
    let mut at = pos(&first);
    for i in order {
        let r = &mut rects[i];
        if across {
            r.x = at;
        } else {
            r.y = at;
        }
        at += len(r) + gap;
    }
}

/// How far (in pixels) an edge or center is pulled onto a guide.
const SNAP_PX: f32 = 6.0;

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect {
        x: 0.2,
        y: 0.2,
        width: 0.4,
        height: 0.4,
    };

    #[test]
    fn handles_move_and_resize_the_right_edges() {
        let moved = Handle::Move.apply(R, 0.1, -0.1);
        assert!((moved.x - 0.3).abs() < 1e-6 && (moved.y - 0.1).abs() < 1e-6);
        let wider = Handle::Right.apply(R, 0.1, 0.5);
        assert!((wider.width - 0.5).abs() < 1e-6 && (wider.height - 0.4).abs() < 1e-6);
        let corner = Handle::TopLeft.apply(R, 0.1, 0.1);
        assert!((corner.x - 0.3).abs() < 1e-6 && (corner.width - 0.3).abs() < 1e-6);
        // Dragging past the other edge stops at the smallest size.
        let tiny = Handle::Left.apply(R, 1.0, 0.0);
        assert!((tiny.width - SMALLEST).abs() < 1e-6);
    }

    #[test]
    fn a_turned_box_keeps_its_other_side_while_resized() {
        // Upside down, the right edge is on the left.
        let wider = Handle::Right.apply_turned(R, -0.1, 0.0, 180.0);
        assert!((wider.width - 0.5).abs() < 1e-5 && (wider.x - 0.1).abs() < 1e-5);
        // On its side, the right edge is at the bottom.
        let longer = Handle::Right.apply_turned(R, 0.0, 0.1, 90.0);
        assert!((longer.width - 0.4 - 0.1 / slide::ASPECT).abs() < 1e-5);
        let top = |r: Rect| r.turned(90.0, slide::ASPECT).y;
        assert!((top(longer) - top(R)).abs() < 1e-5);
    }

    #[test]
    fn turning_holds_at_eighths_and_goes_in_steps() {
        assert_eq!(turn_to((0.0, -10.0), false, true), 0.0);
        assert_eq!(turn_to((10.0, 0.2), false, true), 90.0);
        assert_eq!(turn_to((10.0, 0.2), false, false), 91.0);
        assert_eq!(turn_to((-10.0, -4.0), true, true), 285.0);
    }

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect {
            x,
            y,
            width: w,
            height: h,
        }
    }

    #[test]
    fn a_turned_box_moves_the_edges_one_sees() {
        let b = r(0.2, 0.4, 0.4, 0.2);
        let seen = b.turned(270.0, slide::ASPECT);
        // At 270 degrees the left knob is at the bottom.
        let (x, y) = moving_edges((0.0, 0.5), b, 270.0);
        assert!(x.is_none());
        assert!((y.unwrap() - (seen.y + seen.height)).abs() < 1e-4);
        assert_eq!(
            moving_edges((1.0, 0.5), b, 0.0),
            (Some(b.x + b.width), None)
        );
    }

    #[test]
    fn edges_and_centers_snap_to_the_nearest_guide() {
        // The box's center (0.49) is near the slide's middle.
        let snap = snap_axis(edges_x(r(0.39, 0.0, 0.2, 0.1)), &[0.0, 0.5, 1.0], 0.02);
        let (shift, line) = snap.unwrap();
        assert!((shift - 0.01).abs() < 1e-6 && line == 0.5);
        assert!(snap_axis(edges_x(r(0.3, 0.0, 0.1, 0.1)), &[0.0, 1.0], 0.02).is_none());
    }

    #[test]
    fn align_and_space_evenly() {
        let mut rects = [r(0.1, 0.1, 0.2, 0.1), r(0.5, 0.3, 0.1, 0.1)];
        align(&mut rects, Align::Right);
        assert!((rects[0].x - 0.4).abs() < 1e-6 && (rects[1].x - 0.5).abs() < 1e-6);
        let mut one = [r(0.1, 0.1, 0.2, 0.2)];
        align(&mut one, Align::Middle);
        assert!((one[0].y - 0.4).abs() < 1e-6);
        let mut row = [
            r(0.0, 0.0, 0.1, 0.1),
            r(0.8, 0.0, 0.2, 0.1),
            r(0.15, 0.0, 0.1, 0.1),
        ];
        space_evenly(&mut row, true);
        // Gaps: (1.0 - 0.4) / 2 = 0.3, so the middle one starts at 0.4.
        assert!((row[2].x - 0.4).abs() < 1e-6 && (row[1].x - 0.8).abs() < 1e-6);
    }

    #[test]
    fn crop_zoom_stays_inside_the_picture() {
        let mut p = Picture::new("a.png");
        zoom_crop(&mut p, 2.0);
        assert!((p.crop.width - 0.5).abs() < 1e-6 && (p.crop.x - 0.25).abs() < 1e-6);
        for _ in 0..10 {
            zoom_crop(&mut p, 0.5);
        }
        assert_eq!(p.crop, Rect::FULL);
    }
}
