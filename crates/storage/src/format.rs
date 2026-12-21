//! The file format, version 1. Field names here are the file's field names;
//! changing one needs a migration (see `migrate.rs`).

use lucerna_core::{
    Element, Item, ItemId, MediaRef, Presentation, PresentationId, Rect, Slide, SlideId,
};
use serde::{Deserialize, Serialize};

use crate::migrate::CURRENT_VERSION;

/// A whole `.lucerna` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresentationFile {
    /// Format version; see [`CURRENT_VERSION`].
    pub schema_version: u64,
    /// The presentation itself.
    pub presentation: PresentationData,
}

/// A presentation as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresentationData {
    /// Presentation id.
    pub id: u64,
    /// Name shown to the operator.
    pub name: String,
    /// Items in running order.
    #[serde(default)]
    pub items: Vec<ItemData>,
}

/// An item as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemData {
    /// Item id, unique within the presentation.
    pub id: u64,
    /// Name in the running order.
    pub name: String,
    /// Slides in order.
    #[serde(default)]
    pub slides: Vec<SlideData>,
}

/// A slide as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlideData {
    /// Slide id, unique within the item.
    pub id: u64,
    /// What the audience sees.
    #[serde(default)]
    pub elements: Vec<ElementData>,
    /// Stage-only notes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stage_notes: String,
    /// Video or web page behind the elements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<MediaData>,
}

/// A slide element as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ElementData {
    /// A text box.
    Text {
        /// The text, `\n` for line breaks.
        text: String,
        /// Position on the slide, 0 to 1.
        bounds: RectData,
    },
}

/// A rectangle in slide coordinates, 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RectData {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

/// A media reference as stored. `path` is relative to the file's folder when
/// the media sits beside it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaData {
    /// File path, or a web address.
    pub path: String,
    /// Start again when it ends.
    #[serde(default)]
    pub looping: bool,
    /// The item's own sound level in dB (0: as it is).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub trim_db: i32,
}

fn is_zero(value: &i32) -> bool {
    *value == 0
}

impl PresentationFile {
    /// Builds the file contents; `media_path` turns each media path into its
    /// stored form.
    pub fn from_core(presentation: &Presentation, media_path: impl Fn(&str) -> String) -> Self {
        PresentationFile {
            schema_version: CURRENT_VERSION,
            presentation: PresentationData {
                id: presentation.id.0,
                name: presentation.name.clone(),
                items: presentation
                    .items
                    .iter()
                    .map(|item| ItemData {
                        id: item.id.0,
                        name: item.name.clone(),
                        slides: item
                            .slides
                            .iter()
                            .map(|slide| SlideData {
                                id: slide.id.0,
                                elements: slide.elements.iter().map(ElementData::from).collect(),
                                stage_notes: slide.stage_notes.clone(),
                                background: slide.background.as_ref().map(|media| MediaData {
                                    path: media_path(&media.path),
                                    looping: media.looping,
                                    trim_db: media.trim_db,
                                }),
                            })
                            .collect(),
                    })
                    .collect(),
            },
        }
    }

    /// Turns the file contents into a presentation; `media_path` turns each
    /// stored media path back into a usable one.
    pub fn into_core(self, media_path: impl Fn(&str) -> String) -> Presentation {
        let data = self.presentation;
        Presentation {
            id: PresentationId(data.id),
            name: data.name,
            items: data
                .items
                .into_iter()
                .map(|item| Item {
                    id: ItemId(item.id),
                    name: item.name,
                    slides: item
                        .slides
                        .into_iter()
                        .map(|slide| Slide {
                            id: SlideId(slide.id),
                            elements: slide.elements.into_iter().map(Element::from).collect(),
                            stage_notes: slide.stage_notes,
                            background: slide.background.map(|media| {
                                MediaRef {
                                    path: media_path(&media.path),
                                    looping: media.looping,
                                    trim_db: 0,
                                }
                                .with_trim(media.trim_db)
                            }),
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

impl From<&Element> for ElementData {
    fn from(element: &Element) -> Self {
        match element {
            Element::Text { text, bounds } => ElementData::Text {
                text: text.clone(),
                bounds: RectData {
                    x: bounds.x,
                    y: bounds.y,
                    width: bounds.width,
                    height: bounds.height,
                },
            },
        }
    }
}

impl From<ElementData> for Element {
    fn from(element: ElementData) -> Self {
        match element {
            ElementData::Text { text, bounds } => Element::Text {
                text,
                bounds: Rect {
                    x: bounds.x,
                    y: bounds.y,
                    width: bounds.width,
                    height: bounds.height,
                },
            },
        }
    }
}
