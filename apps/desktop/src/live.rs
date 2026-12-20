//! The live engine as a GPUI entity. Windows observe it and redraw when the
//! snapshot changes; nothing else changes live state.

use std::sync::Arc;

use gpui::Context;
use lucerna_core::{Command, Cursor, Engine, LiveSnapshot, Presentation};

/// Owns the engine and the latest snapshot.
pub struct Live {
    engine: Engine,
    snapshot: Arc<LiveSnapshot>,
    last_error: Option<String>,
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

    /// Applies a command and tells observers when something changed.
    pub fn apply(&mut self, command: Command, cx: &mut Context<Self>) {
        match self.engine.apply(command) {
            Ok(events) => {
                let had_error = self.last_error.take().is_some();
                if !events.is_empty() {
                    self.snapshot = self.engine.snapshot();
                }
                if had_error || !events.is_empty() {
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
        match self.engine.apply(command) {
            Ok(events) => {
                self.last_error = None;
                if !events.is_empty() {
                    self.snapshot = self.engine.snapshot();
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
        self.apply(command, cx);
    }

    /// Turns blank on or off.
    pub fn toggle_blank(&mut self, cx: &mut Context<Self>) {
        let blank = !self.snapshot.blanked;
        self.apply(Command::Blank(blank), cx);
    }

    /// Goes live from the start, or ends the show if it is live.
    pub fn toggle_live(&mut self, cx: &mut Context<Self>) {
        let command = if self.snapshot.is_live() {
            Command::End
        } else {
            Command::GoLive(None)
        };
        self.apply(command, cx);
    }
}
