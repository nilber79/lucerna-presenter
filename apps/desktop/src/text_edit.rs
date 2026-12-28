//! A text box: one line for names, or many lines for words.
//!
//! GPUI 0.3 draws text but has no text box, so this is Lucerna's own. It
//! takes typing through the system's input handler (so accented letters and
//! input methods work), wraps long lines to its width, and supports the
//! usual keys: arrows, Home/End, Backspace/Delete, select with Shift or the
//! mouse, and copy, cut, paste and select all. Owners listen for
//! [`EditorEvent::Changed`] to read the text as it's typed.

use crate::language::t;
use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, KeyBinding,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, NoAction, Pixels, Point,
    SharedString, Style, Subscription, TextRun, UTF16Selection, Window, WrappedLine, actions, div,
    fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::{slide::CaretRow, theme};
use lucerna_core::{ListKind, SOFT_BREAK, TextBox};

actions!(
    text_edit,
    [
        Backspace,
        Delete,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        Newline,
        SoftNewline,
        NextField,
        PreviousField,
        Paste,
        PastePlain,
        Copy,
        Cut,
        Done,
    ]
);

/// How far down a row the mark under a wrong word is.
const UNDER: f32 = 0.86;

/// The most levels a list has under its first.
const DEEPEST: usize = 8;

/// The key context text boxes set while focused.
pub const CONTEXT: &str = "TextEditor";

/// Binds the text box keys. Inside a text box they win over the show keys
/// (arrows, Space, Enter, C, B), so typing never steps slides. Call it after
/// binding the show keys.
pub fn bind_keys(cx: &mut App) {
    let ctx = Some(CONTEXT);
    #[cfg(target_os = "macos")]
    let (all, paste, plain, copy, cut) = ("cmd-a", "cmd-v", "cmd-shift-v", "cmd-c", "cmd-x");
    #[cfg(not(target_os = "macos"))]
    let (all, paste, plain, copy, cut) = ("ctrl-a", "ctrl-v", "ctrl-shift-v", "ctrl-c", "ctrl-x");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("left", Left, ctx),
        KeyBinding::new("right", Right, ctx),
        KeyBinding::new("up", Up, ctx),
        KeyBinding::new("down", Down, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("shift-up", SelectUp, ctx),
        KeyBinding::new("shift-down", SelectDown, ctx),
        KeyBinding::new("home", Home, ctx),
        KeyBinding::new("end", End, ctx),
        KeyBinding::new("shift-home", SelectHome, ctx),
        KeyBinding::new("shift-end", SelectEnd, ctx),
        KeyBinding::new("enter", Newline, ctx),
        KeyBinding::new("ctrl-enter", SoftNewline, ctx),
        KeyBinding::new("shift-enter", SoftNewline, ctx),
        KeyBinding::new("alt-enter", SoftNewline, ctx),
        KeyBinding::new("escape", Done, ctx),
        KeyBinding::new("tab", NextField, ctx),
        KeyBinding::new("shift-tab", PreviousField, ctx),
        KeyBinding::new(all, SelectAll, ctx),
        KeyBinding::new(paste, Paste, ctx),
        KeyBinding::new(plain, PastePlain, ctx),
        KeyBinding::new(plain, PastePlain, Some(crate::slide_editor::CONTEXT)),
        KeyBinding::new(copy, Copy, ctx),
        KeyBinding::new(cut, Cut, ctx),
        // Typed as text here, not show keys.
        KeyBinding::new("space", NoAction, ctx),
        KeyBinding::new("c", NoAction, ctx),
        KeyBinding::new("b", NoAction, ctx),
        KeyBinding::new("pageup", NoAction, ctx),
        KeyBinding::new("pagedown", NoAction, ctx),
    ]);
}

/// What a text box tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorEvent {
    /// The text changed.
    Changed,
    /// Escape, or Enter in a one-line box: the operator is done typing.
    /// The keyboard goes back to the screen (see
    /// [`TextEditor::return_focus_to`]).
    Done,
    /// Enter in a one-line box, before its [`EditorEvent::Done`].
    Entered,
    /// The up or down arrow, in a box above a list of results (see
    /// [`TextEditor::over_a_list`]).
    Up,
    /// See [`EditorEvent::Up`].
    Down,
    /// The left arrow in an empty box above a list.
    Back,
    /// The right arrow in an empty box above a list.
    Forward,
    /// Tab (true) or Shift+Tab in a one-line box: on to the field after or
    /// before it.
    Tab(bool),
    /// The box lost the keyboard, for whatever reason.
    Left,
    /// A word that is spelled wrong was right-clicked: see
    /// [`TextEditor::asked_about`].
    Misspelled,
}

impl EditorEvent {
    /// Whether the operator is done typing.
    pub fn ends_typing(self) -> bool {
        matches!(self, Self::Done | Self::Entered | Self::Left)
    }
}

/// The text as last drawn: where each line starts in the text and on screen.
struct Drawn {
    bounds: Bounds<Pixels>,
    line_height: Pixels,
    /// For each text line: its first byte, its shaped (wrapped) layout and
    /// its top, relative to `bounds`.
    lines: Vec<(usize, WrappedLine, Pixels)>,
}

/// A text box.
pub struct TextEditor {
    focus_handle: FocusHandle,
    content: String,
    placeholder: &'static str,
    multiline: bool,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    is_selecting: bool,
    /// The x the cursor keeps when moving up and down past short lines.
    goal_x: Option<Pixels>,
    drawn: Option<Drawn>,
    /// How far a single line longer than its box is moved to the left.
    slid: Pixels,
    /// Without a box of its own, inside a control that has one.
    pub(crate) bare: bool,
    /// The text box of a slide whose words are typed right on it, and the
    /// slide's height: the slide draws the words, this only the cursor and
    /// the selection.
    on_slide: Option<(TextBox, f32)>,
    /// How far that box is turned, in degrees, and its size.
    turned: (f32, gpui::Size<Pixels>),
    /// Whether stars stand for what is typed, as for a PIN.
    pub(crate) secret: bool,
    /// Where the slide drew the words.
    rows: Vec<CaretRow>,
    /// A click that started the typing, to put the cursor there.
    first_click: Option<Point<Pixels>>,
    /// Where the keyboard goes on Escape.
    return_focus: Option<FocusHandle>,
    over_a_list: bool,
    /// Whether a list of things to put in is open: the arrows, Enter, Tab
    /// and Escape are for that then.
    pub(crate) choosing: bool,
    /// Whether the words typed on the slide are a cell's: Tab goes to the
    /// next one then, and Enter to the one below.
    pub(crate) in_table: bool,
    /// Whether Enter leaves the keyboard here.
    stays: bool,
    /// Whether words that are spelled wrong are marked.
    spells: bool,
    /// Those words, for the text and the dictionaries they were found with.
    misspelled: (String, u64, Vec<Range<usize>>),
    /// The word that was right-clicked, and where.
    pub(crate) asked_about: Option<(Point<Pixels>, Range<usize>)>,
    _blur: Option<Subscription>,
}

impl EventEmitter<EditorEvent> for TextEditor {}

impl Focusable for TextEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextEditor {
    /// A box for many lines of words.
    pub fn multiline(text: impl Into<String>, placeholder: &'static str, cx: &mut App) -> Self {
        Self::new(text.into(), placeholder, true, cx)
    }

    /// A box for one line, such as a name.
    pub fn single_line(text: impl Into<String>, placeholder: &'static str, cx: &mut App) -> Self {
        Self::new(text.into(), placeholder, false, cx)
    }

    fn new(text: String, placeholder: &'static str, multiline: bool, cx: &mut App) -> Self {
        let content = clean(&text, multiline);
        TextEditor {
            focus_handle: cx.focus_handle(),
            content,
            placeholder,
            multiline,
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            is_selecting: false,
            goal_x: None,
            drawn: None,
            slid: px(0.),
            bare: false,
            on_slide: None,
            turned: (0.0, gpui::Size::default()),
            secret: false,
            rows: Vec::new(),
            first_click: None,
            return_focus: None,
            over_a_list: false,
            choosing: false,
            stays: false,
            in_table: false,
            spells: false,
            misspelled: Default::default(),
            asked_about: None,
            _blur: None,
        }
    }

    /// Escape gives the keyboard to `handle`, so the show keys work again.
    pub fn return_focus_to(mut self, handle: FocusHandle) -> Self {
        self.return_focus = Some(handle);
        self
    }

    /// Makes the up and down arrows tell the owner instead of moving the
    /// cursor.
    pub fn over_a_list(mut self) -> Self {
        self.over_a_list = true;
        self
    }

    /// Makes Enter tell the owner and leave the keyboard here, for the next
    /// thing to type.
    pub fn staying(mut self) -> Self {
        self.stays = true;
        self
    }

    /// Marks words that are spelled wrong.
    pub fn spelled(mut self) -> Self {
        self.spells = true;
        self
    }

    /// Looks up the words again if they, or the dictionaries, changed.
    /// Marks them, or not while the words hold more than words.
    pub fn mark_spelling(&mut self, on: bool) {
        self.spells = on;
        if !on {
            self.misspelled = Default::default();
        }
    }

    fn check_spelling(&mut self) {
        let now = crate::spelling::changes();
        if self.spells && (self.misspelled.1 != now || self.misspelled.0 != self.content) {
            let wrong = crate::spelling::wrong(&self.content);
            self.misspelled = (self.content.clone(), now, wrong);
        }
    }

    /// The marked words, without the one that is being typed.
    fn marked_words(&self) -> Vec<Range<usize>> {
        let at = self.selected_range.is_empty().then(|| self.cursor_offset());
        let mut wrong = self.misspelled.2.clone();
        wrong.retain(|r| Some(r.end) != at);
        wrong
    }

    /// The text.
    pub fn text(&self) -> &str {
        &self.content
    }

    /// Replaces the text without telling the owner, for example when the
    /// item being edited changes. The cursor goes to the start.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = clean(text, self.multiline);
        if text == self.content {
            return;
        }
        self.content = text;
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.goal_x = None;
        cx.notify();
    }

    /// Puts `text` in and leaves the cursor about where it was, for undo.
    pub fn set_text_in_place(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.content == text {
            return;
        }
        let was = self.selected_range.end;
        self.set_text(text, cx);
        let mut at = was.min(self.content.len());
        while !self.content.is_char_boundary(at) {
            at -= 1;
        }
        self.selected_range = at..at;
    }

    /// Types on a slide: `text` is the box as the slide shows it, on a slide
    /// `slide_h` pixels tall. `turned` is how far the box is turned and how
    /// large it is; the space given to this editor is then what it covers.
    pub fn set_on_slide(&mut self, text: TextBox, slide_h: f32, turned: (f32, gpui::Size<Pixels>)) {
        self.on_slide = Some((text, slide_h));
        self.turned = turned;
    }

    /// Puts the cursor where the click that started the typing was, or
    /// selects everything.
    pub fn begin_at(&mut self, click: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        self.first_click = click;
        self.selected_range = if click.is_some() {
            0..0
        } else {
            0..self.content.len()
        };
        self.selection_reversed = false;
        cx.notify();
    }

    /// Puts the cursor after the last word.
    pub(crate) fn cursor_to_end(&mut self, cx: &mut Context<Self>) {
        self.selected_range = self.content.len()..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    /// Types `text` over what is selected.
    pub(crate) fn type_in(&mut self, text: &str, cx: &mut Context<Self>) {
        self.type_over(self.selected_range.clone(), text, cx);
    }

    /// Types `text` over the words in `range`.
    pub(crate) fn type_over(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        self.replace(range, text);
        self.marked_range = None;
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    /// Where the letter at `offset` was last drawn on the slide, in the
    /// window: the lower left corner of its row.
    pub(crate) fn seen_at(&self, offset: usize) -> Option<Point<Pixels>> {
        let drawn = self.drawn.as_ref()?;
        let (row, x) = self.slide_place(offset)?;
        let row = &self.rows[row];
        let at = drawn.bounds.origin + point(px(x), px(row.top + row.height));
        Some(if self.turned.0 == 0.0 {
            at
        } else {
            turned_about(drawn.bounds.center(), at, self.turned.0)
        })
    }

    /// The selected bytes of [`TextEditor::text`]; empty when only the
    /// cursor is there.
    pub fn selection(&self) -> Range<usize> {
        self.selected_range.clone()
    }

    /// Whether the box has the keyboard.
    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    /// Where in the words the cursor is, in bytes.
    pub(crate) fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.after_level(offset.min(self.content.len()));
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = offset.min(self.content.len());
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        cx.notify();
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(i, _)| (i < offset).then_some(i))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(i, _)| (i > offset).then_some(i))
            .unwrap_or(self.content.len())
    }

    /// The start and end of the text line holding `offset`.
    fn line_range(&self, offset: usize) -> Range<usize> {
        let start = self.content[..offset]
            .char_indices()
            .rfind(|(_, c)| matches!(*c, '\n' | SOFT_BREAK))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let end = self.content[offset..]
            .find(['\n', SOFT_BREAK])
            .map_or(self.content.len(), |i| offset + i);
        start..end
    }

    // Keys.

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.over_a_list && self.content.is_empty() {
            return cx.emit(EditorEvent::Back);
        }
        self.goal_x = None;
        if self.selected_range.is_empty() {
            let at = self.cursor_offset();
            let (line, level) = self.level_at(at);
            // Before a list line's level is the end of the line before it.
            if self.in_list() && level > 0 && at <= line + level {
                return self.move_to(line.saturating_sub(1), cx);
            }
            self.move_to(self.previous_boundary(at), cx);
        } else {
            self.move_to(self.selected_range.start, cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.over_a_list && self.content.is_empty() {
            return cx.emit(EditorEvent::Forward);
        }
        self.goal_x = None;
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), cx);
        } else {
            self.move_to(self.selected_range.end, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if self.over_a_list || self.choosing {
            return cx.emit(EditorEvent::Up);
        }
        let target = self.vertical(-1);
        self.move_to(target, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if self.over_a_list || self.choosing {
            return cx.emit(EditorEvent::Down);
        }
        let target = self.vertical(1);
        self.move_to(target, cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical(-1);
        self.select_to(target, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical(1);
        self.select_to(target, cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.line_range(self.cursor_offset()).start, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.move_to(self.line_range(self.cursor_offset()).end, cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(self.line_range(self.cursor_offset()).start, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.select_to(self.line_range(self.cursor_offset()).end, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_everything(cx);
    }

    /// Selects all the text, so typing replaces it.
    pub fn select_everything(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let previous = self.previous_boundary(self.cursor_offset());
            self.select_to(previous, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            // The next line of a list comes without its level.
            let next = self.next_boundary(self.cursor_offset());
            self.select_to(self.after_level(next), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    /// Whether words are typed into a list on a slide.
    fn in_list(&self) -> bool {
        let text = self.on_slide.as_ref().map(|(text, _)| text);
        text.is_some_and(|t| t.style.list != ListKind::None)
    }

    /// The start of the line with `offset`, and how many tabs it starts
    /// with: in a list, its level.
    fn level_at(&self, offset: usize) -> (usize, usize) {
        let start = self.content[..offset].rfind('\n').map_or(0, |i| i + 1);
        let rest = &self.content[start..];
        (start, rest.len() - rest.trim_start_matches('\t').len())
    }

    /// `offset`, but not among the tabs that are a list line's level.
    fn after_level(&self, offset: usize) -> usize {
        if !self.in_list() {
            return offset;
        }
        let (start, level) = self.level_at(offset);
        offset.max(start + level)
    }

    /// Ctrl+Enter, Shift+Enter or Alt+Enter: a new row in the same line of a
    /// list, or a new line in a table's cell.
    fn soft_newline(&mut self, _: &SoftNewline, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_table {
            self.break_line(window, cx);
        } else if self.in_list() {
            self.replace_text_in_range(None, SOFT_BREAK.encode_utf8(&mut [0; 4]), window, cx);
        } else {
            self.newline(&Newline, window, cx);
        }
    }

    /// Puts the selected lines one level deeper, or one less deep.
    pub(crate) fn change_level(&mut self, deeper: bool, cx: &mut Context<Self>) {
        let Range { mut start, mut end } = self.selected_range.clone();
        let mut line = self.level_at(end).0;
        let first = self.level_at(start).0;
        loop {
            let level = self.level_at(line).1;
            if deeper && level < DEEPEST {
                self.content.insert(line, '\t');
                end += 1;
                start += usize::from(line == first);
            } else if !deeper && level > 0 {
                self.content.remove(line);
                end = end.saturating_sub(1).max(line);
                if line == first {
                    start = start.saturating_sub(1).max(line);
                }
            }
            if line == first {
                break;
            }
            line = self.level_at(line - 1).0;
        }
        self.selected_range = start..end.max(start);
        self.marked_range = None;
        self.goal_x = None;
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return cx.emit(EditorEvent::Entered);
        }
        if self.in_table {
            return cx.emit(EditorEvent::Entered);
        }
        if self.multiline {
            self.break_line(window, cx);
        } else {
            cx.emit(EditorEvent::Entered);
            if !self.stays {
                self.finish(window, cx);
            }
        }
    }

    /// Starts a new line where the cursor is.
    fn break_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_list() && self.selected_range.is_empty() {
            let at = self.cursor_offset();
            let (start, level) = self.level_at(at);
            // An empty line goes a level up; the next line stays as deep.
            if level > 0 && self.line_range(at) == (start..start + level) {
                return self.change_level(false, cx);
            }
            let tabs = level.min(at - start);
            let next = format!("\n{}", "\t".repeat(tabs));
            return self.replace_text_in_range(None, &next, window, cx);
        }
        self.replace_text_in_range(None, "\n", window, cx);
    }

    fn next_field(&mut self, _: &NextField, window: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return cx.emit(EditorEvent::Entered);
        }
        if self.in_table {
            return cx.emit(EditorEvent::Tab(true));
        }
        if self.on_slide.is_some() {
            let Range { start, end } = self.selected_range.clone();
            let (line, level) = self.level_at(start);
            let at_start = self.in_list() && start <= line + level;
            if at_start || self.content[start..end].contains('\n') {
                return self.change_level(true, cx);
            }
            return self.replace_text_in_range(None, "\t", window, cx);
        }
        if !self.multiline {
            cx.emit(EditorEvent::Tab(true));
        }
    }

    fn previous_field(&mut self, _: &PreviousField, _: &mut Window, cx: &mut Context<Self>) {
        if self.in_table {
            return cx.emit(EditorEvent::Tab(false));
        }
        if self.on_slide.is_some() {
            return self.change_level(false, cx);
        }
        if !self.multiline {
            cx.emit(EditorEvent::Tab(false));
        }
    }

    fn done(&mut self, _: &Done, window: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return cx.emit(EditorEvent::Back);
        }
        self.finish(window, cx);
    }

    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = &self.return_focus {
            window.focus(handle, cx);
        }
        cx.emit(EditorEvent::Done);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if self.on_slide.is_some() {
            // The designer pastes words with their look.
            return cx.propagate();
        }
        self.paste_text(window, cx);
    }

    fn paste_plain(&mut self, _: &PastePlain, window: &mut Window, cx: &mut Context<Self>) {
        if self.on_slide.is_some() {
            return cx.propagate();
        }
        self.paste_text(window, cx);
    }

    fn paste_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = clean(&text, self.multiline);
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    /// The text as it is drawn: stars, as long as it is, for a PIN.
    fn shown(&self) -> String {
        if self.secret {
            "*".repeat(self.content.len())
        } else {
            self.content.clone()
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if self.on_slide.is_some() {
            return cx.propagate();
        }
        if !self.selected_range.is_empty() && !self.secret {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.on_slide.is_some() {
            return cx.propagate();
        }
        if !self.selected_range.is_empty() && !self.secret {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    // Mouse.

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Beside a turned box is what lies under it.
        if self.turned.0 != 0.0
            && let Some(drawn) = &self.drawn
            && !drawn.bounds.contains(&self.upright(event.position))
        {
            window.prevent_default();
            return;
        }
        // Keeps the screen behind from taking the keyboard back.
        cx.stop_propagation();
        window.focus(&self.focus_handle, cx);
        self.is_selecting = true;
        self.goal_x = None;
        let offset = self.offset_for_point(event.position);
        if event.modifiers.shift {
            self.select_to(offset, cx);
        } else if event.click_count == 2 {
            let (start, end) = self.word_at(offset);
            self.selected_range = start..end;
            self.selection_reversed = false;
            cx.notify();
        } else {
            self.move_to(offset, cx);
        }
    }

    /// Right-clicking a marked word asks the owner about it.
    fn on_right_click(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let offset = self.offset_for_point(event.position);
        let word = self
            .misspelled
            .2
            .iter()
            .find(|r| r.start <= offset && offset <= r.end);
        if let Some(word) = word.filter(|_| self.misspelled.0 == self.content) {
            self.asked_about = Some((event.position, word.clone()));
            cx.stop_propagation();
            cx.emit(EditorEvent::Misspelled);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            let offset = self.offset_for_point(event.position);
            self.select_to(offset, cx);
        }
    }

    /// The word around `offset`, for a double click.
    fn word_at(&self, offset: usize) -> (usize, usize) {
        for (start, word) in self.content.split_word_bound_indices() {
            let end = start + word.len();
            if offset >= start && offset <= end && !word.trim().is_empty() {
                return (start, end);
            }
        }
        (offset, offset)
    }

    // Positions.

    /// Where `offset` is drawn, relative to the box's text area.
    fn point_for_offset(&self, offset: usize) -> Option<Point<Pixels>> {
        if self.on_slide.is_some() {
            let (row, x) = self.slide_place(offset)?;
            return Some(point(px(x), px(self.rows[row].top)));
        }
        let drawn = self.drawn.as_ref()?;
        let index = drawn
            .lines
            .iter()
            .rposition(|(start, _, _)| *start <= offset)?;
        let (start, line, top) = &drawn.lines[index];
        let within = (offset - start).min(line.len());
        let at = line.position_for_index(within, drawn.line_height)?;
        Some(point(at.x, *top + at.y))
    }

    /// The row and x of `offset` on the slide.
    fn slide_place(&self, offset: usize) -> Option<(usize, f32)> {
        self.rows.iter().enumerate().rev().find_map(|(n, row)| {
            let first = row.stops.first()?;
            (first.0 <= offset).then(|| {
                let at = row.stops.iter().rev().find(|s| s.0 <= offset);
                (n, at.map_or(first.1, |s| s.1))
            })
        })
    }

    /// The offset nearest `x` in a row on the slide.
    fn slide_offset(&self, row: usize, x: f32) -> usize {
        self.rows
            .get(row)
            .and_then(|r| {
                r.stops
                    .iter()
                    .min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs()))
            })
            .map_or(self.content.len(), |s| s.0)
    }

    /// Where a place in the window would be if the box weren't turned.
    fn upright(&self, position: Point<Pixels>) -> Point<Pixels> {
        match &self.drawn {
            Some(drawn) if self.turned.0 != 0.0 => {
                turned_about(drawn.bounds.center(), position, -self.turned.0)
            }
            _ => position,
        }
    }

    /// The offset nearest a point in window coordinates.
    fn offset_for_point(&self, position: Point<Pixels>) -> usize {
        let Some(drawn) = self.drawn.as_ref() else {
            return self.content.len();
        };
        let local = self.upright(position) - drawn.bounds.origin;
        if local.y < px(0.) && self.on_slide.is_none() {
            return 0;
        }
        self.offset_for_local(local)
    }

    fn offset_for_local(&self, local: Point<Pixels>) -> usize {
        if self.on_slide.is_some() {
            let y = f32::from(local.y);
            let row = self
                .rows
                .iter()
                .position(|r| y < r.top + r.height)
                .unwrap_or(self.rows.len().saturating_sub(1));
            return self.slide_offset(row, f32::from(local.x));
        }
        let Some(drawn) = self.drawn.as_ref() else {
            return self.content.len();
        };
        for (start, line, top) in &drawn.lines {
            let height = line.size(drawn.line_height).height;
            if local.y < *top + height {
                let within = point(local.x.max(px(0.)), (local.y - *top).max(px(0.)));
                let index = match line.closest_index_for_position(within, drawn.line_height) {
                    Ok(i) | Err(i) => i,
                };
                return start + index.min(line.len());
            }
        }
        self.content.len()
    }

    /// The offset one row up (`-1`) or down (`1`) from the cursor.
    fn vertical(&mut self, direction: i32) -> usize {
        let cursor = self.cursor_offset();
        if self.on_slide.is_some() {
            let Some((row, at)) = self.slide_place(cursor) else {
                return cursor;
            };
            let x = f32::from(*self.goal_x.get_or_insert(px(at)));
            return match row.checked_add_signed(direction as isize) {
                None => 0,
                Some(row) if row >= self.rows.len() => self.content.len(),
                Some(row) => self.slide_offset(row, x),
            };
        }
        let (Some(at), Some(line_height)) = (
            self.point_for_offset(cursor),
            self.drawn.as_ref().map(|d| d.line_height),
        ) else {
            return cursor;
        };
        let x = *self.goal_x.get_or_insert(at.x);
        let y = at.y + line_height * direction as f32 + line_height / 2.;
        if y < px(0.) {
            return 0;
        }
        self.offset_for_local(point(x, y))
    }

    // Text offsets the system uses: UTF-16.

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for ch in self.content.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        let mut utf8 = 0;
        for ch in self.content.chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        utf16
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }

    fn replace(&mut self, range: Range<usize>, text: &str) {
        let text = clean(text, self.multiline);
        self.content.replace_range(range.clone(), &text);
        let end = range.start + text.len();
        self.selected_range = end..end;
        self.selection_reversed = false;
        self.goal_x = None;
    }
}

/// Line ends as `\n`; a one-line box gets spaces instead.
fn clean(text: &str, multiline: bool) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if multiline {
        text
    } else {
        text.replace('\n', " ")
    }
}

impl EntityInputHandler for TextEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        self.replace(range, new_text);
        self.marked_range = None;
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        let start = range.start;
        self.replace(range, new_text);
        self.marked_range = (!new_text.is_empty()).then(|| start..start + new_text.len());
        if let Some(selected) = new_selected_range_utf16 {
            let start16 = self.offset_to_utf16(start);
            let len16 = new_text.encode_utf16().count();
            self.selected_range = self.range_from_utf16(
                &(start16 + selected.start.min(len16)..start16 + selected.end.min(len16)),
            );
        }
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        let drawn = self.drawn.as_ref()?;
        let origin = drawn.bounds.origin;
        let line_height = drawn.line_height;
        let start = self.point_for_offset(range.start)?;
        let end = self.point_for_offset(range.end)?;
        Some(Bounds::from_corners(
            origin + start,
            origin + point(end.x.max(start.x), end.y + line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let offset = self.offset_for_point(position);
        Some(self.offset_to_utf16(offset))
    }
}

impl TextEditor {
    /// Where the words in `selected` are on a slide, row by row.
    fn slide_spans(&self, selected: &Range<usize>, bounds: Bounds<Pixels>) -> Vec<Bounds<Pixels>> {
        let spot = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
        let mut selection = Vec::new();
        if !selected.is_empty() {
            for (n, row) in self.rows.iter().enumerate() {
                let Some(first) = row.stops.first() else {
                    continue;
                };
                // A row ends where the next one starts.
                let end = self
                    .rows
                    .get(n + 1)
                    .and_then(|r| r.stops.first())
                    .map_or(self.content.len(), |s| s.0);
                if selected.end <= first.0 || selected.start >= end.max(first.0 + 1) {
                    continue;
                }
                let inside = |s: &&(usize, f32)| s.0 >= selected.start && s.0 <= selected.end;
                let from = row.stops.iter().find(inside).map_or(first.1, |s| s.1);
                let to = row.stops.iter().rev().find(inside).map_or(from, |s| s.1);
                selection.push(Bounds::from_corners(
                    spot(from, row.top),
                    spot(to.max(from + 3.0), row.top + row.height),
                ));
            }
        }
        selection
    }

    /// The selection, the marked words and the cursor on a slide.
    fn slide_marks(&self, bounds: Bounds<Pixels>, line_height: Pixels) -> Prepaint {
        let selected = &self.selected_range;
        let spot = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
        let selection = self.slide_spans(selected, bounds);
        let wrong = self
            .marked_words()
            .iter()
            .flat_map(|r| self.slide_spans(r, bounds))
            .collect();
        let cursor = selected
            .is_empty()
            .then(|| self.slide_place(self.cursor_offset()))
            .flatten()
            .map(|(row, x)| {
                let row = &self.rows[row];
                Bounds::from_corners(spot(x - 1.0, row.top), spot(x + 1.0, row.top + row.height))
            });
        Prepaint {
            origin: bounds.origin,
            lines: Vec::new(),
            selection,
            wrong,
            cursor,
            line_height,
        }
    }
}

/// `at` turned about `middle`.
fn turned_about(middle: Point<Pixels>, at: Point<Pixels>, degrees: f32) -> Point<Pixels> {
    let from = at - middle;
    let (x, y) = crate::slide_editor::turned_by((f32::from(from.x), f32::from(from.y)), degrees);
    middle + point(px(x), px(y))
}

/// Fills `part` of a box that is turned about its `middle`.
fn paint_turned(
    part: Bounds<Pixels>,
    middle: Point<Pixels>,
    degrees: f32,
    color: gpui::Hsla,
    window: &mut Window,
) {
    let corners = [
        part.origin,
        part.top_right(),
        part.bottom_right(),
        part.bottom_left(),
    ]
    .map(|corner| turned_about(middle, corner, degrees));
    let mut path = gpui::PathBuilder::fill();
    path.add_polygon(&corners, true);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// Draws a text box's text, selection and cursor.
struct TextElement {
    editor: Entity<TextEditor>,
}

struct Prepaint {
    /// Where the text starts.
    origin: Point<Pixels>,
    lines: Vec<(usize, WrappedLine, Pixels)>,
    selection: Vec<Bounds<Pixels>>,
    /// Words that are spelled wrong.
    wrong: Vec<Bounds<Pixels>>,
    cursor: Option<Bounds<Pixels>>,
    line_height: Pixels,
}

/// Shapes `text` for a box `width` wide.
fn shape(
    text: &str,
    placeholder: bool,
    width: Pixels,
    window: &mut Window,
) -> Vec<(usize, WrappedLine, Pixels)> {
    let style = window.text_style();
    let font_size = style.font_size.to_pixels(window.rem_size());
    let line_height = window.line_height();
    let color = if placeholder {
        theme::slate()
    } else {
        style.color
    };
    let run = TextRun {
        len: text.len(),
        font: style.font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    // A row that ends inside a line of a list shows as an arrow, which is as
    // long as what it stands for.
    let shown = text.replace(SOFT_BREAK, "\u{21b5}").replace('\t', " ");
    let shaped = window
        .text_system()
        .shape_text(
            SharedString::from(shown),
            font_size,
            &[run],
            Some(width.max(px(10.))),
            None,
        )
        .unwrap_or_default();
    let mut out = Vec::new();
    let mut start = 0;
    let mut top = px(0.);
    for line in shaped {
        let height = line.size(line_height).height;
        let len = line.len();
        out.push((start, line, top));
        start += len + 1;
        top += height;
    }
    out
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let editor = self.editor.read(cx);
        let text = if editor.content.is_empty() {
            t(editor.placeholder).to_string()
        } else {
            editor.content.clone()
        };
        let multiline = editor.multiline;
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if editor.on_slide.is_some() {
            style.size.height = relative(1.).into();
            return (window.request_layout(style, [], cx), ());
        }
        if !multiline {
            style.size.height = window.line_height().into();
            return (window.request_layout(style, [], cx), ());
        }
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.unwrap_or(match available.width {
                gpui::AvailableSpace::Definite(w) => w,
                _ => px(400.),
            });
            let lines = shape(&text, false, width, window);
            let height = lines.last().map_or(window.line_height(), |(_, line, top)| {
                *top + line.size(window.line_height()).height
            });
            size(width, height)
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let line_height = window.line_height();
        if let Some((text, slide_h)) = self.editor.read(cx).on_slide.clone() {
            let (turn, own) = self.editor.read(cx).turned;
            let bounds = if turn == 0.0 {
                bounds
            } else {
                Bounds::centered_at(bounds.center(), own)
            };
            let at = self.editor.read(cx).cursor_offset();
            let rows = crate::slide::typing_rows(&text, at, bounds.size, slide_h, window);
            return self.editor.update(cx, |editor, _| {
                editor.check_spelling();
                editor.rows = rows;
                editor.drawn = Some(Drawn {
                    bounds,
                    line_height,
                    lines: Vec::new(),
                });
                if let Some(click) = editor.first_click.take() {
                    let at = editor.after_level(editor.offset_for_point(click));
                    editor.selected_range = at..at;
                }
                editor.slide_marks(bounds, line_height)
            });
        }
        let (lines, kept, empty, room) = {
            let editor = self.editor.read(cx);
            // One line never wraps; it moves along with the cursor.
            let room = if editor.multiline {
                bounds.size.width
            } else {
                px(100_000.)
            };
            let empty = editor.content.is_empty();
            let text = if empty {
                t(editor.placeholder).to_string()
            } else {
                editor.shown()
            };
            // Shaped twice, once to draw and once to keep for the mouse
            // and the arrow keys; the second comes from GPUI's cache.
            let lines = shape(&text, empty, room, window);
            let kept = if empty {
                Vec::new()
            } else {
                shape(&text, false, room, window)
            };
            (lines, kept, empty, room)
        };
        // Selection and cursor are found from the new layout, so store it
        // first.
        let seen = bounds.size.width;
        let mut bounds = bounds;
        let (selected, cursor_offset, marked) = self.editor.update(cx, |editor, _| {
            editor.check_spelling();
            let long = kept
                .iter()
                .map(|(_, line, _)| line.size(line_height).width)
                .fold(px(0.), Pixels::max);
            editor.drawn = Some(Drawn {
                bounds,
                line_height,
                lines: kept,
            });
            if !editor.multiline {
                // All of it selected starts at its beginning.
                let at = if editor.selected_range == (0..editor.content.len()) {
                    px(0.)
                } else {
                    editor
                        .point_for_offset(editor.cursor_offset())
                        .map_or(px(0.), |p| p.x)
                };
                editor.slid = slid(editor.slid, at, long + px(2.), seen);
                bounds.origin.x -= editor.slid;
                bounds.size.width = seen.max(long) + editor.slid;
                if let Some(drawn) = &mut editor.drawn {
                    drawn.bounds = bounds;
                }
            }
            (
                editor.selected_range.clone(),
                editor.cursor_offset(),
                editor.marked_words(),
            )
        });
        let editor = self.editor.read(cx);
        let spans = |selected: &Range<usize>| {
            let mut selection = Vec::new();
            for (start, line, top) in &lines {
                let end = start + line.len();
                let from = selected.start.max(*start);
                let to = selected.end.min(end);
                if from > to || (from == to && selected.end <= end) {
                    continue;
                }
                let rows = line.size(line_height).height / line_height;
                let a = line
                    .position_for_index(from - start, line_height)
                    .unwrap_or_default();
                let b = line
                    .position_for_index(to - start, line_height)
                    .unwrap_or_default();
                let rows = rows.round() as usize;
                for row in 0..rows.max(1) {
                    let y = line_height * row as f32;
                    if y < a.y || y > b.y {
                        continue;
                    }
                    let left = if y == a.y { a.x } else { px(0.) };
                    let right = if y == b.y {
                        // A selected line end shows as a little extra.
                        if to == end && selected.end > end {
                            b.x + px(6.)
                        } else {
                            b.x
                        }
                    } else {
                        room.min(bounds.size.width)
                    };
                    selection.push(Bounds::from_corners(
                        bounds.origin + point(left, *top + y),
                        bounds.origin + point(right.max(left + px(2.)), *top + y + line_height),
                    ));
                }
            }
            selection
        };
        let selection = if selected.is_empty() {
            Vec::new()
        } else {
            spans(&selected)
        };
        let wrong = marked.iter().flat_map(&spans).collect();
        let cursor = if selected.is_empty() {
            let at = if empty {
                Some(point(px(0.), px(0.)))
            } else {
                editor.point_for_offset(cursor_offset)
            };
            at.map(|at| Bounds::new(bounds.origin + at, size(px(2.), line_height)))
        } else {
            None
        };
        Prepaint {
            origin: bounds.origin,
            lines,
            selection,
            wrong,
            cursor,
            line_height,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.editor.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.editor.clone()),
            cx,
        );
        let turn = self.editor.read(cx).turned.0;
        if turn != 0.0 {
            let middle = bounds.center();
            let shade = theme::preview_blue().opacity(0.35);
            for selection in prepaint.selection.drain(..) {
                paint_turned(selection, middle, turn, shade, window);
            }
            for mut word in prepaint.wrong.drain(..) {
                word.origin.y += word.size.height * UNDER;
                word.size.height = px(2.);
                paint_turned(word, middle, turn, theme::alert(), window);
            }
            if focus_handle.is_focused(window)
                && let Some(cursor) = prepaint.cursor.take()
            {
                paint_turned(cursor, middle, turn, theme::warm_gold(), window);
            }
            return;
        }
        // A long single line shows only its part inside the box.
        let own_box = self.editor.read(cx).on_slide.is_none();
        let mask = own_box.then_some(gpui::ContentMask { bounds });
        window.with_content_mask(mask, |window| {
            for selection in prepaint.selection.drain(..) {
                window.paint_quad(fill(selection, theme::preview_blue().opacity(0.35)));
            }
            for (_, line, top) in &prepaint.lines {
                let _ = line.paint(
                    prepaint.origin + point(px(0.), *top),
                    prepaint.line_height,
                    gpui::TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            for word in prepaint.wrong.drain(..) {
                window.paint_underline(
                    word.origin + point(px(0.), word.size.height * UNDER),
                    word.size.width,
                    &gpui::UnderlineStyle {
                        thickness: px(1.5),
                        color: Some(theme::alert()),
                        wavy: true,
                    },
                );
            }
            if focus_handle.is_focused(window)
                && let Some(cursor) = prepaint.cursor.take()
            {
                window.paint_quad(fill(cursor, theme::warm_gold()));
            }
        });
    }
}

/// How far a line `long` wide is moved to the left in a box `seen` wide so
/// that the cursor `at` shows, moving it no more than needed.
fn slid(now: Pixels, at: Pixels, long: Pixels, seen: Pixels) -> Pixels {
    now.max(at + px(2.) - seen)
        .min(at)
        .min(long - seen)
        .max(px(0.))
}

impl Render for TextEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self._blur.is_none() {
            self._blur = Some(cx.on_blur(&self.focus_handle, window, |this, _, cx| {
                this.is_selecting = false;
                cx.emit(EditorEvent::Left);
                cx.notify();
            }));
        }
        let focused = self.focus_handle.is_focused(window);
        let on_slide = self.on_slide.is_some();
        let base = div()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::soft_newline))
            .on_action(cx.listener(Self::done))
            .on_action(cx.listener(Self::next_field))
            .on_action(cx.listener(Self::previous_field))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::paste_plain))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_click))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .text_color(theme::soft_white())
            .font_family(theme::FONT)
            .text_size(px(15.))
            .line_height(px(22.))
            .child(TextElement {
                editor: cx.entity(),
            });
        if on_slide {
            return base.size_full();
        }
        if self.bare {
            return base
                .w_full()
                .px_1()
                .text_size(px(13.))
                .bg(theme::midnight_navy());
        }
        base.w_full()
            .px_3()
            .py_2()
            .rounded_md()
            .border_1()
            .border_color(if focused {
                theme::preview_blue()
            } else {
                theme::line_strong()
            })
            .bg(theme::midnight_navy())
    }
}
