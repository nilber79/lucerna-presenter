//! Slide elements and fills as stored. Colors are `#rrggbb` (or
//! `#rrggbbaa`) strings; sizes are shares of the slide's height, as in core.

use lucerna_core::{
    BoxContent, CellLook, CellRange, ClockFormat, Color, Condition, DataBox, DataLook, Edge,
    Element, ElementKind, Entrance, EntranceKind, Fill, HAlign, ListKind, Picture, PictureFit,
    Rect, Run, RunFormat, Scroll, Shape, ShapeKind, Slot, TableDesign, TableLook, Test, TextBox,
    TextPick, TextStyle, VAlign, particles::Effect,
};
use serde::{Deserialize, Serialize};

/// A slide element as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ElementData {
    /// What it is, with a `type` field: `text`, `picture` or `shape`.
    #[serde(flatten)]
    pub kind: KindData,
    /// Position on the slide, 0 to 1.
    pub bounds: RectData,
    /// How far it is turned about its middle, clockwise in degrees.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turn: f32,
    /// Can't be moved on the canvas.
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    /// Not drawn.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// Elements with the same group move together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
    /// `"design"` for a template's design, else the name of the
    /// placeholder it is; missing for the slide's own elements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<SlotData>,
    /// On a stage layout: what the box shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SourceData>,
    /// How it comes in when the slide is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entrance: Option<EntranceData>,
    /// What the operator calls it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// When it shows, if not always.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_when: Option<ConditionData>,
}

/// When an element shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConditionData {
    /// The words it goes by; missing for the element's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<SourceData>,
    /// "filled", "empty", "is" or "is_not".
    pub test: String,
    /// What the words are or are not.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
}

impl ConditionData {
    fn from_core(c: &Condition) -> Self {
        let (test, value) = match &c.test {
            Test::Filled => ("filled", ""),
            Test::Empty => ("empty", ""),
            Test::Is(to) => ("is", to.as_str()),
            Test::IsNot(to) => ("is_not", to.as_str()),
        };
        ConditionData {
            of: c.of.as_ref().map(SourceData::from_core),
            test: test.into(),
            value: value.into(),
        }
    }

    /// `None`, which is always shown, for one a newer version added.
    fn into_core(self) -> Option<Condition> {
        Some(Condition {
            of: match self.of {
                Some(of) => Some(of.into_core()?),
                None => None,
            },
            test: match self.test.as_str() {
                "filled" => Test::Filled,
                "empty" => Test::Empty,
                "is" => Test::Is(self.value),
                "is_not" => Test::IsNot(self.value),
                _ => return None,
            },
        })
    }
}

/// How an element comes in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntranceData {
    /// Its kind: "fade", "rise", "drop", "from_left", "from_right" or
    /// "wipe".
    pub kind: String,
    /// How long it takes, in milliseconds.
    pub ms: u32,
    /// How long it waits first.
    #[serde(default)]
    pub delay_ms: u32,
}

const ENTRANCES: [(&str, EntranceKind); 6] = [
    ("fade", EntranceKind::Fade),
    ("rise", EntranceKind::Rise),
    ("drop", EntranceKind::Drop),
    ("from_left", EntranceKind::FromLeft),
    ("from_right", EntranceKind::FromRight),
    ("wipe", EntranceKind::Wipe),
];

impl EntranceData {
    fn from_core(e: Entrance) -> Self {
        let (kind, _) = ENTRANCES
            .iter()
            .find(|(_, k)| *k == e.kind)
            .expect("every kind has a name");
        Self {
            kind: (*kind).into(),
            ms: e.ms,
            delay_ms: e.delay_ms,
        }
    }

    /// `None` for a kind this version doesn't know.
    fn into_core(self) -> Option<Entrance> {
        let (_, kind) = ENTRANCES.iter().find(|(name, _)| *name == self.kind)?;
        Some(Entrance {
            kind: *kind,
            ms: self.ms.clamp(1, 60_000),
            delay_ms: self.delay_ms.min(600_000),
        })
    }
}

/// What a box of a stage layout shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceData {
    /// Its kind, such as "next_text".
    pub kind: String,
    /// The text box, timer or output it names, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub which: Option<u32>,
    /// The text box, variable or clock format it names, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl SourceData {
    fn from_core(content: &BoxContent) -> Self {
        let nth = |pick: &Option<TextPick>| match pick {
            Some(TextPick::Nth(n)) => Some(*n as u32),
            _ => None,
        };
        let name = match content {
            BoxContent::CurrentText {
                text_box: Some(TextPick::Named(name)),
            }
            | BoxContent::NextText {
                text_box: Some(TextPick::Named(name)),
            }
            | BoxContent::Variable(name) => Some(name.clone()),
            BoxContent::Clock(format) if *format != ClockFormat::default() => {
                Some(format.key().to_string())
            }
            _ => None,
        };
        let (kind, which) = match content {
            BoxContent::Slide => ("slide", None),
            BoxContent::CurrentSlide => ("current_slide", None),
            BoxContent::NextSlide => ("next_slide", None),
            BoxContent::CurrentText { text_box } => ("current_text", nth(text_box)),
            BoxContent::NextText { text_box } => ("next_text", nth(text_box)),
            BoxContent::CurrentChords => ("current_chords", None),
            BoxContent::NextChords => ("next_chords", None),
            BoxContent::Notes => ("notes", None),
            BoxContent::Clock(_) => ("clock", None),
            BoxContent::ItemName => ("item_name", None),
            BoxContent::AudienceStatus => ("audience_status", None),
            BoxContent::Timers => ("timers", None),
            BoxContent::ScreenTimers => ("screen_timers", None),
            BoxContent::Timer(id) => ("timer", Some(*id)),
            BoxContent::Message => ("message", None),
            BoxContent::OutputCopy(id) => ("output", Some(*id)),
            BoxContent::Variable(_) => ("variable", None),
        };
        SourceData {
            kind: kind.into(),
            which,
            name,
        }
    }

    /// `None` for a kind a newer version added.
    fn into_core(self) -> Option<BoxContent> {
        let text_box = match &self.name {
            Some(name) => Some(TextPick::Named(name.clone())),
            None => self.which.map(|n| TextPick::Nth(n as usize)),
        };
        Some(match self.kind.as_str() {
            "slide" => BoxContent::Slide,
            "current_slide" => BoxContent::CurrentSlide,
            "next_slide" => BoxContent::NextSlide,
            "current_text" => BoxContent::CurrentText { text_box },
            "next_text" => BoxContent::NextText { text_box },
            "current_chords" => BoxContent::CurrentChords,
            "next_chords" => BoxContent::NextChords,
            "notes" => BoxContent::Notes,
            "clock" => BoxContent::Clock(ClockFormat::from_key(self.name.as_deref().unwrap_or(""))),
            "item_name" => BoxContent::ItemName,
            "audience_status" => BoxContent::AudienceStatus,
            "timers" => BoxContent::Timers,
            "screen_timers" => BoxContent::ScreenTimers,
            "timer" => BoxContent::Timer(self.which?),
            "message" => BoxContent::Message,
            "variable" => BoxContent::Variable(self.name?),
            "output" => BoxContent::OutputCopy(self.which?),
            _ => return None,
        })
    }
}

/// What an element is to a template.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotData {
    /// Part of the design.
    Design,
    /// A placeholder with this name.
    Placeholder(String),
}

/// The kinds of element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum KindData {
    /// A text box. Version 1 files have only `text`.
    Text {
        /// All the words, `\n` for line breaks.
        text: String,
        /// The words in formatted pieces, when parts differ from the box.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        runs: Option<Vec<RunData>>,
        /// The look of the box.
        #[serde(default)]
        style: Box<TextStyleData>,
    },
    /// A picture.
    Picture {
        /// The file, relative to the presentation when beside it.
        path: String,
        /// `fill`, `fit` or `stretch`.
        #[serde(default)]
        fit: FitData,
        /// The part of the picture used.
        #[serde(default = "full", skip_serializing_if = "is_full")]
        crop: RectData,
        /// 0 to 1.
        #[serde(default = "one")]
        opacity: f32,
        /// Corner rounding.
        #[serde(default)]
        corner_radius: f32,
    },
    /// Snow, confetti and the like.
    Effect {
        /// Which: `snow`, `rain` and so on. An unknown one is snow.
        effect: serde_json::Value,
        /// How many, 0 to 1.
        amount: f32,
        /// 1 is the usual size.
        #[serde(default = "one")]
        size: f32,
        /// 1 is the usual speed.
        #[serde(default = "one")]
        speed: f32,
        /// 0 to 1.
        #[serde(default = "one")]
        opacity: f32,
        /// Their color, if not the usual one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
    },
    /// A shape.
    Shape {
        /// `rectangle`, `rounded_rectangle`, `ellipse` or `line`.
        shape: ShapeData,
        /// Inside color.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<String>,
        /// Edge color.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        border: Option<String>,
        /// Edge thickness.
        #[serde(default)]
        border_width: f32,
        /// Corner rounding.
        #[serde(default)]
        corner_radius: f32,
        /// 0 to 1.
        #[serde(default = "one")]
        opacity: f32,
    },
    /// A table or chart.
    Data {
        /// `table`, `columns`, `bars`, `line` or `pie`.
        look: String,
        /// The cells, row by row.
        rows: Vec<Vec<String>>,
        /// The file or web address they come from.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        file: String,
        /// The first row names the columns.
        heading: bool,
        /// Charts say the numbers too.
        numbers: bool,
        /// The look of the words.
        style: Box<TextStyleData>,
        /// The color of the heading and the first numbers.
        color: String,
        /// How it looks as a table, when that isn't the usual look.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        table: Option<Box<TableData>>,
    },
}

/// The names of the looks of tables and charts.
const LOOKS: [(DataLook, &str); 5] = [
    (DataLook::Table, "table"),
    (DataLook::Columns, "columns"),
    (DataLook::Bars, "bars"),
    (DataLook::Line, "line"),
    (DataLook::Pie, "pie"),
];

/// The names of the designs of tables.
const DESIGNS: [(TableDesign, &str); 6] = [
    (TableDesign::Shaded, "shaded"),
    (TableDesign::Tinted, "tinted"),
    (TableDesign::Grid, "grid"),
    (TableDesign::Lines, "lines"),
    (TableDesign::Light, "light"),
    (TableDesign::Plain, "plain"),
];

/// How a table looks, as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableData {
    /// `shaded`, `tinted`, `grid`, `lines`, `light` or `plain`.
    pub design: String,
    /// Every other row differs.
    #[serde(default = "yes")]
    pub banded: bool,
    /// The first column stands out.
    #[serde(default)]
    pub first_column: bool,
    /// The last row stands out.
    #[serde(default)]
    pub last_row: bool,
    /// The columns' shares of the width.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub widths: Vec<f32>,
    /// The rows' shares of the height.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heights: Vec<f32>,
    /// Cells with a look of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<CellData>,
    /// Merged cells: first row, first column, last row, last column.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<[usize; 4]>,
}

/// A cell's own look, as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CellData {
    /// Its row, from 0.
    pub row: usize,
    /// Its column, from 0.
    pub column: usize,
    /// What is behind it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// How its words differ; its `text` is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<RunData>,
    /// `left`, `center` or `right`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    /// `top`, `middle` or `bottom`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valign: Option<String>,
    /// The lines around it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<EdgeData>,
    /// Its words in pieces with formats of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<RunData>,
}

/// A line along one side of a cell, as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdgeData {
    /// `top`, `right`, `bottom` or `left`.
    pub side: String,
    /// Its color.
    pub color: String,
    /// How thick it is; 0 for no line.
    pub width: f32,
}

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];
const ACROSS: [(HAlign, &str); 3] = [
    (HAlign::Left, "left"),
    (HAlign::Center, "center"),
    (HAlign::Right, "right"),
];
const UP_DOWN: [(VAlign, &str); 3] = [
    (VAlign::Top, "top"),
    (VAlign::Middle, "middle"),
    (VAlign::Bottom, "bottom"),
];

/// The name `all` has for `value`.
fn name_of<T: PartialEq>(all: &[(T, &str)], value: &T) -> String {
    let found = all.iter().find(|(v, _)| v == value);
    found.map(|(_, name)| name.to_string()).unwrap_or_default()
}

/// What `all` calls `name`.
fn named<T: Copy>(all: &[(T, &str)], name: &str) -> Option<T> {
    all.iter().find(|(_, n)| *n == name).map(|(v, _)| *v)
}

impl TableData {
    fn from_core(t: &TableLook) -> Self {
        let cells = t.cells.iter().map(|((row, column), c)| CellData {
            row: *row,
            column: *column,
            fill: c.fill.map(Color::to_hex),
            words: (c.words != RunFormat::default()).then(|| {
                RunData::from_core(&Run {
                    text: String::new(),
                    format: c.words.clone(),
                })
            }),
            align: c.align.map(|a| name_of(&ACROSS, &a)),
            valign: c.valign.map(|a| name_of(&UP_DOWN, &a)),
            edges: SIDES
                .iter()
                .zip(c.edges)
                .filter_map(|(side, edge)| {
                    let edge = edge?;
                    Some(EdgeData {
                        side: side.to_string(),
                        color: edge.color.to_hex(),
                        width: edge.width,
                    })
                })
                .collect(),
            runs: c.runs.iter().map(RunData::from_core).collect(),
        });
        let merged = t.merged.iter();
        TableData {
            design: name_of(&DESIGNS, &t.design),
            banded: t.banded,
            first_column: t.first_column,
            last_row: t.last_row,
            widths: t.widths.clone(),
            heights: t.heights.clone(),
            cells: cells.collect(),
            merged: merged
                .map(|m| [m.rows.0, m.columns.0, m.rows.1, m.columns.1])
                .collect(),
        }
    }

    fn into_core(self) -> TableLook {
        let cells = self.cells.into_iter().map(|c| {
            let mut edges = [None; 4];
            for edge in c.edges {
                if let Some(at) = SIDES.iter().position(|s| *s == edge.side) {
                    edges[at] = Color::from_hex(&edge.color).map(|color| Edge {
                        color,
                        width: edge.width.clamp(0.0, 0.1),
                    });
                }
            }
            let look = CellLook {
                fill: c.fill.as_deref().and_then(Color::from_hex),
                words: c.words.map(|w| w.into_core().format).unwrap_or_default(),
                align: c.align.and_then(|a| named(&ACROSS, &a)),
                valign: c.valign.and_then(|a| named(&UP_DOWN, &a)),
                edges,
                runs: c.runs.into_iter().map(RunData::into_core).collect(),
            };
            ((c.row, c.column), look)
        });
        TableLook {
            design: named(&DESIGNS, &self.design).unwrap_or_default(),
            banded: self.banded,
            first_column: self.first_column,
            last_row: self.last_row,
            widths: self.widths,
            heights: self.heights,
            cells: cells.collect(),
            merged: self
                .merged
                .into_iter()
                .map(|[a, b, c, d]| CellRange::between((a, b), (c, d)))
                .collect(),
        }
    }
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

/// Formatted words as stored. Only the fields that differ from the box
/// are written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunData {
    /// The words.
    pub text: String,
    /// Font family.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    /// Color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Heavy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    /// Slanted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    /// Underlined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
}

impl RunData {
    /// Words as stored.
    pub fn from_core(run: &Run) -> Self {
        RunData {
            text: run.text.clone(),
            font: run.format.font.clone(),
            size: run.format.size,
            color: run.format.color.map(Color::to_hex),
            bold: run.format.bold,
            italic: run.format.italic,
            underline: run.format.underline,
        }
    }

    /// Words the app uses.
    pub fn into_core(self) -> Run {
        Run {
            text: self.text,
            format: RunFormat {
                font: self.font,
                size: self.size,
                color: self.color.as_deref().and_then(Color::from_hex),
                bold: self.bold,
                italic: self.italic,
                underline: self.underline,
            },
        }
    }
}

/// A text box's look as stored; missing fields take the defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyleData {
    /// Font family; missing for the app's font.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Size.
    pub size: f32,
    /// Color.
    pub color: String,
    /// Heavy.
    pub bold: bool,
    /// Slanted.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// `left`, `center` or `right`.
    pub align: String,
    /// `top`, `middle` or `bottom`.
    pub valign: String,
    /// Line height as a multiple of the size.
    pub line_spacing: f32,
    /// `none`, `bullets` or `numbers`.
    pub list: String,
    /// Where tabs go, as shares of the box's width.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<f32>,
    /// Shadow under the words.
    pub shadow: bool,
    /// Its color; without one it is dark.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow_color: Option<String>,
    /// How far it lies from them, as a share of the words' size.
    pub shadow_distance: f32,
    /// Smaller words when they don't fit.
    pub shrink_to_fit: bool,
    /// How the words move on their own: "left" or "up"; empty is not.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub scroll: String,
    /// How fast, in slide heights a second.
    #[serde(skip_serializing_if = "is_zero")]
    pub scroll_speed: f32,
    /// Color of the line around every letter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<String>,
    /// Its thickness, as a share of the words' size.
    pub outline_width: f32,
    /// Color behind the words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// Color of the line around the box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border: Option<String>,
    /// Its thickness.
    pub border_width: f32,
    /// Corner rounding.
    pub corner_radius: f32,
    /// Room between the box's edges and its words.
    pub padding: f32,
}

impl Default for TextStyleData {
    fn default() -> Self {
        TextStyleData::from(&TextStyle::default())
    }
}

/// How a picture fills its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitData {
    /// Covers the box.
    #[default]
    Fill,
    /// Whole picture shown.
    Fit,
    /// Stretched.
    Stretch,
}

/// A shape's outline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeData {
    /// Rectangle.
    Rectangle,
    /// Rectangle with rounded corners.
    RoundedRectangle,
    /// Ellipse.
    Ellipse,
    /// Line.
    Line,
}

/// A slide's fill as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FillData {
    /// One color.
    Color {
        /// The color.
        color: String,
    },
    /// A blend of two colors.
    Gradient {
        /// First color.
        from: String,
        /// Last color.
        to: String,
        /// Direction in degrees.
        angle: f32,
    },
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn yes() -> bool {
    true
}

fn one() -> f32 {
    1.0
}

fn full() -> RectData {
    RectData::from(Rect::FULL)
}

fn is_full(rect: &RectData) -> bool {
    *rect == full()
}

fn color(text: &str) -> Color {
    Color::from_hex(text).unwrap_or(Color::WHITE)
}

impl From<Rect> for RectData {
    fn from(r: Rect) -> Self {
        RectData {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
        }
    }
}

impl From<RectData> for Rect {
    fn from(r: RectData) -> Self {
        Rect {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
        }
    }
}

impl From<&TextStyle> for TextStyleData {
    fn from(s: &TextStyle) -> Self {
        TextStyleData {
            font: s.font.clone(),
            size: s.size,
            color: s.color.to_hex(),
            bold: s.bold,
            italic: s.italic,
            underline: s.underline,
            align: match s.align {
                HAlign::Left => "left",
                HAlign::Center => "center",
                HAlign::Right => "right",
            }
            .into(),
            valign: match s.valign {
                VAlign::Top => "top",
                VAlign::Middle => "middle",
                VAlign::Bottom => "bottom",
            }
            .into(),
            line_spacing: s.line_spacing,
            list: match s.list {
                ListKind::None => "none",
                ListKind::Bullets => "bullets",
                ListKind::Numbers => "numbers",
            }
            .into(),
            tabs: s.tabs.clone(),
            shadow: s.shadow.is_some(),
            shadow_color: s
                .shadow
                .filter(|c| *c != lucerna_core::SHADOW)
                .map(Color::to_hex),
            shadow_distance: s.shadow_distance,
            shrink_to_fit: s.shrink_to_fit,
            scroll: match s.scroll {
                None => "",
                Some(s) if s.up => "up",
                Some(_) => "left",
            }
            .into(),
            scroll_speed: s.scroll.map_or(0.0, |s| s.speed),
            outline: s.outline.map(Color::to_hex),
            outline_width: s.outline_width,
            fill: s.fill.map(Color::to_hex),
            border: s.border.map(Color::to_hex),
            border_width: s.border_width,
            corner_radius: s.corner_radius,
            padding: s.padding,
        }
    }
}

impl From<TextStyleData> for TextStyle {
    fn from(s: TextStyleData) -> Self {
        TextStyle {
            font: s.font,
            size: if s.size > 0.0 {
                s.size
            } else {
                lucerna_core::DEFAULT_TEXT_SIZE
            },
            color: color(&s.color),
            bold: s.bold,
            italic: s.italic,
            underline: s.underline,
            align: match s.align.as_str() {
                "left" => HAlign::Left,
                "right" => HAlign::Right,
                _ => HAlign::Center,
            },
            valign: match s.valign.as_str() {
                "top" => VAlign::Top,
                "bottom" => VAlign::Bottom,
                _ => VAlign::Middle,
            },
            line_spacing: if s.line_spacing > 0.0 {
                s.line_spacing
            } else {
                1.25
            },
            list: match s.list.as_str() {
                "bullets" => ListKind::Bullets,
                "numbers" => ListKind::Numbers,
                _ => ListKind::None,
            },
            tabs: s
                .tabs
                .into_iter()
                .filter(|t| (0.0..=1.0).contains(t))
                .collect(),
            shadow: s.shadow.then(|| {
                let color = s.shadow_color.as_deref().and_then(Color::from_hex);
                color.unwrap_or(lucerna_core::SHADOW)
            }),
            shadow_distance: s.shadow_distance.clamp(0.0, 0.5),
            shrink_to_fit: s.shrink_to_fit,
            scroll: match s.scroll.as_str() {
                "up" | "left" if s.scroll_speed > 0.0 => Some(Scroll {
                    up: s.scroll == "up",
                    speed: s.scroll_speed.min(2.0),
                }),
                _ => None,
            },
            outline: s.outline.as_deref().and_then(Color::from_hex),
            outline_width: s.outline_width.clamp(0.0, 0.5),
            fill: s.fill.as_deref().and_then(Color::from_hex),
            border: s.border.as_deref().and_then(Color::from_hex),
            border_width: s.border_width.clamp(0.0, 0.2),
            corner_radius: s.corner_radius.clamp(0.0, 0.5),
            padding: s.padding.clamp(0.0, 0.3),
        }
    }
}

impl ElementData {
    /// Builds a stored element; `media_path` turns a picture's path into
    /// its stored form.
    pub fn from_core(element: &Element, media_path: &impl Fn(&str) -> String) -> Self {
        let kind = match &element.kind {
            ElementKind::Text(text) => {
                let formatted = text.runs.iter().any(|r| r.format != RunFormat::default());
                KindData::Text {
                    text: text.text(),
                    runs: formatted.then(|| text.runs.iter().map(RunData::from_core).collect()),
                    style: Box::new(TextStyleData::from(&text.style)),
                }
            }
            ElementKind::Picture(p) => KindData::Picture {
                path: media_path(&p.path),
                fit: match p.fit {
                    PictureFit::Fill => FitData::Fill,
                    PictureFit::Fit => FitData::Fit,
                    PictureFit::Stretch => FitData::Stretch,
                },
                crop: RectData::from(p.crop),
                opacity: p.opacity,
                corner_radius: p.corner_radius,
            },
            ElementKind::Shape(s) => KindData::Shape {
                shape: match s.kind {
                    ShapeKind::Rectangle => ShapeData::Rectangle,
                    ShapeKind::RoundedRectangle => ShapeData::RoundedRectangle,
                    ShapeKind::Ellipse | ShapeKind::Slice(..) => ShapeData::Ellipse,
                    ShapeKind::Line => ShapeData::Line,
                },
                fill: s.fill.map(Color::to_hex),
                border: s.border.map(Color::to_hex),
                border_width: s.border_width,
                corner_radius: s.corner_radius,
                opacity: s.opacity,
            },
            ElementKind::Effect(e) => KindData::Effect {
                effect: serde_json::to_value(e.kind).unwrap_or_default(),
                amount: e.amount,
                size: e.size,
                speed: e.speed,
                opacity: e.opacity,
                color: e.color.map(Color::to_hex),
            },
            ElementKind::Data(d) => KindData::Data {
                look: LOOKS
                    .iter()
                    .find(|(look, _)| *look == d.look)
                    .map_or("table", |(_, name)| name)
                    .to_string(),
                rows: d.rows.clone(),
                file: match d.file.as_str() {
                    "" => String::new(),
                    file => media_path(file),
                },
                heading: d.heading,
                numbers: d.numbers,
                style: Box::new(TextStyleData::from(&d.style)),
                color: d.color.to_hex(),
                table: (d.table != TableLook::default())
                    .then(|| Box::new(TableData::from_core(&d.table))),
            },
        };
        ElementData {
            kind,
            bounds: RectData::from(element.bounds),
            turn: element.turn,
            locked: element.locked,
            hidden: element.hidden,
            group: element.group,
            slot: element.slot.as_ref().map(|slot| match slot {
                Slot::Design => SlotData::Design,
                Slot::Placeholder(name) => SlotData::Placeholder(name.clone()),
            }),
            source: element.source.as_ref().map(SourceData::from_core),
            entrance: element.entrance.map(EntranceData::from_core),
            name: element.name.clone(),
            show_when: element.show_when.as_ref().map(ConditionData::from_core),
        }
    }

    /// Turns a stored element into one the app uses; `media_path` turns a
    /// stored picture path back into a usable one.
    pub fn into_core(self, media_path: &impl Fn(&str) -> String) -> Element {
        let kind = match self.kind {
            KindData::Text { text, runs, style } => {
                let mut text_box = TextBox {
                    runs: match runs {
                        Some(runs) => runs.into_iter().map(RunData::into_core).collect(),
                        None => vec![Run::plain(text)],
                    },
                    style: (*style).into(),
                };
                text_box.tidy();
                ElementKind::Text(text_box)
            }
            KindData::Picture {
                path,
                fit,
                crop,
                opacity,
                corner_radius,
            } => ElementKind::Picture(Picture {
                path: media_path(&path),
                fit: match fit {
                    FitData::Fill => PictureFit::Fill,
                    FitData::Fit => PictureFit::Fit,
                    FitData::Stretch => PictureFit::Stretch,
                },
                crop: crop.into(),
                opacity: opacity.clamp(0.0, 1.0),
                corner_radius,
            }),
            KindData::Shape {
                shape,
                fill,
                border,
                border_width,
                corner_radius,
                opacity,
            } => ElementKind::Shape(Shape {
                kind: match shape {
                    ShapeData::Rectangle => ShapeKind::Rectangle,
                    ShapeData::RoundedRectangle => ShapeKind::RoundedRectangle,
                    ShapeData::Ellipse => ShapeKind::Ellipse,
                    ShapeData::Line => ShapeKind::Line,
                },
                fill: fill.as_deref().and_then(Color::from_hex),
                border: border.as_deref().and_then(Color::from_hex),
                border_width,
                corner_radius,
                opacity: opacity.clamp(0.0, 1.0),
            }),
            KindData::Effect {
                effect,
                amount,
                size,
                speed,
                opacity,
                color,
            } => ElementKind::Effect(Effect {
                kind: serde_json::from_value(effect).unwrap_or_default(),
                amount: amount.clamp(0.0, 1.0),
                size: size.clamp(0.1, 10.0),
                speed: speed.clamp(0.0, 10.0),
                opacity: opacity.clamp(0.0, 1.0),
                color: color.as_deref().and_then(Color::from_hex),
            }),
            KindData::Data {
                look,
                rows,
                file,
                heading,
                numbers,
                style,
                color,
                table,
            } => ElementKind::Data(DataBox {
                file: match file.as_str() {
                    "" => file,
                    file => media_path(file),
                },
                look: LOOKS
                    .iter()
                    .find(|(_, name)| *name == look)
                    .map_or(DataLook::Table, |(look, _)| *look),
                rows,
                heading,
                numbers,
                style: (*style).into(),
                color: Color::from_hex(&color).unwrap_or(DataBox::default().color),
                table: table.map(|t| t.into_core()).unwrap_or_default(),
            }),
        };
        let mut element = Element {
            bounds: self.bounds.into(),
            turn: 0.0,
            kind,
            locked: self.locked,
            hidden: self.hidden,
            group: self.group,
            slot: self.slot.map(|slot| match slot {
                SlotData::Design => Slot::Design,
                SlotData::Placeholder(name) => Slot::Placeholder(name),
            }),
            source: self.source.and_then(SourceData::into_core),
            name: self.name,
            show_when: self.show_when.and_then(ConditionData::into_core),
            entrance: self.entrance.and_then(EntranceData::into_core),
        };
        element.set_turn(self.turn);
        element
    }
}

impl From<&Fill> for FillData {
    fn from(fill: &Fill) -> Self {
        match *fill {
            Fill::Color(c) => FillData::Color { color: c.to_hex() },
            Fill::Gradient { from, to, angle } => FillData::Gradient {
                from: from.to_hex(),
                to: to.to_hex(),
                angle,
            },
        }
    }
}

impl From<FillData> for Fill {
    fn from(fill: FillData) -> Self {
        match fill {
            FillData::Color { color: c } => Fill::Color(color(&c)),
            FillData::Gradient { from, to, angle } => Fill::Gradient {
                from: color(&from),
                to: color(&to),
                angle,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(path: &str) -> String {
        path.to_string()
    }

    #[test]
    fn version_1_text_reads_with_the_default_look() {
        let json = r#"{"type":"text","text":"Hello","bounds":{"x":0,"y":0,"width":1,"height":1}}"#;
        let data: ElementData = serde_json::from_str(json).unwrap();
        assert_eq!(data.into_core(&same), Element::text("Hello", Rect::FULL));
    }

    #[test]
    fn every_kind_of_element_survives_a_round_trip() {
        let mut words = TextBox::plain("Welcome Pastor Ann");
        words.format_range(8, 18, |f| {
            f.color = Some(Color::rgb(245, 166, 35));
            f.size = Some(0.1);
        });
        words.style.align = HAlign::Left;
        words.style.list = ListKind::Bullets;
        words.style.tabs = vec![0.25, 0.5];
        let mut picture = Picture::new("logo.png");
        picture.fit = PictureFit::Fit;
        picture.opacity = 0.5;
        let mut shape = Element::new(
            ElementKind::Shape(Shape::filled(ShapeKind::Ellipse, Color::rgb(7, 22, 41))),
            Rect::FULL,
        );
        shape.locked = true;
        shape.set_turn(-30.0);
        assert_eq!(shape.turn, 330.0);
        shape.entrance = Some(Entrance {
            kind: EntranceKind::Wipe,
            ms: 700,
            delay_ms: 150,
        });
        shape.group = Some(2);
        shape.slot = Some(Slot::Placeholder("Words".into()));
        shape.name = "Band".into();
        shape.show_when = Some(Condition {
            of: Some(BoxContent::Variable("Media time left".into())),
            test: Test::IsNot("0:00".into()),
        });
        shape.source = Some(BoxContent::NextText {
            text_box: Some(TextPick::Nth(1)),
        });
        let mut table = DataBox::default();
        table.table.design = TableDesign::Grid;
        table.table.banded = false;
        table.table.widths = vec![0.5, 0.25, 0.25];
        table.merge(CellRange::between((1, 0), (2, 0)));
        table.edit_cells(CellRange::between((0, 1), (0, 1)), |look| {
            look.fill = Some(Color::rgb(1, 2, 3));
            look.words.size = Some(0.1);
            look.align = Some(HAlign::Center);
            look.valign = Some(VAlign::Bottom);
            look.edges[1] = Some(Edge::NONE);
            look.runs = vec![Run::plain("2025")];
        });
        let elements = vec![
            Element::new(ElementKind::Text(words), Rect::FULL),
            Element::new(
                ElementKind::Data(DataBox {
                    look: DataLook::Pie,
                    file: "https://example.com/a.csv".into(),
                    ..DataBox::default()
                }),
                Rect::FULL,
            ),
            Element::new(ElementKind::Data(table), Rect::FULL),
            Element::new(ElementKind::Picture(picture), Rect::FULL),
            Element::new(
                ElementKind::Effect(Effect {
                    size: 1.5,
                    color: Some(Color::rgb(1, 2, 3)),
                    ..Effect::new(lucerna_core::particles::EffectKind::Embers)
                }),
                Rect::FULL,
            ),
            shape,
        ];
        for element in elements {
            let json = serde_json::to_string(&ElementData::from_core(&element, &same)).unwrap();
            let back: ElementData = serde_json::from_str(&json).unwrap();
            assert_eq!(back.into_core(&same), element, "{json}");
        }
        let fill = Fill::Gradient {
            from: Color::BLACK,
            to: Color::rgb(13, 32, 56),
            angle: 180.0,
        };
        let json = serde_json::to_string(&FillData::from(&fill)).unwrap();
        assert_eq!(
            Fill::from(serde_json::from_str::<FillData>(&json).unwrap()),
            fill
        );
    }
}
