//! Presentation model and live engine.
//!
//! This crate owns what a presentation is and how it behaves when it is live.
//! It has no user interface, no file or network I/O and no media code, so all
//! of its behavior can be tested headless. The desktop app, storage and media
//! crates depend on it; it depends on none of them.
//!
//! - [`model`]: presentations, items and slides.
//! - [`engine`]: the single owner of live state. Commands go in, events come out.
//! - [`song`]: songs, which make slides from words and an arrangement.
//! - [`projection`]: what each output role (audience, stage) is allowed to see.

pub mod audience;
pub mod captions;
pub mod chords;
pub mod data;
pub mod design;
pub mod effects;
pub mod engine;
pub mod find;
pub mod layout;
pub mod lights;
pub mod model;
pub mod names;
pub mod particles;
pub mod plan;
pub mod playlist;
pub mod projection;
pub mod sequence;
pub mod song;
pub mod table;
pub mod template;
pub mod timecode;
pub mod timer;
pub mod timing;

pub use data::{DataBox, DataLook, cells_from_text};
pub use design::{
    Color, DEFAULT_TEXT_SIZE, Fill, HAlign, ListKind, Picture, PictureFit, Run, RunFormat, SHADOW,
    SOFT_BREAK, Scroll, Shape, ShapeKind, TextBox, TextStyle, VAlign, qr_address, qr_text,
    slice_points,
};
pub use engine::{
    Aside, Command, Cursor, Engine, EngineError, Event, Held, Kept, LiveSnapshot, Overlay,
    OverlayKind, OverlayPlace, Stop, next_stop,
};
pub use find::{Find, FoundLine};
pub use layout::{
    BoxContent, CHORDS_LAYOUT, CUSTOM, ClockFormat, Condition, DEFAULT_LAYOUT, Layout, LayoutBox,
    Test, TextPick, builtin_layouts, layout,
};
pub use model::{
    AtEnd, Cue, Element, ElementKind, Entrance, EntranceKind, Guide, Item, ItemId, ItemKind,
    MediaRef, PictureFilter, Presentation, PresentationId, Reach, Rect, Slide, SlideId, is_live,
};
pub use names::{WEATHER, box_names, keep_names, kept_name, name_copies, shown_name};
pub use plan::{PlanLink, Planned};
pub use playlist::Playlist;
pub use projection::{AudienceView, StageSlide, StageView, fill, fill_elements};
pub use sequence::{ALL_TVS, RunState, Sequence, SequenceRun, Step, Trigger, may_run_alone};
pub use song::{
    Credits, NamedArrangement, ParsedSong, PartExtra, SlideChord, Song, SongDetails, SongPart,
    SongSlide, parts_from_text,
};
pub use table::{CellLook, CellPlace, CellRange, Edge, Side, TableDesign, TableLook};
pub use template::{CREDITS, MESSAGE, REFERENCE, Slot, Template, WORDS, main_text};
pub use timecode::Timecode;
pub use timer::{TimerKind, TimerRun, format_seconds};
pub use timing::{Do, Follow, Mark, Timing, format_place, from_lines, parse_place};
