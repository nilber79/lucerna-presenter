//! The slide editor on the Prepare screen: a slide's text boxes, pictures
//! and shapes are placed and changed on a canvas, with a panel of settings
//! for whatever is selected, and undo and redo for every change.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    App, Bounds, Context, Div, ElementId, FontWeight, KeyBinding, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathPromptOptions, Pixels, Point, Render, SharedString, Stateful,
    Window, actions, div, prelude::*, px, size,
};
use lucerna_core::{
    Color, Cursor, Element, ElementKind, Fill, HAlign, ListKind, Picture, PictureFit, Rect,
    RunFormat, Shape, ShapeKind, Slide, Slot, Template, TextBox, TextStyle, VAlign, WORDS,
};

use crate::{
    operator::OperatorWindow,
    present::{caption, tooltip_view},
    slide,
    text_edit::EditorEvent,
    theme,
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
        /// Copy what is selected, to paste on this or another slide.
        CopyElements,
        /// Paste what was copied.
        PasteElements,
        /// Select everything on the slide.
        SelectAll,
    ]
);

/// Binds the editor's keys. Call after the show keys, so these win while
/// a slide is being designed.
pub fn bind_keys(cx: &mut App) {
    let ctx = Some(CONTEXT);
    #[cfg(target_os = "macos")]
    let (undo, redo, redo2, dup, copy, paste, all) = (
        "cmd-z",
        "cmd-shift-z",
        "cmd-y",
        "cmd-d",
        "cmd-c",
        "cmd-v",
        "cmd-a",
    );
    #[cfg(not(target_os = "macos"))]
    let (undo, redo, redo2, dup, copy, paste, all) = (
        "ctrl-z",
        "ctrl-shift-z",
        "ctrl-y",
        "ctrl-d",
        "ctrl-c",
        "ctrl-v",
        "ctrl-a",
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
        KeyBinding::new(copy, CopyElements, ctx),
        KeyBinding::new(paste, PasteElements, ctx),
        KeyBinding::new(all, SelectAll, ctx),
        // Not show keys while designing.
        KeyBinding::new("space", gpui::NoAction, ctx),
        KeyBinding::new("pageup", gpui::NoAction, ctx),
        KeyBinding::new("pagedown", gpui::NoAction, ctx),
    ]);
}

/// A nudge: one step is half a percent of the slide; Shift moves five.
const NUDGE: f32 = 0.005;

/// The smallest an element can be made, as a share of the slide.
const SMALLEST: f32 = 0.01;

/// Colors offered for words, shapes and slides.
const SWATCHES: [(u8, u8, u8, &str); 12] = [
    (255, 255, 255, "White"),
    (0, 0, 0, "Black"),
    (0xf5, 0xa6, 0x23, "Gold"),
    (0x07, 0x16, 0x29, "Navy"),
    (0x0d, 0x20, 0x38, "Deep blue"),
    (0x1f, 0x5f, 0xa8, "Blue"),
    (0x1b, 0x3a, 0x2b, "Dark green"),
    (0x2e, 0x8b, 0x57, "Green"),
    (0x8b, 0x1e, 0x2d, "Deep red"),
    (0xc0, 0x39, 0x2b, "Red"),
    (0x6c, 0x75, 0x7d, "Gray"),
    (0xf5, 0xf0, 0xe1, "Cream"),
];

/// Two-color blends offered for slides: (from, to, name).
/// A color as red, green and blue.
type Rgb = (u8, u8, u8);

const GRADIENTS: [(Rgb, Rgb, &str); 4] = [
    ((0x0d, 0x20, 0x38), (0x07, 0x16, 0x29), "Night"),
    ((0xf5, 0xa6, 0x23), (0x8b, 0x1e, 0x2d), "Sunset"),
    ((0x2e, 0x8b, 0x57), (0x0b, 0x24, 0x1a), "Forest"),
    ((0x3a, 0x4a, 0x5e), (0x0a, 0x0a, 0x0a), "Slate"),
];

/// What a drag on the canvas is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handle {
    Move,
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
            Handle::Move => (0.5, 0.5),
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
    /// Other selected elements that move with it.
    others: Vec<(usize, Rect)>,
    /// The slide before the drag, put on the undo list once it moves.
    before: Slide,
    moved: bool,
}

/// The slide editor's state while it is open.
pub(crate) struct Design {
    /// The slide being designed.
    pub cursor: Cursor,
    /// The selected element, by index: the one the settings panel shows.
    selected: Option<usize>,
    /// Other elements selected with it (Shift+click, groups).
    also: Vec<usize>,
    /// Guide lines shown while a drag snaps: (upright, position).
    guides: Vec<(bool, f32)>,
    drag: Option<Drag>,
    /// Earlier versions of slides, newest last.
    undo: Vec<(Cursor, Slide)>,
    redo: Vec<(Cursor, Slide)>,
    /// Where the canvas was last drawn, in window coordinates.
    canvas: Rc<RefCell<Bounds<Pixels>>>,
    shape_menu_open: bool,
    template_menu_open: bool,
    /// The text box whose words are being typed on the canvas.
    editing_words: Option<usize>,
    /// Words chosen in a text box (element, bytes): word settings change
    /// only them until "Whole box".
    chosen: Option<(usize, std::ops::Range<usize>)>,
    font_menu_open: bool,
    /// Which color the "#" box sets.
    hex_target: Option<HexTarget>,
}

/// What a typed color code changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HexTarget {
    Words,
    ShapeInside,
    ShapeEdge,
    Slide,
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
            shape_menu_open: false,
            template_menu_open: false,
            editing_words: None,
            chosen: None,
            font_menu_open: false,
            hex_target: None,
        }
    }
}

fn rgb((r, g, b): Rgb) -> Color {
    Color::rgb(r, g, b)
}

impl OperatorWindow {
    /// Opens the slide editor on the slide at `cursor`.
    pub(crate) fn open_design(&mut self, cursor: Cursor, cx: &mut Context<Self>) {
        let keep = self.design.take().map(|d| (d.undo, d.redo));
        let mut design = Design::new(cursor);
        if let Some((undo, redo)) = keep {
            design.undo = undo;
            design.redo = redo;
        }
        self.design = Some(design);
        cx.notify();
    }

    fn design_slide(&self, cx: &App) -> Option<Slide> {
        let design = self.design.as_ref()?;
        let p = self.document.read(cx).presentation();
        p.items
            .get(design.cursor.item)?
            .slides
            .get(design.cursor.slide)
            .cloned()
    }

    /// Changes the slide being designed, keeping the change for undo.
    fn design_edit(
        &mut self,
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
        let cursor = design.cursor;
        design.undo.push((cursor, before));
        design.redo.clear();
        if design.selected.is_some_and(|i| i >= after.elements.len()) {
            design.selected = None;
        }
        let len = after.elements.len();
        design.also.retain(|i| *i < len);
        self.document
            .update(cx, |d, cx| d.set_slide(cursor, after, cx));
        cx.notify();
    }

    /// Every selected element, in stacking order.
    fn picked(&self, cx: &App) -> Vec<usize> {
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
    fn edit_picked(&mut self, cx: &mut Context<Self>, change: impl Fn(&mut Element)) {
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
    fn arrange(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut [Rect])) {
        let picked = self.picked(cx);
        self.design_edit(cx, |slide, _| {
            let movable: Vec<usize> = picked
                .iter()
                .copied()
                .filter(|i| slide.elements.get(*i).is_some_and(|e| !e.locked))
                .collect();
            let mut rects: Vec<Rect> = movable.iter().map(|i| slide.elements[*i].bounds).collect();
            change(&mut rects);
            for (i, r) in movable.into_iter().zip(rects) {
                slide.elements[i].bounds = r;
            }
        });
    }

    fn copy_elements(&mut self, cx: &mut Context<Self>) {
        let picked = self.picked(cx);
        if let Some(slide) = self.design_slide(cx)
            && !picked.is_empty()
        {
            self.design_clipboard = picked.iter().map(|i| slide.elements[*i].clone()).collect();
        }
    }

    fn paste_elements(&mut self, cx: &mut Context<Self>) {
        if self.design_clipboard.is_empty() {
            return;
        }
        let copied = self.design_clipboard.clone();
        let mut added = Vec::new();
        self.design_edit(cx, |slide, _| {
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
        });
        // Keep the copies copied, so a second paste shifts again.
        if let Some(slide) = self.design_slide(cx) {
            self.design_clipboard = added
                .iter()
                .filter_map(|i| slide.elements.get(*i).cloned())
                .collect();
        }
        if let Some(design) = self.design.as_mut() {
            design.selected = added.first().copied();
            design.also = added;
        }
        cx.notify();
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        let len = self.design_slide(cx).map_or(0, |s| s.elements.len());
        if let Some(design) = self.design.as_mut() {
            design.selected = (len > 0).then_some(0);
            design.also = (0..len).collect();
            design.editing_words = None;
        }
        cx.notify();
    }

    fn group_picked(&mut self, cx: &mut Context<Self>) {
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

    fn ungroup_picked(&mut self, cx: &mut Context<Self>) {
        self.edit_picked(cx, |e| e.group = None);
    }

    /// Changes the selected element.
    fn edit_selected(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Element)) {
        self.design_edit(cx, |slide, selected| {
            if let Some(element) = selected.and_then(|i| slide.elements.get_mut(i)) {
                change(element);
            }
        });
    }

    fn edit_text(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut TextBox)) {
        self.edit_selected(cx, |e| {
            if let ElementKind::Text(text) = &mut e.kind {
                change(text);
            }
        });
    }

    fn edit_picture(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Picture)) {
        self.edit_selected(cx, |e| {
            if let ElementKind::Picture(p) = &mut e.kind {
                change(p);
            }
        });
    }

    fn edit_shape(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Shape)) {
        self.edit_selected(cx, |e| {
            if let ElementKind::Shape(s) = &mut e.kind {
                change(s);
            }
        });
    }

    fn undo_redo(&mut self, redo: bool, cx: &mut Context<Self>) {
        let Some(design) = self.design.as_mut() else {
            return;
        };
        let (from, to) = if redo {
            (&mut design.redo, &mut design.undo)
        } else {
            (&mut design.undo, &mut design.redo)
        };
        let Some((cursor, slide)) = from.pop() else {
            return;
        };
        let Some(now) = self
            .document
            .read(cx)
            .presentation()
            .items
            .get(cursor.item)
            .and_then(|i| i.slides.get(cursor.slide))
            .cloned()
        else {
            return;
        };
        to.push((cursor, now));
        design.cursor = cursor;
        if design.selected.is_some_and(|i| i >= slide.elements.len()) {
            design.selected = None;
        }
        design.editing_words = None;
        self.document
            .update(cx, |d, cx| d.set_slide(cursor, slide, cx));
        cx.notify();
    }

    fn nudge(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        self.edit_picked(cx, |e| {
            if !e.locked {
                e.bounds.x += dx;
                e.bounds.y += dy;
            }
        });
    }

    fn add_element(&mut self, kind: ElementKind, bounds: Rect, cx: &mut Context<Self>) {
        let mut index = 0;
        self.design_edit(cx, |slide, _| {
            slide.elements.push(Element::new(kind, bounds));
            index = slide.elements.len() - 1;
        });
        if let Some(design) = self.design.as_mut() {
            design.selected = Some(index);
            design.shape_menu_open = false;
        }
    }

    fn add_picture(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Add a picture".into()),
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

    fn select(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let group_mates = index.map(|i| self.group_mates(i, cx)).unwrap_or_default();
        if let Some(design) = self.design.as_mut() {
            design.selected = index;
            design.also = group_mates;
            design.shape_menu_open = false;
            if design.editing_words.is_some() && design.editing_words != index {
                design.editing_words = None;
            }
            if design.chosen.as_ref().map(|c| c.0) != index {
                design.chosen = None;
            }
            design.font_menu_open = false;
            design.hex_target = None;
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
        let original = element.bounds;
        let locked = element.locked;
        let mates = self.group_mates(index, cx);
        let picked = self.picked(cx);
        let Some(design) = self.design.as_mut() else {
            return;
        };
        design.shape_menu_open = false;
        design.font_menu_open = false;
        design.hex_target = None;
        if design.editing_words.is_some_and(|i| i != index) {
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
        design.drag = (!locked).then_some(Drag {
            handle,
            element: index,
            start: event.position,
            original,
            others,
            before: slide,
            moved: false,
        });
        cx.notify();
    }

    fn drag_to(&mut self, position: Point<Pixels>, free: bool, cx: &mut Context<Self>) {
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
        if !drag.moved && dx.abs() < 2.0 && dy.abs() < 2.0 {
            return;
        }
        let first_move = !drag.moved;
        drag.moved = true;
        let (mut fx, mut fy) = (dx / width, dy / height);
        // Guides: the slide's edges and middle, and the edges and middles
        // of everything that isn't moving.
        let moving: Vec<usize> = std::iter::once(drag.element)
            .chain(drag.others.iter().map(|(i, _)| *i))
            .collect();
        let mut xs = vec![0.0, 0.5, 1.0];
        let mut ys = vec![0.0, 0.5, 1.0];
        for (i, e) in slide.elements.iter().enumerate() {
            if !moving.contains(&i) && !e.hidden {
                xs.extend(edges_x(e.bounds));
                ys.extend(edges_y(e.bounds));
            }
        }
        design.guides.clear();
        let mut bounds = drag.handle.apply(drag.original, fx, fy);
        if !free {
            let reach_x = SNAP_PX / width;
            let reach_y = SNAP_PX / height;
            if drag.handle == Handle::Move {
                let rects: Vec<Rect> = std::iter::once(bounds)
                    .chain(drag.others.iter().map(|(_, r)| Rect {
                        x: r.x + fx,
                        y: r.y + fy,
                        ..*r
                    }))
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
                bounds = drag.handle.apply(drag.original, fx, fy);
            } else {
                // Only the edges the knob moves snap.
                let (sx, sy) = drag.handle.spot();
                let edge_x = if sx == 0.0 {
                    Some(bounds.x)
                } else if sx == 1.0 {
                    Some(bounds.x + bounds.width)
                } else {
                    None
                };
                let edge_y = if sy == 0.0 {
                    Some(bounds.y)
                } else if sy == 1.0 {
                    Some(bounds.y + bounds.height)
                } else {
                    None
                };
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
                bounds = drag.handle.apply(drag.original, fx, fy);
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
        }
        for (i, r) in others {
            if let Some(element) = slide.elements.get_mut(i) {
                element.bounds.x = r.x + fx;
                element.bounds.y = r.y + fy;
            }
        }
        self.document
            .update(cx, |d, cx| d.set_slide(cursor, slide, cx));
        cx.notify();
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(design) = self.design.as_mut()
            && design.drag.take().is_some()
        {
            design.guides.clear();
            cx.notify();
        }
    }

    /// Starts typing a text box's words on the canvas.
    fn edit_words(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(slide) = self.design_slide(cx) else {
            return;
        };
        let Some(words) = slide.elements.get(index).and_then(Element::words) else {
            return;
        };
        let Some(design) = self.design.as_mut() else {
            return;
        };
        design.selected = Some(index);
        design.editing_words = Some(index);
        design.drag = None;
        // One undo step for the whole typing.
        design.undo.push((design.cursor, slide));
        design.redo.clear();
        self.design_words.update(cx, |e, cx| e.set_text(&words, cx));
        let handle = gpui::Focusable::focus_handle(self.design_words.read(cx), cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn design_words_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        let Some(design) = self.design.as_ref() else {
            return;
        };
        let Some(index) = design.editing_words else {
            return;
        };
        let cursor = design.cursor;
        if matches!(event, EditorEvent::Changed) {
            let text = self.design_words.read(cx).text().to_string();
            if let Some(mut slide) = self.design_slide(cx) {
                if let Some(words) = slide
                    .elements
                    .get_mut(index)
                    .and_then(Element::text_box_mut)
                {
                    words.set_text(&text);
                }
                self.document
                    .update(cx, |d, cx| d.set_slide(cursor, slide, cx));
            }
        }
        if matches!(event, EditorEvent::Done | EditorEvent::Left) {
            let range = self.design_words.read(cx).selection();
            if let Some(design) = self.design.as_mut() {
                design.editing_words = None;
                design.chosen = (!range.is_empty()).then_some((index, range));
            }
        }
        cx.notify();
    }

    /// The words chosen in the selected text box, if any: the live
    /// selection while typing, else the last one.
    fn chosen_words(&self, cx: &App) -> Option<std::ops::Range<usize>> {
        let design = self.design.as_ref()?;
        let index = design.selected?;
        let len = self.design_slide(cx)?.elements.get(index)?.words()?.len();
        let range = if design.editing_words == Some(index) {
            self.design_words.read(cx).selection()
        } else {
            design.chosen.as_ref().filter(|c| c.0 == index)?.1.clone()
        };
        (!range.is_empty() && range.end <= len).then_some(range)
    }

    /// Changes a word setting: of the chosen words when there are some,
    /// else of the whole box.
    fn format_words(
        &mut self,
        cx: &mut Context<Self>,
        whole: impl FnOnce(&mut TextStyle),
        part: impl Fn(&mut RunFormat, &TextStyle),
    ) {
        let chosen = self.chosen_words(cx);
        self.edit_text(cx, |t| match chosen {
            Some(range) => {
                let style = t.style.clone();
                t.format_range(range.start, range.end, |f| part(f, &style));
            }
            None => whole(&mut t.style),
        });
    }

    /// The look of the chosen words (their first letter), or of the box.
    fn chosen_look(&self, text: &TextBox, cx: &App) -> TextStyle {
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

    pub(crate) fn design_hex_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        if !matches!(event, EditorEvent::Done | EditorEvent::Left) {
            return;
        }
        let Some(target) = self.design.as_mut().and_then(|d| d.hex_target.take()) else {
            return;
        };
        let text = self.design_hex.read(cx).text().to_string();
        let Some(color) = Color::from_hex(&text) else {
            cx.notify();
            return;
        };
        self.apply_color(target, Some(color), cx);
    }

    fn apply_color(&mut self, target: HexTarget, color: Option<Color>, cx: &mut Context<Self>) {
        match target {
            HexTarget::Words => {
                if let Some(c) = color {
                    self.format_words(cx, |s| s.color = c, |f, _| f.color = Some(c));
                }
            }
            HexTarget::ShapeInside => self.edit_shape(cx, |s| s.fill = color),
            HexTarget::ShapeEdge => self.edit_shape(cx, |s| s.border = color),
            HexTarget::Slide => {
                self.design_edit(cx, |slide, _| slide.fill = color.map(Fill::Color))
            }
        }
    }

    fn open_hex(
        &mut self,
        target: HexTarget,
        current: Option<Color>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(design) = self.design.as_mut() {
            design.hex_target = Some(target);
        }
        let text = current.map(Color::to_hex).unwrap_or_default();
        self.design_hex.update(cx, |e, cx| e.set_text(&text, cx));
        let handle = gpui::Focusable::focus_handle(self.design_hex.read(cx), cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Adds the editor's key handlers to the window's root.
    pub(crate) fn design_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        let root = if self.design.is_some() && self.screen_is_prepare() {
            root.key_context(CONTEXT)
        } else {
            root
        };
        root.on_action(cx.listener(|this, _: &NudgeLeft, _, cx| this.nudge(-NUDGE, 0.0, cx)))
            .on_action(cx.listener(|this, _: &NudgeRight, _, cx| this.nudge(NUDGE, 0.0, cx)))
            .on_action(cx.listener(|this, _: &NudgeUp, _, cx| this.nudge(0.0, -NUDGE, cx)))
            .on_action(cx.listener(|this, _: &NudgeDown, _, cx| this.nudge(0.0, NUDGE, cx)))
            .on_action(
                cx.listener(|this, _: &NudgeLeftFar, _, cx| this.nudge(-NUDGE * 5.0, 0.0, cx)),
            )
            .on_action(
                cx.listener(|this, _: &NudgeRightFar, _, cx| this.nudge(NUDGE * 5.0, 0.0, cx)),
            )
            .on_action(cx.listener(|this, _: &NudgeUpFar, _, cx| this.nudge(0.0, -NUDGE * 5.0, cx)))
            .on_action(
                cx.listener(|this, _: &NudgeDownFar, _, cx| this.nudge(0.0, NUDGE * 5.0, cx)),
            )
            .on_action(cx.listener(|this, _: &DeleteElement, _, cx| this.delete_selected(cx)))
            .on_action(cx.listener(|this, _: &DuplicateElement, _, cx| this.duplicate_selected(cx)))
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo_redo(false, cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.undo_redo(true, cx)))
            .on_action(cx.listener(|this, _: &Deselect, _, cx| this.select(None, cx)))
            .on_action(cx.listener(|this, _: &CopyElements, _, cx| this.copy_elements(cx)))
            .on_action(cx.listener(|this, _: &PasteElements, _, cx| this.paste_elements(cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| this.select_all(cx)))
    }

    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        let picked = self.picked(cx);
        self.design_edit(cx, |slide, _| {
            for i in picked.iter().rev() {
                if *i < slide.elements.len() {
                    slide.elements.remove(*i);
                }
            }
        });
        self.select(None, cx);
    }

    fn duplicate_selected(&mut self, cx: &mut Context<Self>) {
        let picked = self.picked(cx);
        let mut added = Vec::new();
        self.design_edit(cx, |slide, _| {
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
    fn restack(&mut self, by: Option<i32>, front: bool, cx: &mut Context<Self>) {
        let mut moved_to = None;
        self.design_edit(cx, |slide, selected| {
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

    /// The editor: tools above, the canvas, and the settings panel.
    pub(crate) fn design_editor(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let col = div()
            .id("slide-design")
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .overflow_hidden();
        let (Some(design), Some(slide)) = (self.design.as_ref(), self.design_slide(cx)) else {
            return col.child("This slide is gone.");
        };
        let presentation = self.document.read(cx).presentation().clone();
        let item = &presentation.items[design.cursor.item];
        let count = item.slides.len();
        let at = design.cursor;
        let panel_w = 300.0;
        let room_w = f32::from(self.viewport.width)
            - self.dock_width(crate::docks::Dock::PrepareLeft, cx)
            - panel_w
            - 100.0;
        let room_h = f32::from(self.viewport.height) - 260.0;
        let canvas_size = slide::fit(size(px(room_w.max(320.0)), px(room_h.max(180.0))));
        col.child(self.design_toolbar(&item.name, at, count, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_start()
                    .gap_4()
                    .child(self.design_canvas(&slide, canvas_size, cx))
                    .child(
                        // Scrolls by itself, so the slide stays in view.
                        div()
                            .id("design-panel")
                            .flex_none()
                            .max_h_full()
                            .overflow_y_scroll()
                            .child(self.design_panel(&slide, panel_w, cx)),
                    ),
            )
    }

    fn design_toolbar(&self, name: &str, at: Cursor, count: usize, cx: &mut Context<Self>) -> Div {
        let design = self.design.as_ref().expect("open");
        let can_undo = !design.undo.is_empty();
        let can_redo = !design.redo.is_empty();
        let menu_open = design.shape_menu_open;
        let mut bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                tool("design-back", "\u{2190} Words", true).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.design = None;
                        cx.notify();
                    },
                )),
            )
            .child(
                div()
                    .px_2()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{name} \u{00b7} Slide {} of {count}", at.slide + 1)),
            )
            .child(
                tool("design-prev", "\u{25c0}", at.slide > 0).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if at.slide > 0 {
                            this.open_design(Cursor::new(at.item, at.slide - 1), cx);
                        }
                    },
                )),
            )
            .child(
                tool("design-next", "\u{25b6}", at.slide + 1 < count).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if at.slide + 1 < count {
                            this.open_design(Cursor::new(at.item, at.slide + 1), cx);
                        }
                    },
                )),
            )
            .child(div().w(px(12.0)))
            .child(
                tool("design-add-text", "+ Text", true).on_click(cx.listener(|this, _, _, cx| {
                    this.add_element(
                        ElementKind::Text(TextBox::plain("New words")),
                        Rect {
                            x: 0.2,
                            y: 0.4,
                            width: 0.6,
                            height: 0.2,
                        },
                        cx,
                    )
                })),
            )
            .child(
                tool("design-add-picture", "+ Picture\u{2026}", true)
                    .on_click(cx.listener(|this, _, _, cx| this.add_picture(cx))),
            )
            .child(div().relative().child(
                tool("design-add-shape", "+ Shape \u{25be}", true).on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(d) = this.design.as_mut() {
                            d.shape_menu_open = !d.shape_menu_open;
                        }
                        cx.notify();
                    },
                )),
            ))
            .child(div().w(px(12.0)))
            .child(
                tool("design-undo", "Undo", can_undo)
                    .tooltip(|_, cx| tooltip_view(format!("Undo ({})", key_label("Z")), cx))
                    .on_click(cx.listener(|this, _, _, cx| this.undo_redo(false, cx))),
            )
            .child(
                tool("design-redo", "Redo", can_redo)
                    .tooltip(|_, cx| tooltip_view(format!("Redo ({})", key_label("Y")), cx))
                    .on_click(cx.listener(|this, _, _, cx| this.undo_redo(true, cx))),
            )
            .child(div().w(px(12.0)))
            .child(
                toggle(
                    "design-templates",
                    "Template \u{25be}",
                    design.template_menu_open,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(d) = this.design.as_mut() {
                        d.template_menu_open = !d.template_menu_open;
                        d.shape_menu_open = false;
                    }
                    this.document.update(cx, |d, cx| d.reload_library(cx));
                    cx.notify();
                })),
            );
        if design.template_menu_open {
            bar = bar.child(self.template_menu(at, cx));
        }
        if menu_open {
            let mut menu = div()
                .flex()
                .gap_1()
                .p_1()
                .rounded_md()
                .bg(theme::raised())
                .border_1()
                .border_color(theme::line_strong());
            for (i, (kind, label)) in [
                (ShapeKind::Rectangle, "Rectangle"),
                (ShapeKind::RoundedRectangle, "Rounded"),
                (ShapeKind::Ellipse, "Ellipse"),
                (ShapeKind::Line, "Line"),
            ]
            .into_iter()
            .enumerate()
            {
                menu = menu.child(tool(format!("shape-kind-{i}"), label, true).on_click(
                    cx.listener(move |this, _, _, cx| {
                        let bounds = if kind == ShapeKind::Line {
                            Rect {
                                x: 0.3,
                                y: 0.49,
                                width: 0.4,
                                height: 0.02,
                            }
                        } else {
                            Rect {
                                x: 0.3,
                                y: 0.3,
                                width: 0.4,
                                height: 0.4,
                            }
                        };
                        let color = if kind == ShapeKind::Line {
                            Color::WHITE
                        } else {
                            Color::rgb(0x1f, 0x5f, 0xa8)
                        };
                        this.add_element(
                            ElementKind::Shape(Shape::filled(kind, color)),
                            bounds,
                            cx,
                        );
                    }),
                ));
            }
            bar = bar.child(menu);
        }
        bar
    }

    /// The templates: use one for this slide or every slide, save this
    /// slide as one, or update the one it was made from.
    fn template_menu(&self, at: Cursor, cx: &mut Context<Self>) -> Div {
        let templates: Vec<String> = self
            .document
            .read(cx)
            .templates()
            .iter()
            .map(|t| t.name.clone())
            .collect();
        let current = self.design_slide(cx).and_then(|s| s.template);
        let mut menu = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(theme::raised())
            .border_1()
            .border_color(theme::line_strong())
            .text_size(px(12.0));
        menu = menu.child(
            div().text_color(theme::mist()).child(match &current {
                Some(name) => format!(
                    "This slide is made from \u{201c}{name}\u{201d}. Its placeholders keep \
                 their words; everything else follows the template."
                ),
                None => "A template is a slide design with placeholders (Title, Words, \
                     Picture). Mark placeholders in the settings of a text box or picture, \
                     then save the slide as a template."
                    .to_string(),
            }),
        );
        for (i, name) in templates.iter().enumerate() {
            let use_one = name.clone();
            let use_all = name.clone();
            let gone = name.clone();
            menu =
                menu.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .font_weight(if current.as_deref() == Some(name) {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .child(name.clone()),
                        )
                        .child(tool(format!("tpl-one-{i}"), "This slide", true).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let name = use_one.clone();
                                this.document
                                    .update(cx, |d, cx| d.use_template(at, &name, false, cx));
                            }),
                        ))
                        .child(tool(format!("tpl-all-{i}"), "Every slide", true).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let name = use_all.clone();
                                this.document
                                    .update(cx, |d, cx| d.use_template(at, &name, true, cx));
                            }),
                        ))
                        .child(
                            tool(format!("tpl-del-{i}"), "\u{00d7}", true)
                                .tooltip(|_, cx| {
                                    tooltip_view(
                                        "Delete the template (slides made from it keep their look)"
                                            .into(),
                                        cx,
                                    )
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let name = gone.clone();
                                    this.document
                                        .update(cx, |d, cx| d.remove_template(&name, cx));
                                })),
                        ),
                );
        }
        let mut save = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(220.0)).child(self.design_template_name.clone()))
            .child(
                tool("tpl-save", "Save as template", true)
                    .on_click(cx.listener(|this, _, _, cx| this.save_as_template(cx))),
            );
        if let Some(name) = current {
            save = save.child(
                tool("tpl-update", format!("Update \u{201c}{name}\u{201d}"), true)
                    .tooltip(|_, cx| {
                        tooltip_view(
                            "Save this slide's design into its template; every slide and \
                             song made from it follows"
                                .into(),
                            cx,
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(slide) = this.design_slide(cx) {
                            let template = Template::from_slide(name.clone(), &slide);
                            this.document
                                .update(cx, |d, cx| d.save_template(template, cx));
                        }
                    })),
            );
        }
        menu.child(save)
    }

    /// Saves the slide as a template under the typed name, and makes the
    /// slide follow it.
    fn save_as_template(&mut self, cx: &mut Context<Self>) {
        let name = self.design_template_name.read(cx).text().trim().to_string();
        let Some(slide) = self.design_slide(cx) else {
            return;
        };
        if name.is_empty() {
            return;
        }
        let template = Template::from_slide(name.clone(), &slide);
        self.document
            .update(cx, |d, cx| d.save_template(template, cx));
        // The slide itself is now made from the template.
        self.design_edit(cx, |slide, _| slide.template = Some(name));
    }

    pub(crate) fn design_template_name_event(
        &mut self,
        event: EditorEvent,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, EditorEvent::Done) {
            self.save_as_template(cx);
        }
    }

    /// Whether an element is a placeholder, and which.
    fn slot_row(&self, element: &Element, cx: &mut Context<Self>) -> Div {
        let picture = matches!(element.kind, ElementKind::Picture(_));
        let names: &[&'static str] = if picture {
            &["Picture"]
        } else if matches!(element.kind, ElementKind::Text(_)) {
            &["Title", WORDS]
        } else {
            &[]
        };
        let mut items = vec![
            toggle(
                "slot-own",
                "No",
                !matches!(element.slot, Some(Slot::Placeholder(_))),
            )
            .tooltip(|_, cx| tooltip_view("Part of the design, the same on every slide".into(), cx))
            .on_click(cx.listener(|this, _, _, cx| this.edit_selected(cx, |e| e.slot = None)))
            .into_any_element(),
        ];
        for name in names {
            let on = element.slot == Some(Slot::Placeholder((*name).to_string()));
            items.push(
                toggle(format!("slot-{name}"), *name, on)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit_selected(cx, |e| e.slot = Some(Slot::Placeholder((*name).into())))
                    }))
                    .into_any_element(),
            );
        }
        if names.is_empty() {
            return div();
        }
        row("Placeholder", items)
    }

    fn design_canvas(&self, s: &Slide, canvas: gpui::Size<Pixels>, cx: &mut Context<Self>) -> Div {
        let design = self.design.as_ref().expect("open");
        let width = f32::from(canvas.width);
        let height = f32::from(canvas.height);
        let backdrop = self.slide_backdrop(s, cx);
        let store = design.canvas.clone();
        let me = cx.entity().downgrade();
        let dragging = design.drag.is_some();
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
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        let _ = me.update(cx, |this, cx| {
                            // A release the editor didn't see ends the drag.
                            if e.pressed_button == Some(MouseButton::Left) {
                                this.drag_to(e.position, e.modifiers.alt, cx)
                            } else {
                                this.end_drag(cx)
                            }
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        let _ = me2.update(cx, |this, cx| this.end_drag(cx));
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
                cx.listener(|this, _, _, cx| this.end_drag(cx)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.select(None, cx);
                    window.focus(&this.focus, cx);
                    cx.stop_propagation();
                }),
            )
            .child(tracker);
        for (index, element) in s.elements.iter().enumerate() {
            if element.hidden {
                continue;
            }
            let b = element.bounds;
            let is_text = matches!(element.kind, ElementKind::Text(_));
            overlay = overlay.child(
                div()
                    .id(ElementId::Name(format!("design-el-{index}").into()))
                    .absolute()
                    .left(px(b.x * width))
                    .top(px(b.y * height))
                    .w(px(b.width * width))
                    .h(px(b.height * height))
                    .when(!element.locked, |d| d.cursor_move())
                    .hover(|d| d.border_1().border_color(theme::line_strong()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.focus, cx);
                            if e.click_count >= 2 && is_text {
                                this.edit_words(index, window, cx);
                            } else {
                                this.start_drag(index, Handle::Move, e, cx);
                            }
                        }),
                    ),
            );
        }
        // The rest of a multiple selection: outlined, without knobs.
        for i in &design.also {
            if Some(*i) == design.selected {
                continue;
            }
            if let Some(e) = s.elements.get(*i) {
                let b = e.bounds;
                overlay = overlay.child(
                    div()
                        .absolute()
                        .left(px(b.x * width - 1.0))
                        .top(px(b.y * height - 1.0))
                        .w(px(b.width * width + 2.0))
                        .h(px(b.height * height + 2.0))
                        .border_1()
                        .border_color(theme::gold_light()),
                );
            }
        }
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
            overlay = overlay.child(
                div()
                    .absolute()
                    .left(px(x - 1.0))
                    .top(px(y - 1.0))
                    .w(px(w + 2.0))
                    .h(px(h + 2.0))
                    .border_1()
                    .border_color(if element.locked {
                        theme::slate()
                    } else {
                        theme::warm_gold()
                    }),
            );
            if editing {
                overlay = overlay.child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px((y + h + 6.0).min(height - 90.0)))
                        .w(px(w.max(260.0)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(self.design_words.clone()),
                );
            } else if !element.locked && design.also.iter().all(|i| *i == index) {
                const KNOB: f32 = 9.0;
                for handle in Handle::RESIZE {
                    let (fx, fy) = handle.spot();
                    overlay = overlay.child(
                        div()
                            .id(ElementId::Name(format!("design-knob-{handle:?}").into()))
                            .absolute()
                            .left(px(x + w * fx - KNOB / 2.0))
                            .top(px(y + h * fy - KNOB / 2.0))
                            .w(px(KNOB))
                            .h(px(KNOB))
                            .rounded_sm()
                            .bg(theme::warm_gold())
                            .border_1()
                            .border_color(theme::midnight_navy())
                            .cursor(match handle {
                                Handle::Left | Handle::Right => gpui::CursorStyle::ResizeLeftRight,
                                Handle::Top | Handle::Bottom => gpui::CursorStyle::ResizeUpDown,
                                Handle::TopLeft | Handle::BottomRight => {
                                    gpui::CursorStyle::ResizeUpLeftDownRight
                                }
                                _ => gpui::CursorStyle::ResizeUpRightDownLeft,
                            })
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
        div()
            .relative()
            .flex_none()
            .border_1()
            .border_color(theme::line_strong())
            .child(slide::canvas_with_video(
                &s.elements,
                s.fill,
                backdrop,
                canvas,
            ))
            .child(overlay)
    }

    fn design_panel(&self, s: &Slide, width: f32, cx: &mut Context<Self>) -> Div {
        let design = self.design.as_ref().expect("open");
        let panel = div()
            .w(px(width))
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .p_3()
            .rounded_md()
            .bg(theme::deep_navy());
        let picked = self.picked(cx);
        let panel = panel.child(self.layer_list(s, &picked, cx));
        if picked.len() >= 2 {
            return self.many_settings(panel, s, &picked, cx);
        }
        let Some((index, element)) = design
            .selected
            .and_then(|i| s.elements.get(i).map(|e| (i, e.clone())))
        else {
            return self.slide_settings(panel, s, cx);
        };
        let kind = match &element.kind {
            ElementKind::Text(_) => "Text box",
            ElementKind::Picture(_) => "Picture",
            ElementKind::Shape(_) => "Shape",
        };
        let b = element.bounds;
        let mut panel = panel
            .child(caption_text(format!(
                "{kind} \u{00b7} layer {} of {}",
                index + 1,
                s.elements.len()
            )))
            .child(row(
                "Place",
                vec![
                    stepper(
                        "pos-x",
                        "X",
                        pct(b.x),
                        cx,
                        |e| e.bounds.x -= 0.01,
                        |e| e.bounds.x += 0.01,
                    ),
                    stepper(
                        "pos-y",
                        "Y",
                        pct(b.y),
                        cx,
                        |e| e.bounds.y -= 0.01,
                        |e| e.bounds.y += 0.01,
                    ),
                ],
            ))
            .child(row(
                "Size",
                vec![
                    stepper(
                        "size-w",
                        "W",
                        pct(b.width),
                        cx,
                        |e| e.bounds.width = (e.bounds.width - 0.01).max(SMALLEST),
                        |e| e.bounds.width += 0.01,
                    ),
                    stepper(
                        "size-h",
                        "H",
                        pct(b.height),
                        cx,
                        |e| e.bounds.height = (e.bounds.height - 0.01).max(SMALLEST),
                        |e| e.bounds.height += 0.01,
                    ),
                ],
            ))
            .child(row(
                "Arrange",
                vec![
                    tool("layer-front", "To front", true)
                        .on_click(cx.listener(|this, _, _, cx| this.restack(None, true, cx)))
                        .into_any_element(),
                    tool("layer-up", "Forward", true)
                        .on_click(cx.listener(|this, _, _, cx| this.restack(Some(1), true, cx)))
                        .into_any_element(),
                    tool("layer-down", "Back", true)
                        .on_click(cx.listener(|this, _, _, cx| this.restack(Some(-1), false, cx)))
                        .into_any_element(),
                    tool("layer-back", "To back", true)
                        .on_click(cx.listener(|this, _, _, cx| this.restack(None, false, cx)))
                        .into_any_element(),
                ],
            ))
            .child(row(
                "",
                vec![
                    toggle("el-lock", "Locked", element.locked)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.edit_selected(cx, |e| e.locked = !e.locked)
                        }))
                        .into_any_element(),
                    toggle("el-hide", "Hidden", element.hidden)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.edit_selected(cx, |e| e.hidden = !e.hidden)
                        }))
                        .into_any_element(),
                    tool("el-dup", "Duplicate", true)
                        .on_click(cx.listener(|this, _, _, cx| this.duplicate_selected(cx)))
                        .into_any_element(),
                    tool("el-del", "Delete", true)
                        .on_click(cx.listener(|this, _, _, cx| this.delete_selected(cx)))
                        .into_any_element(),
                ],
            ));
        panel = self.align_rows(panel, 1, cx);
        panel = panel.child(self.slot_row(&element, cx));
        panel = match &element.kind {
            ElementKind::Text(text) => self.text_settings(panel, index, text, cx),
            ElementKind::Picture(p) => picture_settings(panel, p, cx),
            ElementKind::Shape(shape) => self.shape_settings(panel, shape, cx),
        };
        panel
    }

    fn text_settings(
        &self,
        panel: Div,
        index: usize,
        text: &TextBox,
        cx: &mut Context<Self>,
    ) -> Div {
        let st = &text.style;
        let look = self.chosen_look(text, cx);
        let chosen = self.chosen_words(cx);
        let target = match &chosen {
            Some(range) => {
                let words = text.text();
                let part: String = words[range.clone()].chars().take(24).collect();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(theme::gold_light())
                            .child(format!("Word settings change \u{201c}{part}\u{201d}")),
                    )
                    .child(tool("text-whole", "Whole box", true).on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Some(d) = this.design.as_mut() {
                                d.chosen = None;
                            }
                            cx.notify();
                        },
                    )))
            }
            None => div()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .child("Word settings change the whole box. Select words while typing to change only them."),
        };
        let formatted = text.runs.iter().any(|r| r.format != RunFormat::default());
        let font_name = look
            .font
            .clone()
            .unwrap_or_else(|| "App font (Inter)".into());
        let menu_open = self.design.as_ref().is_some_and(|d| d.font_menu_open);
        let mut panel = panel
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        tool("text-edit-words", "Edit words", true)
                            .tooltip(|_, cx| tooltip_view("Or double-click the box".into(), cx))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.edit_words(index, window, cx)
                            })),
                    )
                    .children(formatted.then(|| {
                        tool("text-plain", "Clear word formats", true)
                            .tooltip(|_, cx| {
                                tooltip_view("Make every word look like the box again".into(), cx)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.edit_text(cx, |t| {
                                    for run in &mut t.runs {
                                        run.format = RunFormat::default();
                                    }
                                    t.tidy();
                                })
                            }))
                    })),
            )
            .child(target)
            .child(row(
                "Font",
                vec![
                    tool("text-font", format!("{font_name} \u{25be}"), true)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.font_names.is_empty() {
                                this.font_names = cx.text_system().all_font_names();
                                this.font_names.sort();
                                this.font_names.dedup();
                            }
                            if let Some(d) = this.design.as_mut() {
                                d.font_menu_open = !d.font_menu_open;
                            }
                            cx.notify();
                        }))
                        .into_any_element(),
                ],
            ));
        if menu_open {
            let mut list = div()
                .id("font-list")
                .max_h(px(240.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .rounded_md()
                .border_1()
                .border_color(theme::line_strong())
                .bg(theme::raised());
            let names = std::iter::once(None).chain(self.font_names.iter().cloned().map(Some));
            for (i, name) in names.enumerate() {
                let label = name.clone().unwrap_or_else(|| "App font (Inter)".into());
                let mut entry = div()
                    .id(ElementId::Name(format!("font-{i}").into()))
                    .px_2()
                    .py(px(3.0))
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .hover(|d| d.bg(theme::line()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let font = name.clone();
                        let part = font.clone();
                        this.format_words(
                            cx,
                            move |s| s.font = font,
                            move |f, _| f.font = part.clone(),
                        );
                        if let Some(d) = this.design.as_mut() {
                            d.font_menu_open = false;
                        }
                    }))
                    .child(label.clone());
                if i > 0 {
                    entry = entry.font_family(SharedString::from(label));
                }
                list = list.child(entry);
            }
            panel = panel.child(list);
        }
        panel
            .child(row(
                "Words",
                vec![
                    text_stepper(
                        "text-size",
                        "Size",
                        format!("{:.0}", look.size * 1080.0),
                        cx,
                        |this, cx| {
                            this.format_words(
                                cx,
                                |s| s.size = (s.size - 0.005).max(0.01),
                                |f, s| f.size = Some((f.size.unwrap_or(s.size) - 0.005).max(0.01)),
                            )
                        },
                        |this, cx| {
                            this.format_words(
                                cx,
                                |s| s.size += 0.005,
                                |f, s| f.size = Some(f.size.unwrap_or(s.size) + 0.005),
                            )
                        },
                    ),
                    text_stepper(
                        "text-spacing",
                        "Lines",
                        format!("{:.2}", st.line_spacing),
                        cx,
                        |this, cx| {
                            this.edit_text(cx, |t| {
                                t.style.line_spacing = (t.style.line_spacing - 0.05).max(0.6)
                            })
                        },
                        |this, cx| this.edit_text(cx, |t| t.style.line_spacing += 0.05),
                    ),
                ],
            ))
            .child(self.swatches(
                "text-color",
                "Color",
                Some(look.color),
                false,
                HexTarget::Words,
                cx,
            ))
            .child(row(
                "Style",
                vec![
                    toggle("text-bold", "Bold", look.bold)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let on = !look_flag(this, cx, |l| l.bold);
                            this.format_words(
                                cx,
                                move |s| s.bold = on,
                                move |f, _| f.bold = Some(on),
                            )
                        }))
                        .into_any_element(),
                    toggle("text-italic", "Italic", look.italic)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let on = !look_flag(this, cx, |l| l.italic);
                            this.format_words(
                                cx,
                                move |s| s.italic = on,
                                move |f, _| f.italic = Some(on),
                            )
                        }))
                        .into_any_element(),
                    toggle("text-underline", "Underline", look.underline)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let on = !look_flag(this, cx, |l| l.underline);
                            this.format_words(
                                cx,
                                move |s| s.underline = on,
                                move |f, _| f.underline = Some(on),
                            )
                        }))
                        .into_any_element(),
                ],
            ))
            .child(row(
                "Across",
                [
                    (HAlign::Left, "Left"),
                    (HAlign::Center, "Center"),
                    (HAlign::Right, "Right"),
                ]
                .into_iter()
                .map(|(a, label)| {
                    toggle(format!("text-align-{label}"), label, st.align == a)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.edit_text(cx, |t| t.style.align = a)
                        }))
                        .into_any_element()
                })
                .collect(),
            ))
            .child(row(
                "Down",
                [
                    (VAlign::Top, "Top"),
                    (VAlign::Middle, "Middle"),
                    (VAlign::Bottom, "Bottom"),
                ]
                .into_iter()
                .map(|(a, label)| {
                    toggle(format!("text-valign-{label}"), label, st.valign == a)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.edit_text(cx, |t| t.style.valign = a)
                        }))
                        .into_any_element()
                })
                .collect(),
            ))
            .child(row(
                "List",
                [
                    (ListKind::None, "None"),
                    (ListKind::Bullets, "\u{2022} Bullets"),
                    (ListKind::Numbers, "1. Numbers"),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (k, label))| {
                    toggle(format!("text-list-{i}"), label, st.list == k)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.edit_text(cx, |t| t.style.list = k)
                        }))
                        .into_any_element()
                })
                .collect(),
            ))
            .child(row(
                "",
                vec![
                    toggle("text-shadow", "Shadow", st.shadow)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.edit_text(cx, |t| t.style.shadow = !t.style.shadow)
                        }))
                        .into_any_element(),
                    toggle("text-shrink", "Shrink to fit", st.shrink_to_fit)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.edit_text(cx, |t| t.style.shrink_to_fit = !t.style.shrink_to_fit)
                        }))
                        .into_any_element(),
                ],
            ))
    }

    /// A row of color swatches, a "#" button for any color by its code
    /// and, when `none`, a "None" choice.
    fn swatches(
        &self,
        id: &'static str,
        label: &'static str,
        current: Option<Color>,
        none: bool,
        target: HexTarget,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut items: Vec<gpui::AnyElement> = Vec::new();
        if none {
            items.push(
                toggle(format!("{id}-none"), "None", current.is_none())
                    .on_click(cx.listener(move |this, _, _, cx| this.apply_color(target, None, cx)))
                    .into_any_element(),
            );
        }
        let mut known = false;
        for (i, (r, g, b, name)) in SWATCHES.into_iter().enumerate() {
            let color = Color::rgb(r, g, b);
            let chosen = current == Some(color);
            known |= chosen;
            items.push(
                div()
                    .id(ElementId::Name(format!("{id}-{i}").into()))
                    .size(px(20.0))
                    .rounded_sm()
                    .border_2()
                    .border_color(if chosen {
                        theme::warm_gold()
                    } else {
                        theme::line()
                    })
                    .bg(slide::hsla(color))
                    .cursor_pointer()
                    .tooltip(move |_, cx| tooltip_view(name.into(), cx))
                    .on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.apply_color(target, Some(color), cx)
                        }),
                    )
                    .into_any_element(),
            );
        }
        let typing = self.design.as_ref().and_then(|d| d.hex_target) == Some(target);
        if typing {
            items.push(
                div()
                    .w(px(110.0))
                    .child(self.design_hex.clone())
                    .into_any_element(),
            );
        } else {
            let custom = current.filter(|_| !known);
            items.push(
                toggle(
                    format!("{id}-hex"),
                    custom.map_or("#".to_string(), Color::to_hex),
                    custom.is_some(),
                )
                .tooltip(|_, cx| tooltip_view("Any color, by its code (like #f5a623)".into(), cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_hex(target, current, window, cx)
                }))
                .into_any_element(),
            );
        }
        row(label, items)
    }

    /// Align buttons: to each other, or to the slide for one thing.
    fn align_rows(&self, panel: Div, count: usize, cx: &mut Context<Self>) -> Div {
        let buttons = |list: [(Align, &'static str); 3], cx: &mut Context<Self>| {
            list.into_iter()
                .map(|(how, label)| {
                    tool(format!("align-{label}"), label, true)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.arrange(cx, |rects| align(rects, how))
                        }))
                        .into_any_element()
                })
                .collect::<Vec<_>>()
        };
        let across = buttons(
            [
                (Align::Left, "Left"),
                (Align::Center, "Center"),
                (Align::Right, "Right"),
            ],
            cx,
        );
        let down = buttons(
            [
                (Align::Top, "Top"),
                (Align::Middle, "Middle"),
                (Align::Bottom, "Bottom"),
            ],
            cx,
        );
        let panel = panel
            .child(caption_text(if count < 2 {
                "Align to the slide".to_string()
            } else {
                "Align to each other".to_string()
            }))
            .child(row("Horizontal", across))
            .child(row("Vertical", down));
        // Shown even when it can't work yet, so it is easy to find.
        let spread = count >= 3;
        let hint = |_: &mut Window, cx: &mut App| {
            tooltip_view("Select three or more things to distribute".into(), cx)
        };
        let mut across = tool("spread-across", "Horizontally", spread);
        let mut down = tool("spread-down", "Vertically", spread);
        if spread {
            across =
                across.on_click(cx.listener(|this, _, _, cx| {
                    this.arrange(cx, |rects| space_evenly(rects, true))
                }));
            down =
                down.on_click(cx.listener(|this, _, _, cx| {
                    this.arrange(cx, |rects| space_evenly(rects, false))
                }));
        } else {
            across = across.tooltip(hint);
            down = down.tooltip(hint);
        }
        panel.child(row(
            "Distribute",
            vec![across.into_any_element(), down.into_any_element()],
        ))
    }

    /// Settings for several selected things.
    fn many_settings(
        &self,
        panel: Div,
        s: &Slide,
        picked: &[usize],
        cx: &mut Context<Self>,
    ) -> Div {
        let groups: Vec<Option<u32>> = picked.iter().map(|i| s.elements[*i].group).collect();
        let one_group = groups[0].is_some() && groups.iter().all(|g| *g == groups[0]);
        let any_group = groups.iter().any(Option::is_some);
        let panel = panel.child(caption_text(format!("{} things selected", picked.len())));
        let panel = self.align_rows(panel, picked.len(), cx);
        panel
            .child(row(
                "",
                vec![if one_group {
                    toggle("group-off", "Grouped", true)
                        .tooltip(|_, cx| tooltip_view("Click to ungroup".into(), cx))
                        .on_click(cx.listener(|this, _, _, cx| this.ungroup_picked(cx)))
                        .into_any_element()
                } else {
                    tool("group-on", "Group", true)
                        .tooltip(|_, cx| {
                            tooltip_view(
                                "Keep them together: a click on one selects all".into(),
                                cx,
                            )
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.group_picked(cx)))
                        .into_any_element()
                }]
                .into_iter()
                .chain((any_group && !one_group).then(|| {
                    tool("group-clear", "Ungroup", true)
                        .on_click(cx.listener(|this, _, _, cx| this.ungroup_picked(cx)))
                        .into_any_element()
                }))
                .chain([
                    tool("many-dup", "Duplicate", true)
                        .on_click(cx.listener(|this, _, _, cx| this.duplicate_selected(cx)))
                        .into_any_element(),
                    tool("many-del", "Delete", true)
                        .on_click(cx.listener(|this, _, _, cx| this.delete_selected(cx)))
                        .into_any_element(),
                ])
                .collect(),
            ))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::mist())
                    .child(format!(
                        "Drag any of them to move them all. {} copies them; paste on any \
                         slide with {}.",
                        key_label("C"),
                        key_label("V")
                    )),
            )
    }

    /// Everything on the slide, the front one first: click to select, drag
    /// to change what is in front. Always in view, whatever is selected.
    fn layer_list(&self, s: &Slide, picked: &[usize], cx: &mut Context<Self>) -> Div {
        let line = |id: String, on: bool| {
            div()
                .id(ElementId::Name(id.into()))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py(px(3.0))
                .rounded_sm()
                .border_1()
                .border_color(theme::deep_navy())
                .text_size(px(12.0))
                .cursor_pointer()
                .when(on, |d| d.bg(theme::line()).border_color(theme::warm_gold()))
                .when(!on, |d| d.hover(|d| d.bg(theme::line())))
        };
        let mut layers = div().flex().flex_col().gap(px(2.0));
        for (i, e) in s.elements.iter().enumerate().rev() {
            let label = match &e.kind {
                ElementKind::Text(t) => {
                    let words: String = t.text().replace('\n', " ").chars().take(40).collect();
                    if words.trim().is_empty() {
                        "Text box".to_string()
                    } else {
                        words
                    }
                }
                ElementKind::Picture(p) => file_name(&p.path),
                ElementKind::Shape(shape) => match shape.kind {
                    ShapeKind::Rectangle => "Rectangle",
                    ShapeKind::RoundedRectangle => "Rounded rectangle",
                    ShapeKind::Ellipse => "Ellipse",
                    ShapeKind::Line => "Line",
                }
                .to_string(),
            };
            let kind = match &e.kind {
                ElementKind::Text(_) => "Text",
                ElementKind::Picture(_) => "Image",
                ElementKind::Shape(_) => "Shape",
            };
            let flags = match (e.locked, e.hidden) {
                (true, true) => "locked, hidden",
                (true, false) => "locked",
                (false, true) => "hidden",
                _ => "",
            };
            let ghost = label.clone();
            layers = layers.child(
                line(format!("layer-{i}"), picked.contains(&i))
                    .on_click(cx.listener(move |this, _, _, cx| this.select(Some(i), cx)))
                    .on_drag(LayerDrag { from: i }, move |_, _, _, cx| {
                        let label = ghost.clone();
                        cx.new(|_| LayerGhost(label))
                    })
                    .drag_over::<LayerDrag>(|d, _, _, _| d.border_color(theme::preview_blue()))
                    .on_drop(cx.listener(move |this, drag: &LayerDrag, _, cx| {
                        this.move_layer(drag.from, i, cx)
                    }))
                    .child(
                        div()
                            .text_color(theme::slate())
                            .cursor_grab()
                            .child("\u{2807}"),
                    )
                    .child(
                        div()
                            .w(px(38.0))
                            .flex_none()
                            .text_color(theme::mist())
                            .child(kind),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child(div().text_color(theme::slate()).child(flags)),
            );
        }
        // The slide's own background is always at the back.
        let at = self.design.as_ref().map(|d| d.cursor);
        let background = match &s.background {
            Some(media) => file_name(&media.path),
            None => "Slide color".to_string(),
        };
        layers = layers.child(
            line("layer-slide".into(), picked.is_empty())
                .on_click(cx.listener(|this, _, _, cx| this.select(None, cx)))
                .child(div().w(px(6.0)))
                .child(
                    div()
                        .flex_none()
                        .text_color(theme::mist())
                        .child("Background"),
                )
                .child(div().flex_1().min_w_0().truncate().child(background))
                .children(s.background.is_some().then(|| {
                    div()
                        .id("layer-background-remove")
                        .px_1()
                        .hover(|d| d.text_color(theme::warm_gold()))
                        .tooltip(|_, cx| {
                            tooltip_view("Remove the video or image behind this slide".into(), cx)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(at) = at {
                                this.document
                                    .update(cx, |d, cx| d.remove_background(at, cx));
                            }
                        }))
                        .child("\u{00d7}")
                })),
        );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pb_3()
            .border_b_1()
            .border_color(theme::line())
            .child(caption("Layers"))
            .child(layers)
    }

    /// Moves the element at `from` to where `to` is now.
    fn move_layer(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let mut moved = false;
        self.design_edit(cx, |slide, _| {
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

    fn slide_settings(&self, panel: Div, s: &Slide, cx: &mut Context<Self>) -> Div {
        let current = match s.fill {
            Some(Fill::Color(c)) => Some(c),
            _ => None,
        };
        let mut gradients = div().flex().flex_wrap().gap_1();
        for (i, (from, to, name)) in GRADIENTS.into_iter().enumerate() {
            let chosen = matches!(s.fill, Some(Fill::Gradient { from: f, to: t, .. }) if f == rgb(from) && t == rgb(to));
            gradients = gradients.child(
                div()
                    .id(ElementId::Name(format!("slide-gradient-{i}").into()))
                    .w(px(56.0))
                    .h(px(28.0))
                    .rounded_sm()
                    .border_2()
                    .border_color(if chosen {
                        theme::warm_gold()
                    } else {
                        theme::line()
                    })
                    .cursor_pointer()
                    .bg(gpui::linear_gradient(
                        180.0,
                        gpui::linear_color_stop(slide::hsla(rgb(from)), 0.0),
                        gpui::linear_color_stop(slide::hsla(rgb(to)), 1.0),
                    ))
                    .tooltip(move |_, cx| tooltip_view(name.into(), cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.design_edit(cx, |slide, _| {
                            slide.fill = Some(Fill::Gradient {
                                from: rgb(from),
                                to: rgb(to),
                                angle: 180.0,
                            })
                        })
                    })),
            );
        }
        panel
            .child(caption("Slide"))
            .child(self.swatches("slide-fill", "Color", current, true, HexTarget::Slide, cx))
            .child(row("Blend", vec![gradients.into_any_element()]))
            .child(div().text_size(px(12.0)).text_color(theme::mist()).child(
                "Click something on the slide to change it. Drag to move it, drag a \
                         gold corner to resize it, double-click words to type. Arrow keys \
                         move it (Shift for more); Delete removes it.",
            ))
    }
}

fn picture_settings(panel: Div, p: &Picture, cx: &mut Context<OperatorWindow>) -> Div {
    let zoom = 1.0 / p.crop.width.max(0.01);
    panel
        .child(row(
            "Fit",
            [
                (PictureFit::Fill, "Fill"),
                (PictureFit::Fit, "Whole"),
                (PictureFit::Stretch, "Stretch"),
            ]
            .into_iter()
            .map(|(f, label)| {
                toggle(format!("pic-fit-{label}"), label, p.fit == f)
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.edit_picture(cx, |p| p.fit = f)),
                    )
                    .into_any_element()
            })
            .collect(),
        ))
        .child(row(
            "Look",
            vec![
                pic_stepper(
                    "pic-opacity",
                    "Opacity",
                    pct(p.opacity),
                    cx,
                    |p| p.opacity = (p.opacity - 0.1).max(0.0),
                    |p| p.opacity = (p.opacity + 0.1).min(1.0),
                ),
                pic_stepper(
                    "pic-corners",
                    "Corners",
                    format!("{:.0}", p.corner_radius * 100.0),
                    cx,
                    |p| p.corner_radius = (p.corner_radius - 0.01).max(0.0),
                    |p| p.corner_radius += 0.01,
                ),
            ],
        ))
        .child(row(
            "Crop",
            vec![pic_stepper(
                "pic-zoom",
                "Zoom",
                format!("{zoom:.1}\u{00d7}"),
                cx,
                |p| zoom_crop(p, 1.0 / 1.1),
                |p| zoom_crop(p, 1.1),
            )],
        ))
}

/// Zooms the crop in (`by` > 1) or out around its center.
fn zoom_crop(p: &mut Picture, by: f32) {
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

impl OperatorWindow {
    fn shape_settings(&self, panel: Div, s: &Shape, cx: &mut Context<OperatorWindow>) -> Div {
        let kind = s.kind;
        let panel = panel.child(row(
            "Shape",
            [
                (ShapeKind::Rectangle, "Rectangle"),
                (ShapeKind::RoundedRectangle, "Rounded"),
                (ShapeKind::Ellipse, "Ellipse"),
                (ShapeKind::Line, "Line"),
            ]
            .into_iter()
            .map(|(k, label)| {
                toggle(format!("shape-{label}"), label, kind == k)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit_shape(cx, |s| {
                            // A line is drawn in its edge color.
                            if k == ShapeKind::Line && s.border.is_none() {
                                s.border = s.fill;
                            }
                            s.kind = k;
                        })
                    }))
                    .into_any_element()
            })
            .collect(),
        ));
        let panel = if kind == ShapeKind::Line {
            panel
        } else {
            panel.child(self.swatches(
                "shape-fill",
                "Inside",
                s.fill,
                true,
                HexTarget::ShapeInside,
                cx,
            ))
        };
        panel
            .child(self.swatches(
                "shape-border",
                if kind == ShapeKind::Line {
                    "Color"
                } else {
                    "Edge"
                },
                s.border,
                kind != ShapeKind::Line,
                HexTarget::ShapeEdge,
                cx,
            ))
            .child(row(
                "Look",
                vec![
                    shape_stepper(
                        "shape-width",
                        "Edge",
                        format!("{:.1}", s.border_width * 100.0),
                        cx,
                        |s| s.border_width = (s.border_width - 0.002).max(0.001),
                        |s| s.border_width += 0.002,
                    ),
                    shape_stepper(
                        "shape-opacity",
                        "Opacity",
                        pct(s.opacity),
                        cx,
                        |s| s.opacity = (s.opacity - 0.1).max(0.0),
                        |s| s.opacity = (s.opacity + 0.1).min(1.0),
                    ),
                ],
            ))
            .children((kind == ShapeKind::RoundedRectangle).then(|| {
                row(
                    "",
                    vec![shape_stepper(
                        "shape-corners",
                        "Corners",
                        format!("{:.0}", s.corner_radius * 100.0),
                        cx,
                        |s| s.corner_radius = (s.corner_radius - 0.01).max(0.0),
                        |s| s.corner_radius += 0.01,
                    )],
                )
            }))
    }
}

fn pct(value: f32) -> String {
    format!("{:.0}%", value * 100.0)
}

fn key_label(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("\u{2318}{key}")
    } else {
        format!("Ctrl+{key}")
    }
}

/// A layer being dragged to another place in the list.
#[derive(Debug, Clone, Copy)]
struct LayerDrag {
    from: usize,
}

/// What follows the pointer while a layer is dragged.
struct LayerGhost(String);

impl Render for LayerGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .max_w(px(220.0))
            .truncate()
            .rounded_sm()
            .bg(theme::raised())
            .border_1()
            .border_color(theme::preview_blue())
            .font_family(theme::FONT)
            .text_size(px(12.0))
            .text_color(theme::soft_white())
            .child(self.0.clone())
    }
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn caption_text(text: String) -> Div {
    div()
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::mist())
        .child(text.to_uppercase())
}

/// A labelled row of controls.
fn row(label: &'static str, items: Vec<gpui::AnyElement>) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .w(px(74.0))
                .flex_none()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .child(label),
        )
        .child(div().flex().flex_wrap().gap_1().children(items))
}

/// A small button; dim when it would do nothing.
fn tool(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .px(px(8.0))
        .py(px(3.0))
        .rounded_sm()
        .border_1()
        .border_color(theme::line_strong())
        .text_size(px(12.0))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|d| d.border_color(theme::gold_light()))
        })
        .when(!enabled, |d| d.text_color(theme::slate()))
        .child(label.into())
}

/// A button that is gold while its setting is on.
fn toggle(id: impl Into<SharedString>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let button = tool(id, label, true);
    if on {
        button
            .bg(theme::warm_gold())
            .border_color(theme::warm_gold())
            .text_color(theme::ink())
    } else {
        button
    }
}

/// − value + for a setting of the selected element.
fn stepper(
    id: &'static str,
    label: &'static str,
    value: String,
    cx: &mut Context<OperatorWindow>,
    down: impl Fn(&mut Element) + 'static + Copy,
    up: impl Fn(&mut Element) + 'static + Copy,
) -> gpui::AnyElement {
    step_view(
        id,
        label,
        value,
        cx.listener(move |this, _, _, cx| this.edit_selected(cx, down)),
        cx.listener(move |this, _, _, cx| this.edit_selected(cx, up)),
    )
}

fn text_stepper(
    id: &'static str,
    label: &'static str,
    value: String,
    cx: &mut Context<OperatorWindow>,
    down: impl Fn(&mut OperatorWindow, &mut Context<OperatorWindow>) + 'static,
    up: impl Fn(&mut OperatorWindow, &mut Context<OperatorWindow>) + 'static,
) -> gpui::AnyElement {
    step_view(
        id,
        label,
        value,
        cx.listener(move |this, _, _, cx| down(this, cx)),
        cx.listener(move |this, _, _, cx| up(this, cx)),
    )
}

/// Whether the chosen words (or the box) have a setting on now.
fn look_flag(this: &OperatorWindow, cx: &App, flag: impl Fn(&TextStyle) -> bool) -> bool {
    let Some(text) = this.design_slide(cx).and_then(|s| {
        let i = this.design.as_ref()?.selected?;
        match s.elements.get(i)?.kind.clone() {
            ElementKind::Text(t) => Some(t),
            _ => None,
        }
    }) else {
        return false;
    };
    flag(&this.chosen_look(&text, cx))
}

fn pic_stepper(
    id: &'static str,
    label: &'static str,
    value: String,
    cx: &mut Context<OperatorWindow>,
    down: impl Fn(&mut Picture) + 'static + Copy,
    up: impl Fn(&mut Picture) + 'static + Copy,
) -> gpui::AnyElement {
    step_view(
        id,
        label,
        value,
        cx.listener(move |this, _, _, cx| this.edit_picture(cx, down)),
        cx.listener(move |this, _, _, cx| this.edit_picture(cx, up)),
    )
}

fn shape_stepper(
    id: &'static str,
    label: &'static str,
    value: String,
    cx: &mut Context<OperatorWindow>,
    down: impl Fn(&mut Shape) + 'static + Copy,
    up: impl Fn(&mut Shape) + 'static + Copy,
) -> gpui::AnyElement {
    step_view(
        id,
        label,
        value,
        cx.listener(move |this, _, _, cx| this.edit_shape(cx, down)),
        cx.listener(move |this, _, _, cx| this.edit_shape(cx, up)),
    )
}

fn step_view(
    id: &'static str,
    label: &'static str,
    value: String,
    down: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    up: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::AnyElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .text_size(px(12.0))
        .child(div().text_color(theme::mist()).child(label))
        .child(tool(format!("{id}-down"), "\u{2212}", true).on_click(down))
        .child(div().min_w(px(38.0)).text_center().child(value))
        .child(tool(format!("{id}-up"), "+", true).on_click(up))
        .into_any_element()
}

/// How far (in pixels) an edge or center is pulled onto a guide.
const SNAP_PX: f32 = 6.0;

/// The smallest shift that puts one of `edges` on one of `targets`, if
/// any is within `reach`: (shift, the guide's position).
fn snap_axis(edges: [f32; 3], targets: &[f32], reach: f32) -> Option<(f32, f32)> {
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

/// Left, center and right of a box (or top, middle and bottom).
fn edges_x(r: Rect) -> [f32; 3] {
    [r.x, r.x + r.width / 2.0, r.x + r.width]
}

fn edges_y(r: Rect) -> [f32; 3] {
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
enum Align {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

/// Lines `rects` up with the box around them, or with the slide when
/// there is only one.
fn align(rects: &mut [Rect], how: Align) {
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
fn space_evenly(rects: &mut [Rect], across: bool) {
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

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect {
            x,
            y,
            width: w,
            height: h,
        }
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
