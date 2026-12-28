//! The file format, version 3. Field names here are the file's field names;
//! changing one needs a migration (see `migrate.rs`).

use lucerna_core::{
    AtEnd, Credits, Cue, Fill, Guide, Item, ItemId, ItemKind, Mark, MediaRef, NamedArrangement,
    PartExtra, PictureFilter, PictureFit, PlanLink, Planned, Presentation, PresentationId, Reach,
    Slide, SlideId, Song, SongDetails, SongPart, Step, Template, Timing, chords::Chord,
};
use serde::{Deserialize, Serialize};

pub use crate::elements::{ElementData, FillData, RectData, RunData};
use crate::{
    migrate::CURRENT_VERSION,
    settings::StepSetting,
    steps::{to_step, to_step_setting},
};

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
    /// The day it is for, as "2026-12-27" (version 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// Words for finding it again (version 3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// The plan it was made from: its service type and its own id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<[String; 2]>,
}

/// The entry of a plan a row was made from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedData {
    /// Its id in the plan.
    pub id: String,
    /// The song's id there.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub song: String,
    /// Its name in the plan.
    #[serde(default)]
    pub name: String,
    /// The names of the song's parts in the order they are sung.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
}

/// What a row without slides is, as stored (version 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowData {
    /// A heading.
    Header,
    /// Runs the action with this id.
    Action(u32),
    /// Plays the playlist with this id.
    Playlist(u32),
}

/// What happens when a slide goes on screen, as stored (version 3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CueData {
    /// An action to run, as older versions wrote it. Only read.
    #[serde(default, skip_serializing)]
    pub action: Option<u32>,
    /// What is done, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepSetting>,
    /// Seconds until the next slide, as older versions wrote it. Only read.
    #[serde(default, skip_serializing)]
    pub next_after: Option<u32>,
    /// Milliseconds until the next slide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_after_ms: Option<u32>,
    /// A sound file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<String>,
    /// Whether the next slide comes when the sound ends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub next_after_sound: bool,
    /// How long it takes to fade in, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_ms: Option<u32>,
}

/// The step with the path of its media file as `media_path` gives it.
fn step_with_path(mut step: StepSetting, media_path: &impl Fn(&str) -> String) -> StepSetting {
    if matches!(step.kind.as_str(), "play_background" | "play_sound") && !step.text.is_empty() {
        step.text = media_path(&step.text);
    }
    step
}

impl CueData {
    fn from_core(cue: &Cue, media_path: &impl Fn(&str) -> String) -> Self {
        CueData {
            action: None,
            steps: cue
                .steps
                .iter()
                .map(|step| step_with_path(to_step_setting(step), media_path))
                .collect(),
            next_after: None,
            next_after_ms: cue.next_after_ms,
            audio: cue.audio.as_deref().map(media_path),
            next_after_sound: cue.next_after_sound,
            fade_ms: cue.fade_ms,
        }
    }

    fn into_core(self, media_path: &impl Fn(&str) -> String) -> Cue {
        Cue {
            steps: self
                .action
                .map(Step::RunAction)
                .into_iter()
                .chain(
                    self.steps
                        .into_iter()
                        .filter_map(|step| to_step(&step_with_path(step, media_path))),
                )
                .collect(),
            next_after_ms: self
                .next_after_ms
                .or(self.next_after.map(|s| s.saturating_mul(1000))),
            audio: self.audio.as_deref().map(media_path),
            next_after_sound: self.next_after_sound,
            fade_ms: self.fade_ms,
        }
    }

    fn is_empty(&self) -> bool {
        *self == CueData::default()
    }
}

/// A song's details as stored (version 3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DetailsData {
    /// Who wrote it.
    pub author: String,
    /// The copyright line.
    pub copyright: String,
    /// The CCLI song number.
    pub ccli: String,
    /// The key.
    pub key: String,
    /// The tempo, in beats a minute.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tempo: String,
    /// Where the credits show: "", "first" or "last".
    pub credits: String,
    /// How many half steps higher it is played than its chords say.
    #[serde(skip_serializing_if = "is_default")]
    pub steps: i8,
    /// The fret of the capo.
    #[serde(skip_serializing_if = "is_default")]
    pub capo: u8,
}

/// A kept arrangement as stored (version 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArrangementData {
    /// Its name.
    pub name: String,
    /// The parts in order.
    pub order: Vec<usize>,
}

/// Notes and a cue on one slide of a part, as stored (version 3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtraData {
    /// The part's name.
    pub part: String,
    /// Which slide of the part.
    pub within: usize,
    /// Stage notes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// What happens.
    #[serde(default, skip_serializing_if = "CueData::is_empty")]
    pub cue: CueData,
    /// Its words, where some look different from the rest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<RunData>,
    /// Its own guides.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<GuideData>,
}

/// An item as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemData {
    /// Item id, unique within the presentation.
    pub id: u64,
    /// Name in the running order.
    pub name: String,
    /// Slides in order. For a song these are made again from `song` on
    /// opening; they are stored too so the file shows what was on screen.
    #[serde(default)]
    pub slides: Vec<SlideData>,
    /// The song the slides are made from, for song items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song: Option<SongData>,
    /// The library presentation this item is kept in step with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_id: Option<String>,
    /// The operator's words for finding it again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// What the row is, when it has no slides (version 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<RowData>,
    /// What Next does at that row, unless it runs it and waits: "run_on" or
    /// "skip".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<String>,
    /// How long its slides take to fade in, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_ms: Option<u32>,
    /// When its slides come on along with a recording.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<TimingData>,
    /// What it is in the plan the run of show was made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned: Option<PlannedData>,
}

/// The recorded times of slides as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimingData {
    /// The sound file they go with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<String>,
    /// The timecode it begins at, in milliseconds since 00:00:00:00.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timecode: Option<u32>,
    /// Milliseconds from the start, and the slide that comes on then,
    /// counted from 0.
    pub marks: Vec<[u32; 2]>,
    /// Whether it starts by itself with the first slide.
    #[serde(default, skip_serializing_if = "is_default")]
    pub auto: bool,
    /// How many slides there were.
    #[serde(default)]
    pub slides: usize,
}

/// A song as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SongData {
    /// The parts, each written once.
    pub parts: Vec<SongPartData>,
    /// Order the parts are sung in, as indexes into `parts`.
    pub arrangement: Vec<usize>,
    /// Lines on each slide, 1 to 4.
    pub lines_per_slide: u8,
    /// Video or web page behind every slide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<MediaData>,
    /// The design the song's slides are made in (version 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<TemplateData>,
    /// The design of the slide with the credits, if not the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits_template: Option<TemplateData>,
    /// Author and so on (version 3).
    #[serde(default, skip_serializing_if = "is_default")]
    pub details: DetailsData,
    /// Kept arrangements (version 3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arrangements: Vec<ArrangementData>,
    /// Notes and cues (version 3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extras: Vec<ExtraData>,
    /// The lyricsfile the song came from, with the times of its lines.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lyricsfile: String,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// A song part as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SongPartData {
    /// Name, such as "Verse 1".
    pub name: String,
    /// The words, a line per sung line.
    pub text: String,
    /// The chords of each line: the letter each is over, and its name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chords: Vec<Vec<(usize, String)>>,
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
    /// Color behind everything (version 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<FillData>,
    /// The template the slide was made from (version 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// What happens when it goes on screen (version 3).
    #[serde(default, skip_serializing_if = "CueData::is_empty")]
    pub cue: CueData,
    /// The designer's guides.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<GuideData>,
}

/// A guide of the designer as stored.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GuideData {
    /// Whether it goes down the slide rather than across.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub upright: bool,
    /// Its place, as a share of the slide.
    pub at: f32,
    /// Whether it came with the template.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub design: bool,
}

impl From<Guide> for GuideData {
    fn from(g: Guide) -> Self {
        GuideData {
            upright: g.upright,
            at: g.at,
            design: g.design,
        }
    }
}

impl From<GuideData> for Guide {
    fn from(g: GuideData) -> Self {
        Guide {
            upright: g.upright,
            at: g.at.clamp(0.0, 1.0),
            design: g.design,
        }
    }
}

/// A template as stored, in a song or in its own file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemplateData {
    /// The template's name.
    pub name: String,
    /// The design.
    pub slide: SlideData,
}

impl SlideData {
    /// Builds a stored slide; `media_path` turns each media path into its
    /// stored form.
    pub fn from_core(slide: &Slide, media_path: &impl Fn(&str) -> String) -> Self {
        SlideData {
            id: slide.id.0,
            elements: slide
                .elements
                .iter()
                .map(|e| ElementData::from_core(e, media_path))
                .collect(),
            stage_notes: slide.stage_notes.clone(),
            background: slide
                .background
                .as_ref()
                .map(|media| media_data(media, media_path)),
            fill: slide.fill.as_ref().map(FillData::from),
            template: slide.template.clone(),
            cue: CueData::from_core(&slide.cue, media_path),
            guides: slide.guides.iter().map(|g| (*g).into()).collect(),
        }
    }

    /// Turns a stored slide into one the app uses.
    pub fn into_core(self, media_path: &impl Fn(&str) -> String) -> Slide {
        Slide {
            id: SlideId(self.id),
            elements: self
                .elements
                .into_iter()
                .map(|e| e.into_core(media_path))
                .collect(),
            stage_notes: self.stage_notes,
            background: self.background.map(|m| media_ref(m, media_path)),
            fill: self.fill.map(Fill::from),
            template: self.template,
            cue: self.cue.into_core(media_path),
            guides: self.guides.into_iter().map(Guide::from).collect(),
            // A song puts them on its slides again.
            chords: Vec::new(),
        }
    }
}

impl TemplateData {
    /// Builds a stored template.
    pub fn from_core(template: &Template, media_path: &impl Fn(&str) -> String) -> Self {
        TemplateData {
            name: template.name.clone(),
            slide: SlideData::from_core(&template.slide, media_path),
        }
    }

    /// Turns a stored template into one the app uses.
    pub fn into_core(self, media_path: &impl Fn(&str) -> String) -> Template {
        Template {
            name: self.name,
            slide: self.slide.into_core(media_path),
        }
    }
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
    /// Where it starts, in ms (version 3).
    #[serde(default, skip_serializing_if = "is_default")]
    pub start_ms: u32,
    /// Where it ends, in ms; 0 is the file's end (version 3).
    #[serde(default, skip_serializing_if = "is_default")]
    pub end_ms: u32,
    /// At its end: "" (hold), "next" or "clear" (version 3).
    #[serde(default, skip_serializing_if = "is_default")]
    pub at_end: String,
    /// "" (fill), "fit" or "stretch" (version 3).
    #[serde(default, skip_serializing_if = "is_default")]
    pub fit: String,
    /// How much darker it shows, in percent (version 3).
    #[serde(default, skip_serializing_if = "is_default")]
    pub dim: u8,
    /// Brighter or darker, in percent.
    #[serde(default, skip_serializing_if = "is_default")]
    pub brightness: i8,
    /// Contrast, in percent more or less.
    #[serde(default, skip_serializing_if = "is_default")]
    pub contrast: i8,
    /// Strength of the colors, in percent more or less.
    #[serde(default, skip_serializing_if = "is_default")]
    pub saturation: i8,
    /// Blur, in percent.
    #[serde(default, skip_serializing_if = "is_default")]
    pub blur: u8,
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
                    .map(|item| ItemData::from_core(item, &media_path))
                    .collect(),
                date: presentation.date.clone(),
                tags: presentation.tags.clone(),
                plan: (presentation.plan.as_ref()).map(|p| [p.service.clone(), p.id.clone()]),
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
                .map(|item| item.into_core(&media_path))
                .collect(),
            date: data.date,
            tags: data.tags,
            plan: data.plan.map(|[service, id]| PlanLink { service, id }),
        }
    }
}

impl ItemData {
    /// Builds a stored item; `media_path` turns each media path into its
    /// stored form.
    pub fn from_core(item: &Item, media_path: &impl Fn(&str) -> String) -> Self {
        ItemData {
            id: item.id.0,
            name: item.name.clone(),
            slides: item
                .slides
                .iter()
                .map(|slide| SlideData::from_core(slide, media_path))
                .collect(),
            song: item.song.as_ref().map(|song| SongData {
                parts: song
                    .parts
                    .iter()
                    .map(|part| SongPartData {
                        name: part.name.clone(),
                        text: part.text.clone(),
                        chords: part
                            .chords
                            .iter()
                            .map(|line| line.iter().map(|c| (c.at, c.name.clone())).collect())
                            .collect(),
                    })
                    .collect(),
                arrangement: song.arrangement.clone(),
                lyricsfile: song.lyricsfile.clone(),
                lines_per_slide: song.lines_per_slide,
                background: song
                    .background
                    .as_ref()
                    .map(|media| media_data(media, media_path)),
                template: song
                    .template
                    .as_ref()
                    .map(|t| TemplateData::from_core(t, media_path)),
                credits_template: song
                    .credits_template
                    .as_ref()
                    .map(|t| TemplateData::from_core(t, media_path)),
                details: DetailsData {
                    author: song.details.author.clone(),
                    copyright: song.details.copyright.clone(),
                    ccli: song.details.ccli.clone(),
                    key: song.details.key.clone(),
                    tempo: song.details.tempo.clone(),
                    steps: song.details.steps,
                    capo: song.details.capo,
                    credits: match song.details.credits {
                        Credits::Hidden => "",
                        Credits::First => "first",
                        Credits::Last => "last",
                        Credits::Own => "own",
                    }
                    .into(),
                },
                arrangements: song
                    .arrangements
                    .iter()
                    .map(|a| ArrangementData {
                        name: a.name.clone(),
                        order: a.order.clone(),
                    })
                    .collect(),
                extras: song
                    .extras
                    .iter()
                    .map(|e| ExtraData {
                        part: e.part.clone(),
                        within: e.within,
                        notes: e.notes.clone(),
                        cue: CueData::from_core(&e.cue, media_path),
                        words: e.words.iter().map(RunData::from_core).collect(),
                        guides: e.guides.iter().map(|g| (*g).into()).collect(),
                    })
                    .collect(),
            }),
            library_id: item.library_id.clone(),
            tags: item.tags.clone(),
            fade_ms: item.fade_ms,
            timing: item.timing.as_ref().map(|t| TimingData {
                audio: t.audio.as_deref().map(media_path),
                timecode: t.timecode,
                marks: t.marks.iter().map(|m| [m.at_ms, m.slide as u32]).collect(),
                auto: t.auto,
                slides: t.slides,
            }),
            planned: item.planned.as_ref().map(|p| PlannedData {
                id: p.id.clone(),
                song: p.song.clone(),
                name: p.name.clone(),
                order: p.order.clone(),
            }),
            reach: match item.reach {
                Reach::Run => None,
                Reach::RunOn => Some("run_on".into()),
                Reach::Skip => Some("skip".into()),
            },
            row: match item.kind {
                ItemKind::Slides => None,
                ItemKind::Header => Some(RowData::Header),
                ItemKind::Action(id) => Some(RowData::Action(id)),
                ItemKind::Playlist(id) => Some(RowData::Playlist(id)),
            },
        }
    }

    /// Turns a stored item into one the app uses; `media_path` turns each
    /// stored media path back into a usable one. Song slides are made again
    /// from the song.
    pub fn into_core(self, media_path: &impl Fn(&str) -> String) -> Item {
        let mut out = Item {
            id: ItemId(self.id),
            name: self.name,
            slides: self
                .slides
                .into_iter()
                .map(|slide| slide.into_core(media_path))
                .collect(),
            song: self.song.map(|song| {
                let mut out = Song::new(
                    song.parts
                        .into_iter()
                        .map(|part| {
                            let chord = |(at, name)| Chord { at, name };
                            let lines = part.chords.into_iter();
                            SongPart {
                                name: part.name,
                                text: part.text,
                                chords: lines
                                    .map(|line| line.into_iter().map(chord).collect())
                                    .collect(),
                            }
                        })
                        .collect(),
                )
                .with_arrangement(song.arrangement);
                out.set_lines_per_slide(song.lines_per_slide);
                out.lyricsfile = song.lyricsfile;
                out.background = song.background.map(|m| media_ref(m, media_path));
                out.template = song.template.map(|t| t.into_core(media_path));
                out.credits_template = song.credits_template.map(|t| t.into_core(media_path));
                out.details = SongDetails {
                    author: song.details.author,
                    copyright: song.details.copyright,
                    ccli: song.details.ccli,
                    key: song.details.key,
                    tempo: song.details.tempo,
                    steps: song.details.steps,
                    capo: song.details.capo,
                    credits: match song.details.credits.as_str() {
                        "first" => Credits::First,
                        "last" => Credits::Last,
                        "own" => Credits::Own,
                        _ => Credits::Hidden,
                    },
                };
                out.arrangements = song
                    .arrangements
                    .into_iter()
                    .map(|a| NamedArrangement {
                        name: a.name,
                        order: a.order,
                    })
                    .collect();
                out.extras = song
                    .extras
                    .into_iter()
                    .map(|e| PartExtra {
                        part: e.part,
                        within: e.within,
                        notes: e.notes,
                        cue: e.cue.into_core(media_path),
                        words: e.words.into_iter().map(RunData::into_core).collect(),
                        guides: e.guides.into_iter().map(Guide::from).collect(),
                    })
                    .collect();
                out
            }),
            library_id: self.library_id,
            tags: self.tags,
            fade_ms: self.fade_ms,
            timing: self.timing.map(|t| Timing {
                audio: t.audio.as_deref().map(media_path),
                timecode: t.timecode,
                marks: t
                    .marks
                    .into_iter()
                    .map(|[at_ms, slide]| Mark {
                        at_ms,
                        slide: slide as usize,
                    })
                    .collect(),
                auto: t.auto,
                slides: t.slides,
            }),
            planned: self.planned.map(|p| Planned {
                id: p.id,
                song: p.song,
                name: p.name,
                order: p.order,
            }),
            reach: match self.reach.as_deref() {
                Some("run_on") => Reach::RunOn,
                Some("skip") => Reach::Skip,
                _ => Reach::Run,
            },
            kind: match self.row {
                None => ItemKind::Slides,
                Some(RowData::Header) => ItemKind::Header,
                Some(RowData::Action(id)) => ItemKind::Action(id),
                Some(RowData::Playlist(id)) => ItemKind::Playlist(id),
            },
        };
        out.rebuild();
        out
    }
}

fn media_data(media: &MediaRef, media_path: &impl Fn(&str) -> String) -> MediaData {
    MediaData {
        path: media_path(&media.path),
        looping: media.looping,
        trim_db: media.trim_db,
        start_ms: media.start_ms,
        end_ms: media.end_ms,
        at_end: match media.at_end {
            AtEnd::Hold => "",
            AtEnd::Next => "next",
            AtEnd::Clear => "clear",
        }
        .into(),
        fit: match media.fit {
            PictureFit::Fill => "",
            PictureFit::Fit => "fit",
            PictureFit::Stretch => "stretch",
        }
        .into(),
        dim: media.dim,
        brightness: media.filter.brightness,
        contrast: media.filter.contrast,
        saturation: media.filter.saturation,
        blur: media.filter.blur,
    }
}

fn media_ref(media: MediaData, media_path: &impl Fn(&str) -> String) -> MediaRef {
    MediaRef {
        path: media_path(&media.path),
        looping: media.looping,
        trim_db: 0,
        start_ms: media.start_ms,
        end_ms: media.end_ms,
        at_end: match media.at_end.as_str() {
            "next" => AtEnd::Next,
            "clear" => AtEnd::Clear,
            _ => AtEnd::Hold,
        },
        fit: match media.fit.as_str() {
            "fit" => PictureFit::Fit,
            "stretch" => PictureFit::Stretch,
            _ => PictureFit::Fill,
        },
        dim: media.dim.min(90),
        filter: PictureFilter {
            brightness: media.brightness.clamp(-100, 100),
            contrast: media.contrast.clamp(-100, 100),
            saturation: media.saturation.clamp(-100, 100),
            blur: media.blur.min(100),
        },
    }
    .with_trim(media.trim_db)
}
