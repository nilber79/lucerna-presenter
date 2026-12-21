//! Presentations, items and slides.
//!
//! A presentation is an ordered list of items. Each item produces the slides
//! that the engine steps through. For now the only item kind is plain text
//! slides; songs, scripture, images and video will be added as content kinds
//! that produce slides, so the engine never needs to know about them.

use std::fmt;

use crate::song::Song;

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
}

/// Something drawn on a slide for the audience.
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    /// A block of text.
    Text {
        /// The text, with `\n` for line breaks.
        text: String,
        /// Where the text box sits on the slide.
        bounds: Rect,
    },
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
}

impl MediaRef {
    /// The quietest trim: −24 dB.
    pub const TRIM_MIN_DB: i32 = -24;
    /// The loudest trim: +12 dB.
    pub const TRIM_MAX_DB: i32 = 12;

    /// A video that loops, as backgrounds usually do.
    pub fn looping(path: impl Into<String>) -> Self {
        MediaRef {
            path: path.into(),
            looping: true,
            trim_db: 0,
        }
    }

    /// Whether `other` plays the same thing the same way, whatever its
    /// trim: a trim change doesn't need the media opened again.
    pub fn same_source(&self, other: &MediaRef) -> bool {
        self.path == other.path && self.looping == other.looping
    }

    /// Returns the reference with its trim set, kept within
    /// [`MediaRef::TRIM_MIN_DB`]..=[`MediaRef::TRIM_MAX_DB`].
    pub fn with_trim(mut self, trim_db: i32) -> Self {
        self.trim_db = trim_db.clamp(Self::TRIM_MIN_DB, Self::TRIM_MAX_DB);
        self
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
}

impl Slide {
    /// A slide with one full-size text box and no stage notes.
    pub fn text(id: u64, text: impl Into<String>) -> Self {
        Slide {
            id: SlideId(id),
            elements: vec![Element::Text {
                text: text.into(),
                bounds: Rect::FULL,
            }],
            stage_notes: String::new(),
            background: None,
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
        }
    }

    /// Makes a song item's slides again from its song. Does nothing for
    /// other items.
    pub fn rebuild(&mut self) {
        if let Some(song) = &self.song {
            self.slides = song.slides();
        }
    }

    /// What kind of presentation this is, for the operator: "Song" or
    /// "Presentation".
    pub fn kind(&self) -> &'static str {
        if self.song.is_some() {
            "Song"
        } else {
            "Presentation"
        }
    }

    /// The words of a text item's slides for the words editor: each slide's
    /// text, with a blank line between slides. Elements other than text are
    /// left out.
    pub fn slides_text(&self) -> String {
        self.slides
            .iter()
            .map(|slide| {
                slide
                    .elements
                    .iter()
                    .map(|Element::Text { text, .. }| text.trim().to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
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
                current.push(line.trim());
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
            .map(|(i, text)| {
                let mut slide = Slide::text(i as u64 + 1, text);
                if let Some(before) = old.get(i) {
                    slide.background = before.background.clone();
                    slide.stage_notes = before.stage_notes.clone();
                }
                slide
            })
            .collect();
    }

    /// A short label for slide `index`: the song part's name, or the slide
    /// number for other items.
    pub fn slide_label(&self, index: usize) -> String {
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
}

impl Presentation {
    /// Creates a presentation from its items.
    pub fn new(id: u64, name: impl Into<String>, items: Vec<Item>) -> Self {
        Presentation {
            id: PresentationId(id),
            name: name.into(),
            items,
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
            .map(|s| match &s.elements[0] {
                Element::Text { text, .. } => text.clone(),
            })
            .collect();
        assert_eq!(texts, ["Hi\nthere", "Next", "Last"]);
        assert_eq!(item.slides[0].background, Some(MediaRef::looping("a.mp4")));
        assert_eq!(item.slides[2].id, SlideId(3));
        item.set_slides_text("  ");
        assert_eq!(item.slides.len(), 1);
    }
}
