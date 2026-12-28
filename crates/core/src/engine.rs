//! The live engine: the only owner of live presentation state.
//!
//! User interfaces never change live state directly. They send a [`Command`]
//! to [`Engine::apply`], which either changes state and returns the
//! [`Event`]s that describe the change, or refuses with an [`EngineError`]
//! and changes nothing. Windows and outputs read state through
//! [`Engine::snapshot`], an immutable copy they can keep and draw from.
//!
//! `apply` is synchronous and does no I/O, so live navigation never waits on
//! media loading or saving. Slow work is done elsewhere and reported back as
//! further commands.

use std::fmt;
use std::sync::Arc;

use crate::model::{Item, ItemKind, MediaRef, Presentation, Reach, Slide};

/// A position in a presentation: an item index and a slide index within it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cursor {
    /// Index into [`Presentation::items`].
    pub item: usize,
    /// Index into that item's slides.
    pub slide: usize,
}

impl Cursor {
    /// Creates a cursor.
    pub fn new(item: usize, slide: usize) -> Self {
        Cursor { item, slide }
    }
}

/// A request to change live state.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Prepare a presentation. While another is live, its slide stays on
    /// the outputs (held) until a slide of the new one is shown.
    Load(Presentation),
    /// Replace the prepared presentation with an edited copy. Allowed while
    /// live, as long as the live slide still exists in the edited copy. The
    /// screens keep what they show ([`LiveSnapshot::kept`]) until the slide
    /// is shown again or [`Command::ShowEdits`]; only a sound level follows
    /// at once.
    Update(Presentation),
    /// Replace the prepared presentation with an edited copy and, while
    /// live, move the live position to the cursor in the same step. Used
    /// when an edit moves the live slide, for example a change to the live
    /// song's arrangement. Refused if the cursor isn't a slide of the copy.
    UpdateAt(Presentation, Cursor),
    /// Show the live slide as it is after its edits.
    ShowEdits,
    /// Put an overlay (a logo, a lower third, a message) over the slides,
    /// replacing the one with its id.
    ShowOverlay(Overlay),
    /// Take one overlay off.
    HideOverlay(OverlayKind, u32),
    /// Take every overlay of this kind off.
    ClearOverlays(OverlayKind),
    /// Remove the prepared presentation. Refused while live.
    Unload,
    /// Start showing the presentation, at the given slide or, if `None`, at
    /// the first slide of the first item that has slides.
    GoLive(Option<Cursor>),
    /// Show the next slide, moving into the next item at the end of an item.
    /// Does nothing at the last slide of the presentation.
    Next,
    /// Show the previous slide, moving into the previous item at the start of
    /// an item. Does nothing at the first slide of the presentation.
    Previous,
    /// Show a specific slide.
    GoTo(Cursor),
    /// Show a slide of an item that isn't in the run of show, live or not.
    /// Next and Previous then move in it. Any slide of the run of show, or
    /// clearing the slide, ends it.
    ShowAside(Arc<Item>, usize),
    /// Take the slide off the audience output, keeping the position. The next
    /// navigation command shows a slide again.
    ClearSlide,
    /// Turn the audience output black (`true`) or back on (`false`). The
    /// stage output keeps showing the current slide. Navigation still works
    /// while blanked, so the operator can line up the next slide.
    Blank(bool),
    /// Stop showing the presentation. It stays loaded, and every layer
    /// clears.
    End,
    /// Give up the live place in the run of show without touching anything
    /// else: a background, a message or what is shown aside stays. Used when
    /// the slide is out of sight and its item goes away.
    LeavePlace,
    /// Set a variable's value. Slides show it wherever their words say
    /// `{name}`.
    SetVariable(String, String),
    /// Remove a variable; `{name}` then shows as typed.
    RemoveVariable(String),
    /// Put a video, image or page on the background layer, or clear it
    /// with `None`. It stays until a slide asks for another background or
    /// the layer is cleared. Works whether or not a slide is live.
    SetBackground(Option<MediaRef>),
    /// Clear every layer: the background and the slide go off the outputs
    /// and black ends. The position is kept, so the next slide shows again.
    ClearAll,
    /// Clear everything but the live slide and its own background: what was
    /// there before it.
    ClearAround,
}

/// A change that [`Engine::apply`] made.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A presentation was loaded.
    Loaded,
    /// The prepared presentation was replaced by an edited copy.
    Updated,
    /// The loaded presentation was removed.
    Unloaded,
    /// The presentation went live at this position.
    WentLive(Cursor),
    /// The live position changed.
    Moved {
        /// Where the cursor was.
        from: Cursor,
        /// Where it is now.
        to: Cursor,
    },
    /// A slide from outside the run of show is on.
    AsideShown,
    /// The slide was taken off the audience output.
    SlideCleared,
    /// The live slide shows its edits.
    EditsShown,
    /// A slide is on the audience output again after being cleared.
    SlideRestored,
    /// The audience output was blanked or unblanked.
    BlankChanged(bool),
    /// The presentation stopped being live.
    Ended,
    /// The background layer changed.
    BackgroundChanged,
    /// A variable changed.
    VariableChanged,
    /// The overlay layer changed.
    OverlaysChanged,
}

/// Why [`Engine::apply`] refused a command. A refused command changes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// The command needs a loaded presentation.
    NoPresentation,
    /// The presentation has no slides to show.
    NoSlides,
    /// The command needs a live presentation.
    NotLive,
    /// The command can't run while a presentation is live.
    Live,
    /// The cursor doesn't point at a slide.
    OutOfRange(Cursor),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::NoPresentation => write!(f, "no presentation is loaded"),
            EngineError::NoSlides => write!(f, "the presentation has no slides"),
            EngineError::NotLive => write!(f, "the presentation is not live"),
            EngineError::Live => write!(f, "end the live presentation first"),
            EngineError::OutOfRange(c) => {
                write!(
                    f,
                    "there is no slide {} in item {}",
                    c.slide + 1,
                    c.item + 1
                )
            }
        }
    }
}

impl std::error::Error for EngineError {}

/// What an overlay is. Each kind is a layer of its own: it is cleared on
/// its own, and its ids are its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    /// Words the operator types: a parked car, a word to the preacher.
    Message,
    /// A design kept ready: a logo, a lower third, credits.
    Design,
    /// A question from the people in the room, or a poll. See
    /// [`crate::audience`].
    Audience,
    /// What is being said. See [`crate::captions`].
    Captions,
}

/// Which screens an overlay is on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum OverlayPlace {
    /// Over the slides, wherever they show.
    #[default]
    Audience,
    /// On outputs that show a stage layout.
    Stage,
    /// On these outputs, by id.
    Outputs(Vec<u32>),
}

/// Something shown over what outputs show.
#[derive(Debug, Clone, PartialEq)]
pub struct Overlay {
    /// What it is.
    pub kind: OverlayKind,
    /// A stable id among its kind.
    pub id: u32,
    /// The operator's name for it.
    pub name: String,
    /// Which screens show it.
    pub place: OverlayPlace,
    /// What it shows. Its background and fill aren't used.
    pub slide: Slide,
}

/// The slide left on the outputs after its run of show was switched for
/// another.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    /// The slide.
    pub slide: Slide,
    /// The name of the item it belongs to.
    pub item_name: String,
}

/// An item shown aside from the run of show, such as a passage someone
/// asked for just now. Next and Previous stay in it; the run of show keeps
/// its place and goes on with any of its slides.
#[derive(Debug, Clone, PartialEq)]
pub struct Aside {
    /// What is shown.
    pub item: Arc<Item>,
    /// Which of its slides.
    pub slide: usize,
}

impl Aside {
    /// The slide it shows.
    pub fn current(&self) -> Option<&Slide> {
        self.item.slides.get(self.slide)
    }

    /// The slide `Next` would show.
    pub fn next(&self) -> Option<&Slide> {
        self.item.slides.get(self.slide + 1)
    }
}

/// Slides as the screens still show them, although they were edited since.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Kept {
    /// The live slide before its edits.
    pub current: Option<Slide>,
    /// The slide after it before its edits, for people on stage.
    pub next: Option<Slide>,
}

/// An immutable copy of live state, cheap to clone and safe to hand to any
/// window or output.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LiveSnapshot {
    /// Increases by one with every change. Outputs can skip redrawing when
    /// the version they last drew is current.
    pub version: u64,
    /// The prepared presentation, if any, with its latest edits.
    pub presentation: Option<Arc<Presentation>>,
    /// The live position, or `None` when nothing is live.
    pub cursor: Option<Cursor>,
    /// Whether the slide has been taken off the audience output.
    pub slide_cleared: bool,
    /// Whether everything was cleared at once: then nothing of the live
    /// slide shows anywhere, its color included, until a slide is shown again.
    pub all_cleared: bool,
    /// Whether the audience output is black.
    pub blanked: bool,
    /// The background layer: what plays behind the slides, if anything.
    pub background: Option<MediaRef>,
    /// The background the live slide asked for. A slide's background goes
    /// on the layer only when it differs from the one the slide before
    /// asked for, so a cleared background stays cleared through the rest
    /// of a song that carries it on every slide.
    pub requested_background: Option<MediaRef>,
    /// Named values slides can show: `{name}` in their words.
    pub variables: std::collections::BTreeMap<String, String>,
    /// A slide of an earlier presentation still on the outputs.
    pub held: Option<Arc<Held>>,
    /// What the screens keep showing while the live slide is edited.
    pub kept: Option<Arc<Kept>>,
    /// What is shown aside from the run of show, if anything.
    pub aside: Option<Aside>,
    /// What shows over the slides, the newest last.
    pub overlays: Vec<Arc<Overlay>>,
}

impl LiveSnapshot {
    /// Whether a presentation is live.
    pub fn is_live(&self) -> bool {
        self.cursor.is_some()
    }

    /// The live slide, if any, whether or not it is cleared or blanked.
    pub fn current_slide(&self) -> Option<&Slide> {
        if let Some(aside) = &self.aside {
            return aside.current();
        }
        let Some(cursor) = self.cursor else {
            return self.held.as_ref().map(|h| &h.slide);
        };
        if let Some(kept) = self.kept.as_ref().and_then(|k| k.current.as_ref()) {
            return Some(kept);
        }
        self.presentation.as_ref()?.slide(cursor.item, cursor.slide)
    }

    /// The slide `Next` would show, as the people on stage see it.
    pub fn next_slide(&self) -> Option<&Slide> {
        if let Some(aside) = &self.aside {
            return aside.next();
        }
        if let Some(kept) = self.kept.as_ref().and_then(|k| k.next.as_ref()) {
            return Some(kept);
        }
        let next = self.next_cursor()?;
        self.presentation.as_ref()?.slide(next.item, next.slide)
    }

    /// Whether the slide on the screens was edited since it was shown.
    pub fn has_edits(&self) -> bool {
        self.kept.is_some() && self.aside.is_none()
    }

    /// Where the slide in front of the audience is in the run of show;
    /// `None` while something is shown aside from it.
    pub fn shown_cursor(&self) -> Option<Cursor> {
        self.cursor.filter(|_| self.aside.is_none())
    }

    /// Whether the audience has a slide in front of it (black aside).
    pub fn shows_slide(&self) -> bool {
        self.current_slide().is_some() && !self.slide_cleared
    }

    /// Whether anything is there to see: a slide, a background, a message or
    /// an overlay. After Clear all there isn't, although the run
    /// of show stays live at its place.
    pub fn shows_anything(&self) -> bool {
        self.shows_slide() || self.background.is_some() || !self.overlays.is_empty()
    }

    /// The live slide as the stage follows it: also while the audience has
    /// black, but not once it was cleared.
    pub fn stage_slide(&self) -> Option<&Slide> {
        self.current_slide().filter(|_| !self.slide_cleared)
    }

    /// How long the live slide takes to fade in, in milliseconds, if it or
    /// its presentation says so.
    pub fn fade_ms(&self) -> Option<u32> {
        let own = self.current_slide()?.cue.fade_ms;
        own.or_else(|| {
            if let Some(aside) = &self.aside {
                return aside.item.fade_ms;
            }
            let item = self.cursor?.item;
            self.presentation.as_ref()?.items.get(item)?.fade_ms
        })
    }

    /// The name of the live item.
    pub fn item_name(&self) -> Option<&str> {
        if let Some(aside) = &self.aside {
            return Some(&aside.item.name);
        }
        match self.cursor {
            Some(c) => Some(&self.presentation.as_ref()?.items.get(c.item)?.name),
            None => self.held.as_ref().map(|h| h.item_name.as_str()),
        }
    }

    /// The position `Next` would move to, if any.
    pub fn next_cursor(&self) -> Option<Cursor> {
        let presentation = self.presentation.as_ref()?;
        match self.cursor {
            Some(cursor) => next_cursor(presentation, cursor),
            None => self.held.as_ref().and_then(|_| first_cursor(presentation)),
        }
    }
}

/// The single owner of live state.
#[derive(Debug, Default)]
pub struct Engine {
    state: Arc<LiveSnapshot>,
}

impl Engine {
    /// An engine with nothing loaded.
    pub fn new() -> Self {
        Engine::default()
    }

    /// The current state. Holding a snapshot never blocks the engine.
    pub fn snapshot(&self) -> Arc<LiveSnapshot> {
        Arc::clone(&self.state)
    }

    /// Applies a command. On success returns what changed, which may be
    /// nothing (for example `Next` on the last slide). On error nothing
    /// changed.
    pub fn apply(&mut self, command: Command) -> Result<Vec<Event>, EngineError> {
        let mut next = (*self.state).clone();
        let edit = matches!(command, Command::Update(_) | Command::UpdateAt(..));
        let mut events = step(&mut next, command)?;
        if edit {
            // The screens keep what they show, so no media starts either.
            next.kept = keep(&self.state, &next);
            if follow_trim(&mut next) {
                events.push(Event::BackgroundChanged);
            }
        } else {
            let shown_again = events.iter().any(|e| {
                matches!(
                    e,
                    Event::Loaded
                        | Event::WentLive(_)
                        | Event::Moved { .. }
                        | Event::AsideShown
                        | Event::SlideRestored
                        | Event::EditsShown
                        | Event::Ended
                )
            });
            if shown_again {
                next.kept = None;
            }
            if !next.all_cleared && next.kept.is_none() && follow_background(&mut next) {
                events.push(Event::BackgroundChanged);
            }
        }
        if !events.is_empty() {
            next.version = self.state.version + 1;
            self.state = Arc::new(next);
        }
        Ok(events)
    }
}

fn step(state: &mut LiveSnapshot, command: Command) -> Result<Vec<Event>, EngineError> {
    match command {
        Command::Load(presentation) => {
            if state.aside.is_some() {
                // It isn't part of the run of show, so it stays.
                state.cursor = None;
                state.held = None;
            } else if state.is_live() {
                state.held = match (state.slide_cleared, state.current_slide()) {
                    (false, Some(slide)) => Some(Arc::new(Held {
                        slide: slide.clone(),
                        item_name: state.item_name().unwrap_or_default().to_string(),
                    })),
                    _ => None,
                };
                state.cursor = None;
            }
            state.presentation = Some(Arc::new(presentation));
            Ok(vec![Event::Loaded])
        }
        Command::Update(presentation) => {
            if state.presentation.is_none() {
                return Err(EngineError::NoPresentation);
            }
            if let Some(cursor) = state.cursor {
                check(&presentation, cursor)?;
            }
            state.presentation = Some(Arc::new(presentation));
            Ok(vec![Event::Updated])
        }
        Command::UpdateAt(presentation, cursor) => {
            if state.presentation.is_none() {
                return Err(EngineError::NoPresentation);
            }
            let Some(from) = state.cursor else {
                state.presentation = Some(Arc::new(presentation));
                return Ok(vec![Event::Updated]);
            };
            check(&presentation, cursor)?;
            state.presentation = Some(Arc::new(presentation));
            let mut events = vec![Event::Updated];
            if from != cursor {
                state.cursor = Some(cursor);
                events.push(Event::Moved { from, to: cursor });
            }
            Ok(events)
        }
        Command::ShowEdits => Ok(if state.kept.take().is_some() {
            vec![Event::EditsShown]
        } else {
            vec![]
        }),
        Command::Unload => {
            if state.is_live() {
                return Err(EngineError::Live);
            }
            if state.presentation.take().is_none() {
                return Ok(vec![]);
            }
            Ok(vec![Event::Unloaded])
        }
        Command::GoLive(start) => {
            let presentation = state
                .presentation
                .as_ref()
                .ok_or(EngineError::NoPresentation)?;
            let cursor = match start {
                Some(c) => check(presentation, c)?,
                None => first_cursor(presentation).ok_or(EngineError::NoSlides)?,
            };
            if state.is_live() {
                return move_to(state, cursor);
            }
            state.cursor = Some(cursor);
            state.slide_cleared = false;
            state.all_cleared = false;
            state.held = None;
            state.aside = None;
            Ok(vec![Event::WentLive(cursor)])
        }
        Command::ShowAside(item, slide) => {
            if slide >= item.slides.len() {
                return Err(EngineError::NoSlides);
            }
            let same = state
                .aside
                .as_ref()
                .is_some_and(|a| a.slide == slide && a.item == item);
            if same && !state.slide_cleared {
                return Ok(vec![]);
            }
            state.aside = Some(Aside { item, slide });
            state.held = None;
            state.slide_cleared = false;
            state.all_cleared = false;
            Ok(vec![Event::AsideShown])
        }
        Command::Next | Command::Previous if state.aside.is_some() => {
            let next = command == Command::Next;
            Ok(match state.aside.as_mut() {
                Some(aside) => {
                    let to = if next {
                        (aside.slide + 1).min(aside.item.slides.len() - 1)
                    } else {
                        aside.slide.saturating_sub(1)
                    };
                    if to == aside.slide {
                        vec![]
                    } else {
                        aside.slide = to;
                        vec![Event::AsideShown]
                    }
                }
                None => vec![],
            })
        }
        Command::Next if state.held.is_some() => step(state, Command::GoLive(None)),
        Command::Previous if state.held.is_some() => Ok(vec![]),
        Command::Next => {
            let (presentation, from) = live(state)?;
            match next_cursor(presentation, from) {
                Some(to) => move_to(state, to),
                None => Ok(vec![]),
            }
        }
        Command::Previous => {
            let (presentation, from) = live(state)?;
            match previous_cursor(presentation, from) {
                Some(to) => move_to(state, to),
                None => Ok(vec![]),
            }
        }
        Command::GoTo(to) => {
            let (presentation, _) = live(state)?;
            let to = check(presentation, to)?;
            move_to(state, to)
        }
        Command::ClearSlide => {
            if state.aside.take().is_some() {
                // What was live before it doesn't come back by itself.
                state.slide_cleared = state.is_live();
                return Ok(vec![Event::SlideCleared]);
            }
            if state.held.take().is_some() {
                return Ok(vec![Event::SlideCleared]);
            }
            live(state)?;
            if state.slide_cleared {
                return Ok(vec![]);
            }
            state.slide_cleared = true;
            Ok(vec![Event::SlideCleared])
        }
        Command::Blank(on) => {
            if state.blanked == on {
                return Ok(vec![]);
            }
            state.blanked = on;
            Ok(vec![Event::BlankChanged(on)])
        }
        Command::End => {
            let mut events = Vec::new();
            if state.blanked {
                state.blanked = false;
                events.push(Event::BlankChanged(false));
            }
            if state.background.take().is_some() {
                events.push(Event::BackgroundChanged);
            }
            state.requested_background = None;
            if !state.overlays.is_empty() {
                state.overlays.clear();
                events.push(Event::OverlaysChanged);
            }
            if state.held.take().is_some() || state.aside.take().is_some() {
                events.push(Event::SlideCleared);
            }
            if state.is_live() {
                state.cursor = None;
                state.slide_cleared = false;
                state.all_cleared = false;
                events.push(Event::Ended);
            }
            Ok(events)
        }
        Command::LeavePlace => {
            if !state.is_live() {
                return Ok(vec![]);
            }
            state.cursor = None;
            state.held = None;
            state.slide_cleared = false;
            state.all_cleared = false;
            state.requested_background = None;
            Ok(vec![Event::Ended])
        }
        Command::SetBackground(media) => {
            if state.background == media {
                return Ok(vec![]);
            }
            state.background = media;
            Ok(vec![Event::BackgroundChanged])
        }
        Command::ShowOverlay(overlay) => {
            state
                .overlays
                .retain(|o| (o.kind, o.id) != (overlay.kind, overlay.id));
            state.overlays.push(Arc::new(overlay));
            Ok(vec![Event::OverlaysChanged])
        }
        Command::HideOverlay(kind, id) => {
            let before = state.overlays.len();
            state.overlays.retain(|o| (o.kind, o.id) != (kind, id));
            Ok(if state.overlays.len() == before {
                vec![]
            } else {
                vec![Event::OverlaysChanged]
            })
        }
        Command::ClearOverlays(kind) => {
            let before = state.overlays.len();
            state.overlays.retain(|o| o.kind != kind);
            Ok(if state.overlays.len() == before {
                Vec::new()
            } else {
                vec![Event::OverlaysChanged]
            })
        }
        Command::SetVariable(name, value) => {
            let name = name.trim().to_string();
            if name.is_empty() {
                return Ok(Vec::new());
            }
            let changed = state.variables.insert(name, value.clone()).as_ref() != Some(&value);
            Ok(if changed {
                vec![Event::VariableChanged]
            } else {
                Vec::new()
            })
        }
        Command::RemoveVariable(name) => Ok(if state.variables.remove(name.trim()).is_some() {
            vec![Event::VariableChanged]
        } else {
            Vec::new()
        }),
        Command::ClearAround => {
            let mut events = Vec::new();
            let own = state
                .current_slide()
                .is_some_and(|s| s.background.is_some());
            if !own && state.background.take().is_some() {
                events.push(Event::BackgroundChanged);
            }
            if !state.overlays.is_empty() {
                state.overlays.clear();
                events.push(Event::OverlaysChanged);
            }
            Ok(events)
        }
        Command::ClearAll => {
            let mut events = Vec::new();
            if state.background.take().is_some() {
                events.push(Event::BackgroundChanged);
            }
            if !state.overlays.is_empty() {
                state.overlays.clear();
                events.push(Event::OverlaysChanged);
            }
            if state.held.take().is_some() || state.aside.take().is_some() {
                events.push(Event::SlideCleared);
            }
            if state.is_live() && !state.all_cleared {
                state.slide_cleared = true;
                state.all_cleared = true;
                events.push(Event::SlideCleared);
            }
            // The next slide shown brings its background again.
            state.requested_background = None;
            if state.blanked {
                state.blanked = false;
                events.push(Event::BlankChanged(false));
            }
            Ok(events)
        }
    }
}

/// What the screens keep showing after an edit that made `after` of
/// `before`: the slides that look different now.
fn keep(before: &LiveSnapshot, after: &LiveSnapshot) -> Option<Arc<Kept>> {
    let cursor = after.cursor?;
    let presentation = after.presentation.as_ref()?;
    let place = |state: &LiveSnapshot, c: Cursor| {
        let item = state.presentation.as_ref()?.items.get(c.item)?;
        Some((item.id, item.slides.get(c.slide)?.id))
    };
    let shown = LiveSnapshot {
        aside: None,
        ..before.clone()
    };
    let current = shown
        .current_slide()
        .zip(presentation.slide(cursor.item, cursor.slide))
        .and_then(|(old, new)| kept(old, new));
    // When another slide comes next now, the stage has to know.
    let next = before
        .next_cursor()
        .zip(after.next_cursor())
        .filter(|(old, new)| place(before, *old) == place(after, *new))
        .and_then(|(_, c)| shown.next_slide().zip(presentation.slide(c.item, c.slide)))
        .and_then(|(old, new)| kept(old, new));
    (current.is_some() || next.is_some()).then(|| Arc::new(Kept { current, next }))
}

/// `old` if it looks different from `new`, at the new sound level.
fn kept(old: &Slide, new: &Slide) -> Option<Slide> {
    let mut old = old.clone();
    old.id = new.id;
    // Guides never show.
    old.guides = new.guides.clone();
    if let (Some(old), Some(new)) = (&mut old.background, &new.background)
        && old.path == new.path
    {
        old.trim_db = new.trim_db;
    }
    (old != *new).then_some(old)
}

/// After an edit of the live slide: a changed sound level of the media
/// playing is heard at once. Returns whether it changed.
fn follow_trim(state: &mut LiveSnapshot) -> bool {
    let Some(new) = state.current_slide().and_then(|s| s.background.clone()) else {
        return false;
    };
    let follow = |media: &mut Option<MediaRef>| match media {
        Some(media) if media.path == new.path && media.trim_db != new.trim_db => {
            media.trim_db = new.trim_db;
            true
        }
        _ => false,
    };
    follow(&mut state.requested_background);
    follow(&mut state.background)
}

/// Puts the live slide's background on the layer when it asks for a
/// different one than the slide before. Returns whether the layer changed.
fn follow_background(state: &mut LiveSnapshot) -> bool {
    let Some(slide) = state.current_slide() else {
        return false;
    };
    let wanted = slide.background.clone();
    if wanted == state.requested_background {
        return false;
    }
    let before = std::mem::replace(&mut state.requested_background, wanted.clone());
    match wanted {
        Some(media) if state.background.as_ref() != Some(&media) => {
            state.background = Some(media);
            true
        }
        // A web page or a lyric video is the slide's own: it goes with it.
        None if before.as_ref().is_some_and(|before| {
            before.is_web()
                && state
                    .background
                    .as_ref()
                    .is_some_and(|b| b.same_source(before))
        }) =>
        {
            state.background = None;
            true
        }
        _ => false,
    }
}

fn live(state: &LiveSnapshot) -> Result<(&Presentation, Cursor), EngineError> {
    let presentation = state
        .presentation
        .as_ref()
        .ok_or(EngineError::NoPresentation)?;
    let cursor = state.cursor.ok_or(EngineError::NotLive)?;
    Ok((presentation, cursor))
}

/// Moves the live cursor, showing the slide again if it was cleared.
fn move_to(state: &mut LiveSnapshot, to: Cursor) -> Result<Vec<Event>, EngineError> {
    let from = state.cursor.ok_or(EngineError::NotLive)?;
    let mut events = Vec::new();
    if state.aside.take().is_some() {
        events.push(Event::SlideRestored);
    }
    if from != to {
        state.cursor = Some(to);
        events.push(Event::Moved { from, to });
    } else {
        // Showing the same slide again brings back a cleared background.
        state.requested_background = None;
    }
    state.all_cleared = false;
    if state.kept.is_some() && events.is_empty() {
        events.push(Event::EditsShown);
    }
    if state.slide_cleared {
        state.slide_cleared = false;
        events.push(Event::SlideRestored);
    }
    Ok(events)
}

fn check(presentation: &Presentation, cursor: Cursor) -> Result<Cursor, EngineError> {
    presentation
        .slide(cursor.item, cursor.slide)
        .map(|_| cursor)
        .ok_or(EngineError::OutOfRange(cursor))
}

fn first_cursor(presentation: &Presentation) -> Option<Cursor> {
    presentation
        .items
        .iter()
        .position(|item| !item.slides.is_empty())
        .map(|item| Cursor::new(item, 0))
}

pub(crate) fn next_cursor(presentation: &Presentation, from: Cursor) -> Option<Cursor> {
    let item = presentation.items.get(from.item)?;
    if from.slide + 1 < item.slides.len() {
        return Some(Cursor::new(from.item, from.slide + 1));
    }
    presentation
        .items
        .iter()
        .enumerate()
        .skip(from.item + 1)
        .find(|(_, item)| !item.slides.is_empty())
        .map(|(index, _)| Cursor::new(index, 0))
}

/// What Next gets to in the run of show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// The slide [`Command::Next`] shows.
    Slide,
    /// The action or playlist in this row.
    Row(usize),
}

/// What comes after the slide at `from`, or after the action or playlist in
/// row `past` when that is where the operator is. Rows that say so, and
/// ones with nothing in them, are passed.
pub fn next_stop(presentation: &Presentation, from: Cursor, past: Option<usize>) -> Option<Stop> {
    if past.is_none() && from.slide + 1 < presentation.items.get(from.item)?.slides.len() {
        return Some(Stop::Slide);
    }
    let start = past.unwrap_or(from.item) + 1;
    presentation
        .items
        .iter()
        .enumerate()
        .skip(start)
        .find_map(|(row, item)| match item.kind {
            ItemKind::Action(_) | ItemKind::Playlist(_) => {
                (item.reach != Reach::Skip).then_some(Stop::Row(row))
            }
            ItemKind::Header => None,
            ItemKind::Slides => (!item.slides.is_empty()).then_some(Stop::Slide),
        })
}

fn previous_cursor(presentation: &Presentation, from: Cursor) -> Option<Cursor> {
    if from.slide > 0 {
        return Some(Cursor::new(from.item, from.slide - 1));
    }
    presentation.items[..from.item.min(presentation.items.len())]
        .iter()
        .enumerate()
        .rev()
        .find(|(_, item)| !item.slides.is_empty())
        .map(|(index, item)| Cursor::new(index, item.slides.len() - 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Item, Slide};

    /// Items: A (2 slides), empty, B (1 slide), C (3 slides).
    fn sample() -> Presentation {
        Presentation::new(
            1,
            "Sunday",
            vec![
                Item::new(1, "A", vec![Slide::text(1, "a1"), Slide::text(2, "a2")]),
                Item::new(2, "Empty", vec![]),
                Item::new(3, "B", vec![Slide::text(1, "b1")]),
                Item::new(
                    4,
                    "C",
                    vec![
                        Slide::text(1, "c1"),
                        Slide::text(2, "c2"),
                        Slide::text(3, "c3"),
                    ],
                ),
            ],
        )
    }

    fn live_engine() -> Engine {
        let mut engine = Engine::new();
        engine.apply(Command::Load(sample())).unwrap();
        engine.apply(Command::GoLive(None)).unwrap();
        engine
    }

    fn cursor(engine: &Engine) -> Cursor {
        engine.snapshot().cursor.expect("live")
    }

    #[test]
    fn a_passage_aside_moves_by_itself_and_the_show_keeps_its_place() {
        let mut engine = live_engine();
        engine.apply(Command::Next).unwrap();
        let place = cursor(&engine);
        let verses = (1..=3).map(|n| Slide::text(n, format!("v{n}"))).collect();
        let passage = Arc::new(Item::new(9, "John 3", verses));
        let words = |engine: &Engine| {
            let now = engine.snapshot();
            now.current_slide()
                .map(|s| crate::layout::slide_text(s, None))
        };

        engine
            .apply(Command::ShowAside(passage.clone(), 1))
            .unwrap();
        assert_eq!(words(&engine).as_deref(), Some("v2"));
        engine.apply(Command::Next).unwrap();
        assert_eq!(words(&engine).as_deref(), Some("v3"));
        // It stays at its last verse.
        assert_eq!(engine.apply(Command::Next), Ok(vec![]));
        engine.apply(Command::Previous).unwrap();
        assert_eq!(words(&engine).as_deref(), Some("v2"));
        assert_eq!(engine.snapshot().shown_cursor(), None);
        assert_eq!(cursor(&engine), place);

        // Clearing ends it, and the show goes on from its place.
        engine.apply(Command::ClearSlide).unwrap();
        assert!(engine.snapshot().aside.is_none());
        engine.apply(Command::Next).unwrap();
        assert_eq!(words(&engine).as_deref(), Some("b1"));

        // So does any slide of the show.
        engine.apply(Command::ShowAside(passage, 0)).unwrap();
        engine.apply(Command::GoTo(place)).unwrap();
        assert_eq!(words(&engine).as_deref(), Some("a2"));
    }

    #[test]
    fn update_while_live_keeps_the_position() {
        let mut engine = live_engine();
        engine.apply(Command::Next).unwrap();
        let mut edited = sample();
        edited.name = "Edited".into();
        let events = engine.apply(Command::Update(edited)).unwrap();
        assert_eq!(events, vec![Event::Updated]);
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.presentation.as_ref().unwrap().name, "Edited");
        assert_eq!(snapshot.cursor, Some(Cursor::new(0, 1)));
    }

    #[test]
    fn edits_reach_the_screens_only_when_asked() {
        let words = |engine: &Engine| {
            let now = engine.snapshot();
            let text = |s: Option<&Slide>| s.map(|s| crate::layout::slide_text(s, None));
            (
                text(now.current_slide()).unwrap_or_default(),
                text(now.next_slide()).unwrap_or_default(),
            )
        };
        let edited = |a: &str, b: &str| {
            let mut p = sample();
            p.items[0].slides[0] = Slide::text(1, a);
            p.items[0].slides[1] = Slide::text(2, b);
            Command::Update(p)
        };
        let shows = |a: &str, b: &str| (a.to_string(), b.to_string());
        let mut engine = live_engine();
        engine.apply(edited("x1", "a2")).unwrap();
        engine.apply(edited("y1", "y2")).unwrap();
        assert_eq!(words(&engine), shows("a1", "a2"));
        assert!(engine.snapshot().has_edits());

        // Taking the edits back leaves nothing to show.
        engine.apply(edited("a1", "a2")).unwrap();
        assert!(!engine.snapshot().has_edits());

        engine.apply(edited("y1", "y2")).unwrap();
        engine.apply(Command::Blank(true)).unwrap();
        assert_eq!(words(&engine), shows("a1", "a2"));
        engine.apply(Command::ShowEdits).unwrap();
        assert_eq!(words(&engine), shows("y1", "y2"));
        assert_eq!(engine.apply(Command::ShowEdits), Ok(vec![]));

        // Showing the slide again, or the next one, shows them too.
        engine.apply(edited("z1", "z2")).unwrap();
        engine.apply(Command::GoTo(Cursor::new(0, 0))).unwrap();
        assert_eq!(words(&engine), shows("z1", "z2"));
        engine.apply(edited("a1", "a2")).unwrap();
        engine.apply(Command::Next).unwrap();
        assert_eq!(words(&engine), shows("a2", "b1"));
    }

    #[test]
    fn update_that_removes_the_live_slide_is_refused() {
        let mut engine = live_engine();
        engine.apply(Command::Next).unwrap();
        let mut edited = sample();
        edited.items[0].slides.truncate(1);
        let before = engine.snapshot();
        assert_eq!(
            engine.apply(Command::Update(edited)),
            Err(EngineError::OutOfRange(Cursor::new(0, 1)))
        );
        assert_eq!(engine.snapshot(), before);
    }

    #[test]
    fn update_at_moves_the_live_slide_with_the_edit() {
        let mut engine = live_engine();
        engine.apply(Command::Next).unwrap();
        let mut edited = sample();
        edited.items[0].slides.remove(0);
        let to = Cursor::new(0, 0);
        let events = engine.apply(Command::UpdateAt(edited, to)).unwrap();
        assert_eq!(
            events,
            vec![
                Event::Updated,
                Event::Moved {
                    from: Cursor::new(0, 1),
                    to
                }
            ]
        );
        assert_eq!(cursor(&engine), to);
    }

    #[test]
    fn update_at_refuses_a_cursor_outside_the_edit() {
        let mut engine = live_engine();
        let before = engine.snapshot();
        let bad = Cursor::new(0, 5);
        assert_eq!(
            engine.apply(Command::UpdateAt(sample(), bad)),
            Err(EngineError::OutOfRange(bad))
        );
        assert_eq!(engine.snapshot(), before);
    }

    #[test]
    fn update_at_when_not_live_only_updates() {
        let mut engine = Engine::new();
        engine.apply(Command::Load(sample())).unwrap();
        let events = engine
            .apply(Command::UpdateAt(sample(), Cursor::new(9, 9)))
            .unwrap();
        assert_eq!(events, vec![Event::Updated]);
        assert!(!engine.snapshot().is_live());
    }

    #[test]
    fn update_needs_a_loaded_presentation() {
        let mut engine = Engine::new();
        assert_eq!(
            engine.apply(Command::Update(sample())),
            Err(EngineError::NoPresentation)
        );
    }

    #[test]
    fn go_live_starts_at_first_slide() {
        let engine = live_engine();
        assert_eq!(cursor(&engine), Cursor::new(0, 0));
        assert!(engine.snapshot().is_live());
    }

    #[test]
    fn go_live_skips_leading_empty_items() {
        let mut p = sample();
        p.items.insert(0, Item::new(9, "Empty first", vec![]));
        let mut engine = Engine::new();
        engine.apply(Command::Load(p)).unwrap();
        engine.apply(Command::GoLive(None)).unwrap();
        assert_eq!(cursor(&engine), Cursor::new(1, 0));
    }

    #[test]
    fn next_walks_every_slide_skipping_empty_items() {
        let mut engine = live_engine();
        let mut seen = vec![cursor(&engine)];
        for _ in 0..10 {
            engine.apply(Command::Next).unwrap();
            seen.push(cursor(&engine));
        }
        seen.dedup();
        assert_eq!(
            seen,
            vec![
                Cursor::new(0, 0),
                Cursor::new(0, 1),
                Cursor::new(2, 0),
                Cursor::new(3, 0),
                Cursor::new(3, 1),
                Cursor::new(3, 2),
            ]
        );
    }

    #[test]
    fn next_at_end_changes_nothing() {
        let mut engine = live_engine();
        engine.apply(Command::GoTo(Cursor::new(3, 2))).unwrap();
        let before = engine.snapshot();
        assert_eq!(engine.apply(Command::Next).unwrap(), vec![]);
        assert_eq!(engine.snapshot(), before);
    }

    #[test]
    fn next_stops_at_actions_on_its_way() {
        let mut p = sample();
        p.items
            .insert(1, Item::row(8, "Lights", ItemKind::Action(1)));
        p.items
            .insert(2, Item::row(9, "Loop", ItemKind::Playlist(1)));
        let last = Cursor::new(0, 1);
        assert_eq!(next_stop(&p, Cursor::new(0, 0), None), Some(Stop::Slide));
        assert_eq!(next_stop(&p, last, None), Some(Stop::Row(1)));
        assert_eq!(next_stop(&p, last, Some(1)), Some(Stop::Row(2)));
        assert_eq!(next_stop(&p, last, Some(2)), Some(Stop::Slide));
        p.items[1].reach = Reach::Skip;
        assert_eq!(next_stop(&p, last, None), Some(Stop::Row(2)));
        // At the end there is nothing more.
        assert_eq!(next_stop(&p, Cursor::new(5, 2), None), None);
    }

    #[test]
    fn previous_moves_back_into_previous_item_last_slide() {
        let mut engine = live_engine();
        engine.apply(Command::GoTo(Cursor::new(2, 0))).unwrap();
        engine.apply(Command::Previous).unwrap();
        assert_eq!(cursor(&engine), Cursor::new(0, 1));
    }

    #[test]
    fn previous_at_start_changes_nothing() {
        let mut engine = live_engine();
        assert_eq!(engine.apply(Command::Previous).unwrap(), vec![]);
        assert_eq!(cursor(&engine), Cursor::new(0, 0));
    }

    #[test]
    fn goto_out_of_range_is_refused_and_changes_nothing() {
        let mut engine = live_engine();
        let before = engine.snapshot();
        for bad in [Cursor::new(1, 0), Cursor::new(0, 2), Cursor::new(99, 0)] {
            assert_eq!(
                engine.apply(Command::GoTo(bad)),
                Err(EngineError::OutOfRange(bad))
            );
        }
        assert_eq!(engine.snapshot(), before);
    }

    #[test]
    fn navigation_needs_a_live_presentation() {
        let mut engine = Engine::new();
        assert_eq!(
            engine.apply(Command::Next),
            Err(EngineError::NoPresentation)
        );
        engine.apply(Command::Load(sample())).unwrap();
        assert_eq!(engine.apply(Command::Next), Err(EngineError::NotLive));
        assert_eq!(engine.apply(Command::ClearSlide), Err(EngineError::NotLive));
    }

    #[test]
    fn go_live_needs_slides() {
        let mut engine = Engine::new();
        engine
            .apply(Command::Load(Presentation::new(2, "Empty", vec![])))
            .unwrap();
        assert_eq!(
            engine.apply(Command::GoLive(None)),
            Err(EngineError::NoSlides)
        );
    }

    #[test]
    fn switching_while_live_keeps_the_slide_on_screen() {
        let mut engine = live_engine();
        let other = Presentation::new(
            2,
            "Other",
            vec![Item::new(1, "Z", vec![Slide::text(1, "z1")])],
        );
        engine.apply(Command::Load(other)).unwrap();
        let snapshot = engine.snapshot();
        assert!(!snapshot.is_live());
        assert!(snapshot.shows_slide());
        assert_eq!(
            snapshot.current_slide().unwrap().elements[0]
                .words()
                .unwrap(),
            "a1"
        );
        assert_eq!(snapshot.item_name(), Some("A"));
        assert_eq!(snapshot.next_cursor(), Some(Cursor::new(0, 0)));
        engine.apply(Command::Next).unwrap();
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.cursor, Some(Cursor::new(0, 0)));
        assert!(snapshot.held.is_none());
        assert_eq!(engine.apply(Command::Unload), Err(EngineError::Live));
    }

    #[test]
    fn a_held_slide_clears() {
        let mut engine = live_engine();
        engine.apply(Command::Load(sample())).unwrap();
        engine.apply(Command::ClearSlide).unwrap();
        assert!(!engine.snapshot().shows_slide());
        assert_eq!(engine.apply(Command::ClearSlide), Err(EngineError::NotLive));
    }

    #[test]
    fn overlays_stack_and_clear() {
        let mut engine = Engine::new();
        let overlay = |kind: OverlayKind, id: u32| Overlay {
            kind,
            place: OverlayPlace::Audience,
            id,
            name: format!("O{id}"),
            slide: Slide::text(1, "hi"),
        };
        for id in [1, 2, 1] {
            engine
                .apply(Command::ShowOverlay(overlay(OverlayKind::Message, id)))
                .unwrap();
        }
        let ids: Vec<u32> = engine.snapshot().overlays.iter().map(|o| o.id).collect();
        assert_eq!(ids, [2, 1]);
        // A design with the same id is something else.
        let logo = overlay(OverlayKind::Design, 2);
        engine.apply(Command::ShowOverlay(logo)).unwrap();
        engine
            .apply(Command::HideOverlay(OverlayKind::Message, 2))
            .unwrap();
        assert_eq!(engine.snapshot().overlays.len(), 2);
        engine
            .apply(Command::ClearOverlays(OverlayKind::Message))
            .unwrap();
        assert_eq!(engine.snapshot().overlays[0].kind, OverlayKind::Design);
        engine.apply(Command::ClearAll).unwrap();
        assert!(engine.snapshot().overlays.is_empty());
    }

    #[test]
    fn clear_keeps_position_and_next_shows_a_slide_again() {
        let mut engine = live_engine();
        assert_eq!(
            engine.apply(Command::ClearSlide).unwrap(),
            vec![Event::SlideCleared]
        );
        assert!(engine.snapshot().slide_cleared);
        assert_eq!(cursor(&engine), Cursor::new(0, 0));
        let events = engine.apply(Command::Next).unwrap();
        assert_eq!(
            events,
            vec![
                Event::Moved {
                    from: Cursor::new(0, 0),
                    to: Cursor::new(0, 1)
                },
                Event::SlideRestored
            ]
        );
        assert!(!engine.snapshot().slide_cleared);
    }

    #[test]
    fn retaking_the_cleared_slide_restores_it() {
        let mut engine = live_engine();
        engine.apply(Command::ClearSlide).unwrap();
        let events = engine.apply(Command::GoTo(Cursor::new(0, 0))).unwrap();
        assert_eq!(events, vec![Event::SlideRestored]);
    }

    #[test]
    fn blank_survives_navigation() {
        let mut engine = live_engine();
        engine.apply(Command::Blank(true)).unwrap();
        engine.apply(Command::Next).unwrap();
        assert!(engine.snapshot().blanked);
        assert_eq!(cursor(&engine), Cursor::new(0, 1));
        assert_eq!(engine.apply(Command::Blank(true)).unwrap(), vec![]);
    }

    #[test]
    fn version_increases_only_on_change() {
        let mut engine = live_engine();
        let v = engine.snapshot().version;
        engine.apply(Command::Previous).unwrap();
        assert_eq!(engine.snapshot().version, v);
        engine.apply(Command::Next).unwrap();
        assert_eq!(engine.snapshot().version, v + 1);
    }

    #[test]
    fn held_snapshots_do_not_change() {
        let mut engine = live_engine();
        let held = engine.snapshot();
        engine.apply(Command::Next).unwrap();
        assert_eq!(held.cursor, Some(Cursor::new(0, 0)));
    }

    #[test]
    fn leaving_the_place_keeps_the_background_and_what_is_aside() {
        let mut engine = Engine::new();
        engine
            .apply(Command::Load(Presentation::new(
                1,
                "Service",
                vec![Item::new(1, "Song", vec![Slide::text(1, "Words")])],
            )))
            .unwrap();
        engine.apply(Command::GoLive(None)).unwrap();
        let clouds = MediaRef::looping("clouds.mp4");
        engine
            .apply(Command::SetBackground(Some(clouds.clone())))
            .unwrap();
        engine.apply(Command::ClearSlide).unwrap();
        assert_eq!(
            engine.apply(Command::LeavePlace).unwrap(),
            vec![Event::Ended]
        );
        let now = engine.snapshot();
        assert!(!now.is_live());
        assert_eq!(now.background, Some(clouds));
        // Its item can go now.
        engine
            .apply(Command::Update(Presentation::new(1, "Service", vec![])))
            .unwrap();
        assert_eq!(engine.apply(Command::LeavePlace).unwrap(), vec![]);
    }

    #[test]
    fn end_stops_live_and_keeps_presentation() {
        let mut engine = live_engine();
        assert_eq!(engine.apply(Command::End).unwrap(), vec![Event::Ended]);
        let s = engine.snapshot();
        assert!(!s.is_live());
        assert!(s.presentation.is_some());
        assert_eq!(engine.apply(Command::End).unwrap(), vec![]);
    }
}

#[cfg(test)]
mod layer_tests {
    use super::*;
    use crate::model::{Item, MediaRef, Slide};

    fn with_background(slides: &[&str], media: Option<&str>) -> Vec<Slide> {
        slides
            .iter()
            .enumerate()
            .map(|(i, text)| {
                let mut slide = Slide::text(i as u64 + 1, *text);
                slide.background = media.map(MediaRef::looping);
                slide
            })
            .collect()
    }

    /// Song (video on every slide), Notice (no background), Hymn (same
    /// video), Closing (another video).
    fn engine() -> Engine {
        let presentation = Presentation::new(
            1,
            "Sunday",
            vec![
                Item::new(1, "Song", with_background(&["s1", "s2"], Some("a.mp4"))),
                Item::new(2, "Notice", with_background(&["n1"], None)),
                Item::new(3, "Hymn", with_background(&["h1"], Some("a.mp4"))),
                Item::new(4, "Closing", with_background(&["c1"], Some("b.mp4"))),
            ],
        );
        let mut engine = Engine::new();
        engine.apply(Command::Load(presentation)).unwrap();
        engine
    }

    fn background(engine: &Engine) -> Option<String> {
        engine
            .snapshot()
            .background
            .as_ref()
            .map(|m| m.path.clone())
    }

    #[test]
    fn a_slide_background_stays_until_another_replaces_it() {
        let mut engine = engine();
        engine.apply(Command::GoLive(None)).unwrap();
        assert_eq!(background(&engine).as_deref(), Some("a.mp4"));
        engine.apply(Command::GoTo(Cursor::new(1, 0))).unwrap();
        assert_eq!(background(&engine).as_deref(), Some("a.mp4"));
        engine.apply(Command::GoTo(Cursor::new(3, 0))).unwrap();
        assert_eq!(background(&engine).as_deref(), Some("b.mp4"));
    }

    #[test]
    fn a_cleared_background_stays_cleared_through_the_song() {
        let mut engine = engine();
        engine.apply(Command::GoLive(None)).unwrap();
        engine.apply(Command::SetBackground(None)).unwrap();
        engine.apply(Command::Next).unwrap();
        assert_eq!(background(&engine), None);
        // A later item that asks for it again brings it back.
        engine.apply(Command::Next).unwrap();
        engine.apply(Command::Next).unwrap();
        assert_eq!(background(&engine).as_deref(), Some("a.mp4"));
    }

    #[test]
    fn showing_the_same_slide_again_brings_its_background_back() {
        let mut engine = engine();
        engine.apply(Command::GoLive(None)).unwrap();
        engine.apply(Command::SetBackground(None)).unwrap();
        engine.apply(Command::GoTo(Cursor::new(0, 0))).unwrap();
        assert_eq!(background(&engine).as_deref(), Some("a.mp4"));
    }

    #[test]
    fn media_put_on_the_live_slide_waits_until_it_is_shown_again() {
        let mut engine = engine();
        engine.apply(Command::GoLive(None)).unwrap();
        let mut edited = (*engine.snapshot().presentation.clone().unwrap()).clone();
        edited.items[0].slides[0].background = Some(MediaRef::looping("new.mp4"));
        engine.apply(Command::Update(edited)).unwrap();
        assert_eq!(background(&engine).as_deref(), Some("a.mp4"));
        engine.apply(Command::GoTo(Cursor::new(0, 0))).unwrap();
        assert_eq!(background(&engine).as_deref(), Some("new.mp4"));
    }

    #[test]
    fn a_trim_change_on_the_live_slide_is_heard_at_once() {
        let mut engine = engine();
        engine.apply(Command::GoLive(None)).unwrap();
        let mut edited = (*engine.snapshot().presentation.clone().unwrap()).clone();
        edited.items[0].slides[0].background = Some(MediaRef::looping("a.mp4").with_trim(-6));
        engine.apply(Command::Update(edited)).unwrap();
        assert_eq!(engine.snapshot().background.as_ref().unwrap().trim_db, -6);
    }

    #[test]
    fn clearing_around_a_slide_leaves_what_is_its_own() {
        let mut engine = engine();
        engine.apply(Command::GoLive(None)).unwrap();
        engine.apply(Command::ClearAround).unwrap();
        assert_eq!(background(&engine).as_deref(), Some("a.mp4"));
        assert!(engine.snapshot().shows_slide());
        // A slide without a background: the one from before goes.
        let mut edited = (*engine.snapshot().presentation.clone().unwrap()).clone();
        edited.items[0].slides[0].background = None;
        engine.apply(Command::Update(edited)).unwrap();
        engine.apply(Command::GoTo(Cursor::new(0, 0))).unwrap();
        assert_eq!(background(&engine).as_deref(), Some("a.mp4"));
        engine.apply(Command::ClearAround).unwrap();
        assert_eq!(background(&engine), None);
        assert!(engine.snapshot().shows_slide());
    }

    #[test]
    fn clear_all_clears_every_layer_and_keeps_the_position() {
        let mut engine = engine();
        engine.apply(Command::GoLive(None)).unwrap();
        engine.apply(Command::Blank(true)).unwrap();
        engine.apply(Command::ClearAll).unwrap();
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.background, None);
        assert!(snapshot.slide_cleared);
        assert!(!snapshot.blanked);
        assert_eq!(snapshot.cursor, Some(Cursor::new(0, 0)));
        assert!(snapshot.is_live() && !snapshot.shows_anything());
        assert!(snapshot.stage_slide().is_none());
        // Pressed again, nothing changes.
        assert!(engine.apply(Command::ClearAll).unwrap().is_empty());
        // The next slide comes back whole.
        engine.apply(Command::Next).unwrap();
        let snapshot = engine.snapshot();
        assert!(!snapshot.slide_cleared && !snapshot.all_cleared);
        assert_eq!(
            snapshot.background,
            snapshot.current_slide().unwrap().background
        );
    }

    #[test]
    fn a_web_page_goes_with_its_slide() {
        let mut page = Slide::text(1, "");
        page.background = Some(MediaRef::once("https://example.com/setlist"));
        let show = Presentation::new(
            3,
            "Web",
            vec![
                Item::new(1, "Page", vec![page, Slide::text(2, "words")]),
                Item::new(2, "Other", vec![Slide::text(3, "more")]),
            ],
        );
        let mut engine = Engine::new();
        engine.apply(Command::Load(show)).unwrap();
        for away in [Cursor::new(0, 1), Cursor::new(1, 0)] {
            engine
                .apply(Command::GoLive(Some(Cursor::new(0, 0))))
                .unwrap();
            assert!(background(&engine).is_some());
            engine.apply(Command::GoTo(away)).unwrap();
            assert_eq!(background(&engine), None);
        }
    }

    #[test]
    fn a_background_can_play_with_nothing_live() {
        let mut engine = engine();
        engine
            .apply(Command::SetBackground(Some(MediaRef::looping("loop.mp4"))))
            .unwrap();
        assert_eq!(background(&engine).as_deref(), Some("loop.mp4"));
        engine.apply(Command::End).unwrap();
        assert_eq!(background(&engine), None);
    }
}
