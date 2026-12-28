//! Presentations, items and slides.
//!
//! A presentation is an ordered list of items. Each item produces the slides
//! that the engine steps through. For now the only item kind is plain text
//! slides; songs, scripture, images and video will be added as content kinds
//! that produce slides, so the engine never needs to know about them.

use std::fmt;

use crate::data::DataBox;
use crate::design::{Fill, Picture, PictureFit, Shape, TextBox};
use crate::layout::{BoxContent, Condition};
use crate::sequence::Step;
use crate::song::{SlideChord, Song};
use crate::template::{Slot, main_text};
use crate::{
    plan::{PlanLink, Planned},
    timing::Timing,
};

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u64);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

id_type!(
    /// Identifies a presentation.
    PresentationId
);
id_type!(
    /// Identifies an item within a presentation.
    ItemId
);
id_type!(
    /// Identifies a slide within an item.
    SlideId
);

/// A rectangle in slide coordinates, where (0, 0) is the top left of the slide
/// and (1, 1) the bottom right. Outputs scale it to their own resolution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge, 0.0 to 1.0.
    pub x: f32,
    /// Top edge, 0.0 to 1.0.
    pub y: f32,
    /// Width, 0.0 to 1.0.
    pub width: f32,
    /// Height, 0.0 to 1.0.
    pub height: f32,
}

impl Rect {
    /// The whole slide.
    pub const FULL: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };

    /// The box at these places.
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    /// Where this box goes when `whole`, which it is a part of, is turned by
    /// `degrees` about its middle. It has to be turned as much itself.
    pub fn carried(self, whole: Rect, degrees: f32, aspect: f32) -> Rect {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let middle = (whole.x + whole.width / 2.0, whole.y + whole.height / 2.0);
        let x = (self.x + self.width / 2.0 - middle.0) * aspect;
        let y = self.y + self.height / 2.0 - middle.1;
        Rect {
            x: middle.0 + (x * cos - y * sin) / aspect - self.width / 2.0,
            y: middle.1 + x * sin + y * cos - self.height / 2.0,
            ..self
        }
    }

    /// The upright box around this one when it is turned by `degrees`
    /// about its middle, on a slide `aspect` times as wide as it is high.
    pub fn turned(self, degrees: f32, aspect: f32) -> Rect {
        if degrees == 0.0 {
            return self;
        }
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (sin, cos) = (sin.abs(), cos.abs());
        let width = self.width * cos + self.height * sin / aspect;
        let height = self.height * cos + self.width * sin * aspect;
        Rect {
            x: self.x + (self.width - width) / 2.0,
            y: self.y + (self.height - height) / 2.0,
            width,
            height,
        }
    }
}

/// Something drawn on a slide for the audience.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    /// Where it sits on the slide.
    pub bounds: Rect,
    /// How far it is turned about its middle, clockwise in degrees, from 0
    /// up to 360. `bounds` is where it sits before that.
    pub turn: f32,
    /// What it is.
    pub kind: ElementKind,
    /// Can't be selected or moved on the canvas.
    pub locked: bool,
    /// Not drawn (but kept).
    pub hidden: bool,
    /// Elements with the same group move together.
    pub group: Option<u32>,
    /// What it is to a template: design, or a placeholder for the slide's
    /// own words or picture. `None` for an element of the slide's own.
    pub slot: Option<Slot>,
    /// On a stage layout: what the box shows instead of its own words, such
    /// as the next slide's.
    pub source: Option<BoxContent>,
    /// How it comes in when the slide is shown; `None` to be there at once
    /// (or with the output's own fade).
    pub entrance: Option<Entrance>,
    /// What the operator calls it; empty to go by what it is.
    pub name: String,
    /// When it shows; `None` for always.
    pub show_when: Option<Condition>,
}

/// How an element comes in when its slide is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entrance {
    /// The way it moves.
    pub kind: EntranceKind,
    /// How long that takes, in milliseconds.
    pub ms: u32,
    /// How long it waits first, in milliseconds.
    pub delay_ms: u32,
}

impl Default for Entrance {
    fn default() -> Self {
        Entrance {
            kind: EntranceKind::Fade,
            ms: 500,
            delay_ms: 0,
        }
    }
}

impl Entrance {
    /// How far along it is `elapsed` milliseconds after the slide was
    /// shown: 0 not there yet, 1 in place. It slows down toward the end.
    pub fn progress(&self, elapsed: u32) -> f32 {
        let Some(gone) = elapsed.checked_sub(self.delay_ms) else {
            return 0.0;
        };
        if gone >= self.ms {
            return 1.0;
        }
        let left = 1.0 - gone as f32 / self.ms as f32;
        1.0 - left * left * left
    }

    /// When it is in place, in milliseconds after the slide was shown.
    pub fn end(&self) -> u32 {
        self.delay_ms.saturating_add(self.ms)
    }
}

/// The ways an element can come in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntranceKind {
    /// Appears slowly.
    Fade,
    /// Comes up from a little below.
    Rise,
    /// Comes down from a little above.
    Drop,
    /// Comes in from the left side.
    FromLeft,
    /// Comes in from the right side.
    FromRight,
    /// Is uncovered from left to right.
    Wipe,
}

/// The kinds of things a slide can hold.
#[derive(Debug, Clone, PartialEq)]
pub enum ElementKind {
    /// Words.
    Text(TextBox),
    /// A picture file.
    Picture(Picture),
    /// A rectangle, ellipse or line.
    Shape(Shape),
    /// A table or a chart.
    Data(DataBox),
    /// Snow, confetti and other small things that move.
    Effect(crate::particles::Effect),
}

impl Element {
    /// An element of `kind` at `bounds`.
    pub fn new(kind: ElementKind, bounds: Rect) -> Self {
        Element {
            bounds,
            turn: 0.0,
            kind,
            locked: false,
            hidden: false,
            group: None,
            slot: None,
            source: None,
            entrance: None,
            name: String::new(),
            show_when: None,
        }
    }

    /// A text box with plain words in the default look.
    pub fn text(text: impl Into<String>, bounds: Rect) -> Self {
        Element::new(ElementKind::Text(TextBox::plain(text)), bounds)
    }

    /// Turns it to `degrees`, brought into 0 up to 360.
    pub fn set_turn(&mut self, degrees: f32) {
        let turn = if degrees.is_finite() {
            // To a tenth, so four quarters end where they began.
            ((degrees * 10.0).round() / 10.0).rem_euclid(360.0)
        } else {
            0.0
        };
        self.turn = if turn >= 360.0 { 0.0 } else { turn };
    }

    /// The name others know it by: the operator's, or else that of the
    /// placeholder it is.
    pub fn label(&self) -> Option<&str> {
        match &self.slot {
            _ if !self.name.is_empty() => Some(&self.name),
            Some(Slot::Placeholder(name)) => Some(name),
            _ => None,
        }
    }

    /// Has it show `source` instead of its own words, or those again.
    pub fn set_source(&mut self, source: Option<BoxContent>) {
        let was = match &self.source {
            Some(BoxContent::Variable(name)) => Some(format!("{{{name}}}")),
            _ => None,
        };
        let now = match &source {
            Some(BoxContent::Variable(name)) => Some(format!("{{{name}}}")),
            _ => None,
        };
        if let Some(text) = self.text_box_mut() {
            // A slide's words name the variable, as when it is typed.
            match now {
                Some(now) => text.set_text(&now),
                None if was == Some(text.text()) => text.set_text(""),
                None => {}
            }
        }
        self.source = source;
    }

    /// The element's words, if it is a text box.
    pub fn words(&self) -> Option<String> {
        match &self.kind {
            ElementKind::Text(text) => Some(text.text()),
            ElementKind::Data(data) => Some(data.text()),
            _ => None,
        }
    }

    /// The text box, if it is one.
    pub fn text_box(&self) -> Option<&TextBox> {
        match &self.kind {
            ElementKind::Text(text) => Some(text),
            _ => None,
        }
    }

    /// Its text box to change, if it is one.
    pub fn text_box_mut(&mut self) -> Option<&mut TextBox> {
        match &mut self.kind {
            ElementKind::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// What a video does at its end when it doesn't loop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AtEnd {
    /// Its last picture stays.
    #[default]
    Hold,
    /// The next slide goes on screen.
    Next,
    /// The background clears.
    Clear,
}

/// Whether `path` is the address of a camera or a screen.
pub fn is_live(path: &str) -> bool {
    path.starts_with("camera://") || path.starts_with("screen://")
}

/// How a video or picture looks different from its file. All zero is as it
/// is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct PictureFilter {
    /// Lighter or darker, -100 to 100 percent.
    pub brightness: i8,
    /// How far light and dark are apart, -100 to 100 percent.
    pub contrast: i8,
    /// How strong the colors are: -100 is gray, 100 three times as strong.
    pub saturation: i8,
    /// How blurred it is, 0 to 100 percent.
    pub blur: u8,
}

impl PictureFilter {
    /// Whether it changes nothing.
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }
}

/// A video file shown behind a slide's elements. Core only names the file;
/// playing it is the media crate's job.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MediaRef {
    /// Path to the file, as the operator chose it.
    pub path: String,
    /// Start again from the beginning when it ends.
    pub looping: bool,
    /// This item's own sound level, in whole dB, on top of its strip's
    /// fader: negative for a video mixed too loud. 0 leaves it as it is.
    pub trim_db: i32,
    /// Where it starts, in milliseconds.
    pub start_ms: u32,
    /// Where it ends, in milliseconds; 0 is the file's own end.
    pub end_ms: u32,
    /// What happens at the end when it doesn't loop.
    pub at_end: AtEnd,
    /// How it fills the screen.
    pub fit: PictureFit,
    /// How much darker it shows, 0 to 90 percent, so words stand out.
    pub dim: u8,
    /// How it looks different from its file.
    pub filter: PictureFilter,
}

impl MediaRef {
    /// The quietest trim: −24 dB.
    pub const TRIM_MIN_DB: i32 = -24;
    /// The loudest trim: +12 dB.
    pub const TRIM_MAX_DB: i32 = 12;

    /// A video that loops, as backgrounds usually do.
    pub fn looping(path: impl Into<String>) -> Self {
        MediaRef {
            looping: true,
            ..MediaRef::once(path)
        }
    }

    /// A video that plays once.
    pub fn once(path: impl Into<String>) -> Self {
        MediaRef {
            path: path.into(),
            looping: false,
            trim_db: 0,
            start_ms: 0,
            end_ms: 0,
            at_end: AtEnd::Hold,
            fit: PictureFit::Fill,
            dim: 0,
            filter: PictureFilter::default(),
        }
    }

    /// Whether it is a camera or a screen: it has no length and no end.
    pub fn is_live(&self) -> bool {
        is_live(&self.path)
    }

    /// Whether it is a web page, a lyric video included.
    pub fn is_web(&self) -> bool {
        self.path.starts_with("https://") || self.path.starts_with("http://")
    }

    /// Whether `other` plays the same thing the same way, whatever its
    /// trim: a trim change doesn't need the media opened again.
    pub fn same_source(&self, other: &MediaRef) -> bool {
        self.path == other.path
            && self.looping == other.looping
            && self.start_ms == other.start_ms
            && self.end_ms == other.end_ms
    }

    /// Returns the reference with its trim set, kept within
    /// [`MediaRef::TRIM_MIN_DB`]..=[`MediaRef::TRIM_MAX_DB`].
    pub fn with_trim(mut self, trim_db: i32) -> Self {
        self.trim_db = trim_db.clamp(Self::TRIM_MIN_DB, Self::TRIM_MAX_DB);
        self
    }
}

/// What happens by itself when a slide goes on screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cue {
    /// What is done, in order, such as another layout for an output.
    pub steps: Vec<Step>,
    /// Go to the next slide after this many milliseconds.
    pub next_after_ms: Option<u32>,
    /// A sound file to play.
    pub audio: Option<String>,
    /// Go to the next slide when that sound ends.
    pub next_after_sound: bool,
    /// How long it takes to fade in, in milliseconds (0: a cut); `None` is
    /// the presentation's or the output's own.
    pub fade_ms: Option<u32>,
}

impl Cue {
    /// Whether nothing happens.
    pub fn is_empty(&self) -> bool {
        *self == Cue::default()
    }
}

/// One screen of content.
#[derive(Debug, Clone, PartialEq)]
pub struct Slide {
    /// The slide's id, unique within its item.
    pub id: SlideId,
    /// What the audience sees.
    pub elements: Vec<Element>,
    /// Notes for the stage display only. Never shown to the audience.
    pub stage_notes: String,
    /// Video behind the elements, if any.
    pub background: Option<MediaRef>,
    /// Color behind everything; `None` is black.
    pub fill: Option<Fill>,
    /// The name of the template the slide was made from, if any.
    pub template: Option<String>,
    /// What happens by itself when the slide goes on screen.
    pub cue: Cue,
    /// Lines that things snap to in the designer. They never show on an
    /// output.
    pub guides: Vec<Guide>,
    /// The chords over a song's words, for the band. The audience never
    /// sees them.
    pub chords: Vec<SlideChord>,
}

/// A line across or down a slide, for lining things up in the designer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Guide {
    /// Whether it goes down the slide rather than across.
    pub upright: bool,
    /// Its place, as a share of the slide's width or height.
    pub at: f32,
    /// Whether it came with the slide's template.
    pub design: bool,
}

impl Slide {
    /// A slide with one full-size text box and no stage notes.
    pub fn text(id: u64, text: impl Into<String>) -> Self {
        Slide {
            id: SlideId(id),
            elements: vec![Element::text(text, Rect::FULL)],
            stage_notes: String::new(),
            background: None,
            fill: None,
            template: None,
            cue: Cue::default(),
            guides: Vec::new(),
            chords: Vec::new(),
        }
    }

    /// Returns the slide with a video behind its elements.
    pub fn with_background(mut self, media: MediaRef) -> Self {
        self.background = Some(media);
        self
    }

    /// Returns the slide with the given stage notes.
    pub fn with_stage_notes(mut self, notes: impl Into<String>) -> Self {
        self.stage_notes = notes.into();
        self
    }
}

/// What a row of the run of show is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ItemKind {
    /// Something with slides: a song or a presentation.
    #[default]
    Slides,
    /// A heading over the rows below it, such as "Worship".
    Header,
    /// A cue: runs the action with this id.
    Action(u32),
    /// Plays the playlist with this id.
    Playlist(u32),
}

/// What happens when Next gets to an action or a playlist in the run of
/// show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Reach {
    /// It runs, and the following Next goes on from there.
    #[default]
    Run,
    /// It runs, and what comes after it follows at once.
    RunOn,
    /// Nothing: Next passes it, and it only runs by hand.
    Skip,
}

/// An entry in a presentation's running order.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// The item's id, unique within its presentation.
    pub id: ItemId,
    /// Name shown in the operator's running order.
    pub name: String,
    /// The slides this item shows, in order. May be empty. For a song they
    /// are made from the song; change the song, then call [`Item::rebuild`].
    pub slides: Vec<Slide>,
    /// The song this item's slides are made from, if it is a song.
    pub song: Option<Song>,
    /// The library presentation this item was made from or saved as, if
    /// any. Its words and name are kept in step with the library.
    pub library_id: Option<String>,
    /// The operator's words for finding it again, such as "Christmas" or
    /// "Announcement".
    pub tags: Vec<String>,
    /// What the row is. Only `Slides` rows have slides.
    pub kind: ItemKind,
    /// How long its slides take to fade in, in milliseconds (0: a cut);
    /// `None` is each output's own.
    pub fade_ms: Option<u32>,
    /// What Next does here, for an action or a playlist.
    pub reach: Reach,
    /// When its slides come on along with a recording, if that was
    /// recorded.
    pub timing: Option<Timing>,
    /// What it is in the plan the run of show was made from, if it was.
    pub planned: Option<Planned>,
}

impl Item {
    /// Creates an item from its slides.
    pub fn new(id: u64, name: impl Into<String>, slides: Vec<Slide>) -> Self {
        Item {
            id: ItemId(id),
            name: name.into(),
            slides,
            song: None,
            library_id: None,
            tags: Vec::new(),
            kind: ItemKind::Slides,
            fade_ms: None,
            reach: Reach::default(),
            timing: None,
            planned: None,
        }
    }

    /// Creates a row without slides: a heading, an action or a playlist.
    pub fn row(id: u64, name: impl Into<String>, kind: ItemKind) -> Self {
        Item {
            kind,
            ..Item::new(id, name, Vec::new())
        }
    }

    /// Creates a song item, its slides made from `song`.
    pub fn song(id: u64, name: impl Into<String>, song: Song) -> Self {
        Item {
            id: ItemId(id),
            name: name.into(),
            slides: song.slides(),
            song: Some(song),
            library_id: None,
            tags: Vec::new(),
            kind: ItemKind::Slides,
            fade_ms: None,
            reach: Reach::default(),
            timing: None,
            planned: None,
        }
    }

    /// Makes a song item's slides again from its song. Does nothing for
    /// other items.
    pub fn rebuild(&mut self) {
        if let Some(song) = &self.song {
            self.slides = song.slides();
        }
    }

    /// What kind of row this is, for the operator: "Song",
    /// "Presentation", "Video", "Heading", "Action" or "Playlist".
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            ItemKind::Header => "Heading",
            ItemKind::Action(_) => "Action",
            ItemKind::Playlist(_) => "Playlist",
            ItemKind::Slides if self.song.is_some() => "Song",
            ItemKind::Slides if self.is_video() => "Video",
            ItemKind::Slides => "Presentation",
        }
    }

    /// Whether this is one video and nothing else.
    pub fn is_video(&self) -> bool {
        matches!(&self.slides[..], [slide]
            if slide.elements.is_empty()
                && slide.background.as_ref().is_some_and(|b| !b.looping))
    }

    /// The first line of each slide's words; empty where there are none.
    pub fn first_lines(&self) -> Vec<String> {
        let first = |slide: &Slide| {
            let words = slide.elements[main_text(slide)?].words()?;
            let mut lines = words.lines().map(str::trim);
            lines.find(|l| !l.is_empty()).map(str::to_string)
        };
        self.slides
            .iter()
            .map(|s| first(s).unwrap_or_default())
            .collect()
    }

    /// The words of a text item's slides for the words editor: each slide's
    /// first text box, with a blank line between slides. Other boxes,
    /// pictures and shapes are changed on the slide itself.
    pub fn slides_text(&self) -> String {
        self.slides
            .iter()
            .map(|slide| {
                main_text(slide)
                    .and_then(|i| slide.elements[i].words())
                    .map(|t| t.trim_end().trim_start_matches([' ', '\n']).to_string())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Makes a text item's slides from the words editor: a blank line
    /// starts the next slide. Each slide keeps the background and stage
    /// notes of the slide that was in its place. Does nothing for songs.
    pub fn set_slides_text(&mut self, text: &str) {
        if self.song.is_some() {
            return;
        }
        let text = text.replace("\r\n", "\n");
        let mut texts: Vec<String> = Vec::new();
        let mut current: Vec<&str> = Vec::new();
        for line in text.lines() {
            if line.trim().is_empty() {
                if !current.is_empty() {
                    texts.push(current.join("\n"));
                    current.clear();
                }
            } else {
                // Tabs at the start are the line's level in a list.
                current.push(line.trim_end().trim_start_matches(' '));
            }
        }
        if !current.is_empty() {
            texts.push(current.join("\n"));
        }
        if texts.is_empty() {
            texts.push(String::new());
        }
        let old = std::mem::take(&mut self.slides);
        self.slides = texts
            .into_iter()
            .enumerate()
            .map(|(i, text)| match old.get(i) {
                // The slide keeps its design; only its first text box's
                // words change.
                Some(before) => {
                    let mut slide = before.clone();
                    slide.id = SlideId(i as u64 + 1);
                    match main_text(&slide) {
                        Some(i) => {
                            if let Some(words) = slide.elements[i].text_box_mut() {
                                words.set_text(&text);
                            }
                        }
                        None => slide.elements.push(Element::text(text, Rect::FULL)),
                    }
                    slide
                }
                None => Slide::text(i as u64 + 1, text),
            })
            .collect();
    }

    /// A short label for slide `index`: the song part's name, or the slide
    /// number for other items.
    pub fn slide_label(&self, index: usize) -> String {
        if let Some(song) = &self.song
            && song.layout().len() == index
            && song.credits_slide() == Some(index)
        {
            return "Credits".into();
        }
        if let Some(song) = &self.song
            && let Some(at) = song.layout().get(index)
            && let Some(part) = song.parts.get(at.part)
        {
            return part.name.clone();
        }
        format!("Slide {}", index + 1)
    }
}

/// A running order of items.
#[derive(Debug, Clone, PartialEq)]
pub struct Presentation {
    /// The presentation's id.
    pub id: PresentationId,
    /// Name shown to the operator.
    pub name: String,
    /// Items in running order.
    pub items: Vec<Item>,
    /// The day it is for, as "2026-12-27".
    pub date: Option<String>,
    /// The operator's words for finding it again.
    pub tags: Vec<String>,
    /// The plan it was made from, such as one in Planning Center.
    pub plan: Option<PlanLink>,
}

impl Presentation {
    /// Creates a presentation from its items.
    pub fn new(id: u64, name: impl Into<String>, items: Vec<Item>) -> Self {
        Presentation {
            id: PresentationId(id),
            name: name.into(),
            items,
            date: None,
            tags: Vec::new(),
            plan: None,
        }
    }

    /// The slide at an item and slide index, if both exist.
    pub fn slide(&self, item: usize, slide: usize) -> Option<&Slide> {
        self.items.get(item)?.slides.get(slide)
    }

    /// Whether the presentation has at least one slide in any item.
    pub fn has_slides(&self) -> bool {
        self.items.iter().any(|item| !item.slides.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_box_reaches_as_far_as_its_corners() {
        let b = Rect {
            x: 0.4,
            y: 0.4,
            width: 0.2,
            height: 0.2,
        };
        // On its side, a box twice as wide as high is twice as high as wide.
        let r = b.turned(90.0, 2.0);
        assert!((r.width - 0.1).abs() < 1e-6 && (r.height - 0.4).abs() < 1e-6);
        assert!((r.x - 0.45).abs() < 1e-6 && (r.y - 0.3).abs() < 1e-6);
        assert_eq!(b.turned(0.0, 2.0), b);
    }

    #[test]
    fn an_entrance_waits_then_moves_and_ends_in_place() {
        let e = Entrance {
            kind: EntranceKind::Rise,
            ms: 400,
            delay_ms: 200,
        };
        assert_eq!(e.progress(199), 0.0);
        assert!(e.progress(300) > 0.0 && e.progress(300) < e.progress(500));
        assert_eq!(e.progress(600), 1.0);
        assert_eq!(e.end(), 600);
    }

    #[test]
    fn the_words_editor_keeps_a_slide_design() {
        use crate::design::{Color, Shape, ShapeKind};
        let band = Element::new(
            ElementKind::Shape(Shape::filled(ShapeKind::Rectangle, Color::WHITE)),
            Rect::FULL,
        );
        let mut slide = Slide::text(1, "Old words");
        slide.elements.insert(0, band.clone());
        slide.elements[1].text_box_mut().unwrap().style.size = 0.2;
        let mut item = Item::new(1, "Designed", vec![slide]);
        assert_eq!(item.slides_text(), "Old words");
        item.set_slides_text("New words\n\nAnother slide");
        assert_eq!(item.slides[0].elements[0], band);
        let words = &item.slides[0].elements[1];
        assert_eq!(words.words().as_deref(), Some("New words"));
        assert_eq!(
            item.slides[0].elements[1]
                .clone()
                .text_box_mut()
                .unwrap()
                .style
                .size,
            0.2
        );
        assert_eq!(item.slides[1].elements.len(), 1);
    }

    #[test]
    fn text_slides_from_the_words_editor() {
        let mut item = Item::new(
            1,
            "Welcome",
            vec![
                Slide::text(1, "Hello").with_background(MediaRef::looping("a.mp4")),
                Slide::text(2, "Two"),
            ],
        );
        assert_eq!(item.slides_text(), "Hello\n\nTwo");
        item.set_slides_text("Hi\nthere\n\n\n\nNext\n\nLast\n");
        let texts: Vec<String> = item
            .slides
            .iter()
            .map(|s| s.elements[0].words().unwrap())
            .collect();
        assert_eq!(texts, ["Hi\nthere", "Next", "Last"]);
        assert_eq!(item.slides[0].background, Some(MediaRef::looping("a.mp4")));
        assert_eq!(item.slides[2].id, SlideId(3));
        item.set_slides_text("  ");
        assert_eq!(item.slides.len(), 1);
    }
}
