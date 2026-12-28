//! The live engine as a GPUI entity. Windows observe it and redraw when the
//! snapshot changes; nothing else changes live state.

use std::sync::Arc;

use gpui::Context;
use lucerna_core::{Command, Cursor, Engine, LiveSnapshot, Presentation};

use crate::marks::Marks;

/// Owns the engine and the latest snapshot.
pub struct Live {
    engine: Engine,
    snapshot: Arc<LiveSnapshot>,
    last_error: Option<String>,
    /// The slide the operator lined up in Preview, if any. Without one,
    /// Preview shows the slide `Next` would go to.
    cued: Option<Cursor>,
    /// How often a slide was asked for by name, the live one included.
    shows: u64,
    /// Something on the screens is over and asks for what comes next.
    wants_next: bool,
    /// What the operator drew over the live slide, and its zoom.
    marks: Marks,
}

/// What makes one live slide another one.
fn slide_up(snapshot: &LiveSnapshot) -> (Option<u64>, Option<Cursor>, Option<u64>, bool) {
    (
        snapshot.presentation.as_ref().map(|p| p.id.0),
        snapshot.shown_cursor(),
        snapshot.current_slide().map(|s| s.id.0),
        snapshot.slide_cleared,
    )
}

impl Live {
    /// Creates the engine with `presentation` loaded but not live.
    pub fn new(presentation: Presentation) -> Self {
        let mut engine = Engine::new();
        let last_error = engine
            .apply(Command::Load(presentation))
            .err()
            .map(|error| error.to_string());
        Self {
            snapshot: engine.snapshot(),
            engine,
            last_error,
            cued: None,
            shows: 0,
            wants_next: false,
            marks: Marks::default(),
        }
    }

    /// The slide lined up in Preview: the cued one if it still exists,
    /// otherwise the one `Next` would show, otherwise (not live) the first.
    pub fn preview(&self) -> Option<Cursor> {
        let presentation = self.snapshot.presentation.as_ref()?;
        if let Some(cued) = self.cued
            && presentation.slide(cued.item, cued.slide).is_some()
        {
            return Some(cued);
        }
        if self.snapshot.aside.is_some() {
            // Next stays in what is shown aside.
            return None;
        }
        match self.snapshot.cursor {
            Some(_) => self.snapshot.next_cursor(),
            None => presentation
                .items
                .iter()
                .position(|item| !item.slides.is_empty())
                .map(|item| Cursor::new(item, 0)),
        }
    }

    /// Lines up a slide in Preview without showing it.
    pub fn cue(&mut self, cursor: Cursor, cx: &mut Context<Self>) {
        self.cued = Some(cursor);
        cx.notify();
    }

    /// Shows the slide in Preview, going live if needed.
    pub fn take(&mut self, cx: &mut Context<Self>) {
        match self.preview() {
            Some(cursor) => self.show(cursor, cx),
            None if !self.snapshot.is_live() => self.apply(Command::GoLive(None), cx),
            None => {}
        }
    }

    /// The current live state.
    pub fn snapshot(&self) -> Arc<LiveSnapshot> {
        self.snapshot.clone()
    }

    /// The last refused command, for the operator to see.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// How often a slide was asked for by [`Live::show`]. It moves on also
    /// when the live slide is clicked again.
    pub fn shows(&self) -> u64 {
        self.shows
    }

    /// Asks for what comes next in the run of show. [`Sequences::next`]
    /// answers, since that can be an action.
    ///
    /// [`Sequences::next`]: crate::sequences::Sequences::next
    pub fn ask_next(&mut self, cx: &mut Context<Self>) {
        self.wants_next = true;
        cx.notify();
    }

    /// Whether [`Live::ask_next`] was called since the last look.
    pub fn take_wants_next(&mut self) -> bool {
        std::mem::take(&mut self.wants_next)
    }

    /// What the operator drew over the live slide, and its zoom.
    pub fn marks(&self) -> &Marks {
        &self.marks
    }

    /// Draws or zooms.
    pub fn change_marks(&mut self, change: impl FnOnce(&mut Marks), cx: &mut Context<Self>) {
        change(&mut self.marks);
        cx.notify();
    }

    /// Takes over what the engine made of a command. Drawings and zoom go
    /// with their slide.
    fn follow_engine(&mut self) {
        let before = slide_up(&self.snapshot);
        self.snapshot = self.engine.snapshot();
        if slide_up(&self.snapshot) != before {
            self.marks = Marks::default();
        }
    }

    /// Applies a command and tells observers when something changed.
    pub fn apply(&mut self, command: Command, cx: &mut Context<Self>) {
        self.forget_cue(&command);
        let mut unmarked = false;
        if matches!(command, Command::ClearSlide | Command::End) {
            unmarked = !std::mem::take(&mut self.marks).is_empty();
        }
        match self.engine.apply(command) {
            Ok(events) => {
                let had_error = self.last_error.take().is_some();
                if !events.is_empty() {
                    self.follow_engine();
                }
                if had_error || unmarked || !events.is_empty() {
                    cx.notify();
                }
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
                cx.notify();
            }
        }
    }

    /// Applies a command and returns the engine's refusal instead of only
    /// showing it, for callers that must react to it.
    pub fn try_apply(&mut self, command: Command, cx: &mut Context<Self>) -> Result<(), String> {
        self.forget_cue(&command);
        match self.engine.apply(command) {
            Ok(events) => {
                self.last_error = None;
                if !events.is_empty() {
                    self.follow_engine();
                }
                cx.notify();
                Ok(())
            }
            Err(error) => Err(error.to_string()),
        }
    }

    /// Shows a slide, going live first if needed.
    pub fn show(&mut self, cursor: Cursor, cx: &mut Context<Self>) {
        let command = if self.snapshot.is_live() {
            Command::GoTo(cursor)
        } else {
            Command::GoLive(Some(cursor))
        };
        self.shows += 1;
        self.apply(command, cx);
    }

    /// Turns blank on or off.
    pub fn toggle_blank(&mut self, cx: &mut Context<Self>) {
        let blank = !self.snapshot.blanked;
        self.apply(Command::Blank(blank), cx);
    }

    /// A cue is used up by any move of the live slide, and means nothing in
    /// another presentation.
    fn forget_cue(&mut self, command: &Command) {
        if matches!(
            command,
            Command::Load(_)
                | Command::Unload
                | Command::GoLive(_)
                | Command::GoTo(_)
                | Command::Next
                | Command::Previous
                | Command::End
                | Command::LeavePlace
        ) {
            self.cued = None;
        }
    }
}
