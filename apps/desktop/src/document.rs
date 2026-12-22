//! The presentation being worked on: its file, unsaved changes, autosave.
//!
//! Edits go to this copy and, through [`Command::Update`], straight to the
//! engine, so a change to the live slide shows at once.

use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui::{Context, Entity, Task};
use lucerna_core::{
    Command, Cursor, Element, ElementKind, Item, MediaRef, Picture, PictureFit, Presentation, Rect,
    Slide, Song, Template,
};
use lucerna_storage::{
    library::{self, Entry},
    recovery::{self, Recovered},
    templates,
};

use crate::{folders, live::Live, settings::AppSettings};

/// How often unsaved changes are copied to the recovery folder.
const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(30);

/// The open presentation and its file.
pub struct Document {
    live: Entity<Live>,
    settings: Entity<AppSettings>,
    presentation: Presentation,
    path: Option<PathBuf>,
    dirty: bool,
    /// Counts edits, so autosave writes only when something changed.
    edits: u64,
    autosaved: u64,
    recovery_file: Option<PathBuf>,
    message: Option<String>,
    /// No presentation is open: the operator closed it.
    closed: bool,
    /// The library's presentations, as last read from its folder.
    library: Vec<Entry>,
    /// The library's templates, as last read from its folder.
    templates: Vec<Template>,
    _autosave: Task<()>,
}

impl Document {
    /// Wraps `presentation`, which must already be loaded into `live`.
    pub fn new(
        live: Entity<Live>,
        settings: Entity<AppSettings>,
        presentation: Presentation,
        cx: &mut Context<Self>,
    ) -> Self {
        let autosave = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(AUTOSAVE_INTERVAL).await;
                if this.update(cx, |this, _| this.autosave()).is_err() {
                    break;
                }
            }
        });
        Document {
            live,
            settings,
            presentation,
            path: None,
            dirty: false,
            edits: 0,
            autosaved: 0,
            recovery_file: None,
            message: None,
            closed: false,
            library: library::list(&folders::library()),
            templates: templates::list(&templates_folder()),
            _autosave: autosave,
        }
    }

    /// The presentation as edited.
    pub fn presentation(&self) -> &Presentation {
        &self.presentation
    }

    /// The file it was opened from or saved to.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Whether there are changes since the last save.
    pub fn dirty(&self) -> bool {
        self.dirty
    }

    /// Whether the operator closed the presentation and none is open.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Ends the show: the screens clear and nothing is live.
    pub fn end_show(&mut self, cx: &mut Context<Self>) {
        self.live.update(cx, |live, cx| {
            live.apply(Command::Blank(false), cx);
            live.apply(Command::End, cx);
        });
    }

    /// Closes the presentation, ending the show first if it is live. Asking
    /// about unsaved changes is the caller's job (see `file_actions`).
    pub fn close(&mut self, cx: &mut Context<Self>) {
        let name = self.display_name();
        self.live.update(cx, |live, cx| {
            live.apply(Command::Blank(false), cx);
            live.apply(Command::End, cx);
            live.apply(Command::Unload, cx);
        });
        self.drop_recovery();
        self.presentation = Presentation::new(new_id(), "Untitled", Vec::new());
        self.path = None;
        self.dirty = false;
        self.edits = 0;
        self.autosaved = 0;
        self.closed = true;
        self.message = Some(format!("Closed {name}"));
        cx.notify();
    }

    /// The app's settings.
    pub fn settings(&self) -> &Entity<AppSettings> {
        &self.settings
    }

    /// The last thing to tell the operator about files.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Where Save as… starts, and the name it suggests.
    pub fn save_as_start(&self) -> (PathBuf, String) {
        let folder = self
            .path
            .as_ref()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(folders::presentations);
        let name = format!("{}.{}", self.presentation.name, lucerna_storage::EXTENSION);
        (folder, name)
    }

    /// Whether a slide is live.
    pub fn is_live(&self, cx: &gpui::App) -> bool {
        self.live.read(cx).snapshot().is_live()
    }

    /// Whether another presentation may replace this one now.
    pub fn can_switch(&self, cx: &gpui::App) -> Result<(), String> {
        if self.live.read(cx).snapshot().is_live() {
            Err("End the show before opening another run of show".into())
        } else {
            Ok(())
        }
    }

    /// Replaces the presentation with a new, untitled one.
    pub fn start_new(&mut self, cx: &mut Context<Self>) {
        let presentation = Presentation::new(
            new_id(),
            "Untitled",
            vec![Item::new(1, "New presentation", vec![Slide::text(1, "")])],
        );
        if self.switch_to(presentation, None, cx).is_ok() {
            self.message = Some("New run of show".into());
        }
        cx.notify();
    }

    /// Opens a saved presentation.
    pub fn open(&mut self, path: &Path, cx: &mut Context<Self>) {
        let result = lucerna_storage::open(path)
            .map_err(|error| error.to_string())
            .and_then(|presentation| {
                let missing = lucerna_storage::missing_media(&presentation);
                let presentation = self.with_library_words(presentation);
                self.switch_to(presentation, Some(path.to_path_buf()), cx)?;
                Ok(missing)
            });
        self.message = Some(match result {
            Ok(missing) => {
                self.remember(path, cx);
                if missing.is_empty() {
                    format!("Opened {}", path.display())
                } else {
                    format!(
                        "Opened, but {} media file(s) are missing: {}",
                        missing.len(),
                        missing.join(", ")
                    )
                }
            }
            Err(error) => format!("Could not open {}: {error}", path.display()),
        });
        cx.notify();
    }

    /// Saves to the current file, if there is one. Returns whether it saved.
    pub fn save(&mut self, cx: &mut Context<Self>) -> bool {
        match self.path.clone() {
            Some(path) => self.save_to(&path, cx),
            None => false,
        }
    }

    /// The name to show: the file's name once saved, so the title matches
    /// what is on disk; the presentation's own name before that.
    pub fn display_name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|path| path.file_stem())
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.presentation.name.clone())
    }

    /// Saves to `path` (adding `.lucerna` if it has no extension) and makes
    /// it the current file. Returns whether it saved.
    pub fn save_to(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        let path = lucerna_storage::with_extension(path);
        if self.presentation.name == "Untitled"
            && let Some(stem) = path.file_stem()
        {
            self.presentation.name = stem.to_string_lossy().into_owned();
            let _ = self.push_to_live(cx);
        }
        let saved = match lucerna_storage::save(&path, &self.presentation) {
            Ok(()) => {
                self.path = Some(path.clone());
                self.dirty = false;
                self.drop_recovery();
                self.message = Some(format!("Saved {}", path.display()));
                self.remember(&path, cx);
                true
            }
            Err(error) => {
                self.message = Some(format!("Could not save: {error}"));
                false
            }
        };
        cx.notify();
        saved
    }

    /// Takes back a recovered copy; it stays unsaved until the operator saves.
    pub fn restore(&mut self, recovered: Recovered, cx: &mut Context<Self>) {
        let Recovered {
            file,
            original,
            presentation,
            ..
        } = recovered;
        match self.switch_to(presentation, original, cx) {
            Ok(()) => {
                self.dirty = true;
                self.recovery_file = Some(file);
                self.message = Some("Restored unsaved changes. Save to keep them.".into());
            }
            Err(error) => self.message = Some(error),
        }
        cx.notify();
    }

    /// Puts `media` behind the slide at `cursor`; for a song, behind every
    /// slide of the song.
    pub fn set_background(&mut self, cursor: Cursor, media: MediaRef, cx: &mut Context<Self>) {
        self.edit(cx, |p| {
            if let Some(song) = song_mut(p, cursor.item) {
                song.background = Some(media);
                p.items[cursor.item].rebuild();
            } else if let Some(slide) = slide_mut(p, cursor) {
                slide.background = Some(media);
            }
        });
    }

    /// Replaces the slide at `cursor` with `slide` (the slide editor's
    /// changes). Songs' slides are made from the song, so they are left
    /// alone.
    pub fn set_slide(&mut self, cursor: Cursor, slide: Slide, cx: &mut Context<Self>) {
        self.edit(cx, |p| {
            if song_mut(p, cursor.item).is_none()
                && let Some(old) = slide_mut(p, cursor)
            {
                *old = slide;
            }
        });
    }

    /// Puts `media` behind every slide of item `index` (for a song, as the
    /// song's background). Used before the show, from the media library.
    pub fn set_item_background(&mut self, index: usize, media: MediaRef, cx: &mut Context<Self>) {
        self.edit(cx, |p| {
            if let Some(song) = song_mut(p, index) {
                song.background = Some(media);
                p.items[index].rebuild();
            } else if let Some(item) = p.items.get_mut(index) {
                for slide in &mut item.slides {
                    slide.background = Some(media.clone());
                }
            }
        });
    }

    /// Sets the trim (own sound level, in dB) of the background of the
    /// slide at `cursor` (for a song, of the song's background).
    pub fn set_trim(&mut self, cursor: Cursor, trim_db: i32, cx: &mut Context<Self>) {
        self.edit(cx, |p| {
            if let Some(song) = song_mut(p, cursor.item) {
                if let Some(media) = song.background.as_mut() {
                    *media = media.clone().with_trim(trim_db);
                }
                p.items[cursor.item].rebuild();
            } else if let Some(media) = slide_mut(p, cursor).and_then(|s| s.background.as_mut()) {
                *media = media.clone().with_trim(trim_db);
            }
        });
    }

    /// Removes the background of the slide at `cursor` (for a song, of the
    /// whole song).
    pub fn remove_background(&mut self, cursor: Cursor, cx: &mut Context<Self>) {
        self.edit(cx, |p| {
            if let Some(song) = song_mut(p, cursor.item) {
                song.background = None;
                p.items[cursor.item].rebuild();
            } else if let Some(slide) = slide_mut(p, cursor) {
                slide.background = None;
            }
        });
    }

    /// Adds `part` to song `item`'s arrangement at position `at`.
    pub fn song_insert(&mut self, item: usize, at: usize, part: usize, cx: &mut Context<Self>) {
        self.edit_song(
            item,
            cx,
            |song| song.insert_entry(at, part).is_some(),
            move |entry| Some(if entry >= at { entry + 1 } else { entry }),
        );
    }

    /// Takes entry `at` out of song `item`'s arrangement.
    pub fn song_remove(&mut self, item: usize, at: usize, cx: &mut Context<Self>) {
        self.edit_song(
            item,
            cx,
            |song| song.remove_entry(at),
            move |entry| match entry.cmp(&at) {
                std::cmp::Ordering::Less => Some(entry),
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(entry - 1),
            },
        );
    }

    /// Moves entry `from` of song `item`'s arrangement to `to`.
    pub fn song_move(&mut self, item: usize, from: usize, to: usize, cx: &mut Context<Self>) {
        self.edit_song(
            item,
            cx,
            |song| song.move_entry(from, to),
            move |entry| Some(lucerna_core::song::moved_index(entry, from, to)),
        );
    }

    /// Sets how many lines go on each of song `item`'s slides.
    pub fn song_set_lines(&mut self, item: usize, lines: u8, cx: &mut Context<Self>) {
        self.edit_song(
            item,
            cx,
            |song| {
                let before = song.lines_per_slide;
                song.set_lines_per_slide(lines);
                song.lines_per_slide != before
            },
            Some,
        );
    }

    /// Replaces a song's words with text from the words editor. The
    /// arrangement keeps its order by part name. Text with no words changes
    /// nothing.
    pub fn song_set_text(&mut self, item: usize, text: &str, cx: &mut Context<Self>) {
        self.edit_song(item, cx, |song| song.set_text(text), Some);
    }

    /// Replaces a text item's slides with text from the words editor: a
    /// blank line starts the next slide. A live slide stays live, or the
    /// last slide goes live if it was past the end.
    pub fn item_set_text(&mut self, item: usize, text: &str, cx: &mut Context<Self>) {
        let Some(target) = self.presentation.items.get(item) else {
            return;
        };
        if target.song.is_some() {
            return;
        }
        let snapshot = self.live.read(cx).snapshot();
        let before = self.presentation.clone();
        let target = &mut self.presentation.items[item];
        target.set_slides_text(text);
        let count = target.slides.len();
        let cursor = snapshot.cursor.map(|c| {
            if c.item == item {
                Cursor::new(item, c.slide.min(count.saturating_sub(1)))
            } else {
                c
            }
        });
        self.push_edit(before, cursor, cx);
    }

    /// Renames an item. An empty name is refused.
    pub fn rename_item(&mut self, item: usize, name: &str, cx: &mut Context<Self>) {
        let name = name.trim();
        if name.is_empty() || item >= self.presentation.items.len() {
            return;
        }
        let snapshot = self.live.read(cx).snapshot();
        let before = self.presentation.clone();
        self.presentation.items[item].name = name.to_string();
        self.push_edit(before, snapshot.cursor, cx);
    }

    /// Adds a song after item `after` (or at the end) and returns its index.
    pub fn add_song(
        &mut self,
        after: Option<usize>,
        name: String,
        song: Song,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let at = after.map_or(self.presentation.items.len(), |i| {
            (i + 1).min(self.presentation.items.len())
        });
        let id = self.next_item_id();
        let mut added = None;
        self.edit_items(cx, |p| {
            p.items.insert(at, Item::song(id, name, song));
            added = Some(at);
            Some(at)
        });
        added
    }

    /// Adds an item of plain text slides after item `after`.
    pub fn add_slides(&mut self, after: Option<usize>, cx: &mut Context<Self>) -> Option<usize> {
        let at = after.map_or(self.presentation.items.len(), |i| {
            (i + 1).min(self.presentation.items.len())
        });
        let id = self.next_item_id();
        let mut added = None;
        self.edit_items(cx, |p| {
            p.items.insert(
                at,
                Item::new(id, "New presentation", vec![Slide::text(1, "")]),
            );
            added = Some(at);
            Some(at)
        });
        added
    }

    /// Adds a presentation with a slide for each picture in `pictures`
    /// (in that order), after item `after`, and returns where it went. The
    /// pictures stay linked: a changed file shows its new look.
    pub fn add_picture_slides(
        &mut self,
        after: Option<usize>,
        name: String,
        pictures: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        if pictures.is_empty() {
            return None;
        }
        let at = after.map_or(self.presentation.items.len(), |i| {
            (i + 1).min(self.presentation.items.len())
        });
        let id = self.next_item_id();
        let slides = pictures
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let mut picture = Picture::new(path.to_string_lossy());
                picture.fit = PictureFit::Fit;
                let mut slide = Slide::text(i as u64 + 1, "");
                slide.elements = vec![Element::new(ElementKind::Picture(picture), Rect::FULL)];
                slide
            })
            .collect();
        let mut added = None;
        self.edit_items(cx, |p| {
            p.items.insert(at, Item::new(id, name, slides));
            added = Some(at);
            Some(at)
        });
        added
    }

    /// Moves item `from` to position `to` in the service order. Refused for
    /// the live item's neighbours only in that the live slide moves with it.
    pub fn move_item(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let len = self.presentation.items.len();
        if from >= len || to >= len || from == to {
            return;
        }
        self.edit_items(cx, |p| {
            let item = p.items.remove(from);
            p.items.insert(to, item);
            None
        });
    }

    /// Removes item `index`. The live item can't be removed.
    pub fn remove_item(&mut self, index: usize, cx: &mut Context<Self>) {
        let live_item = self.live.read(cx).snapshot().cursor.map(|c| c.item);
        if live_item == Some(index) {
            self.message = Some("The live item can't be removed. Move off it first.".into());
            cx.notify();
            return;
        }
        if index >= self.presentation.items.len() {
            return;
        }
        self.edit_items(cx, |p| {
            p.items.remove(index);
            None
        });
    }

    fn next_item_id(&self) -> u64 {
        self.presentation
            .items
            .iter()
            .map(|i| i.id.0)
            .max()
            .unwrap_or(0)
            + 1
    }

    /// An edit to the service order. The live slide stays live: its item is
    /// found again by id after the change.
    fn edit_items(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Presentation) -> Option<usize>,
    ) {
        let snapshot = self.live.read(cx).snapshot();
        let live = snapshot
            .cursor
            .and_then(|c| Some((self.presentation.items.get(c.item)?.id, c.slide)));
        let before = self.presentation.clone();
        change(&mut self.presentation);
        let cursor = live.and_then(|(id, slide)| {
            let item = self.presentation.items.iter().position(|i| i.id == id)?;
            Some(Cursor::new(item, slide))
        });
        self.push_edit(before, cursor, cx);
    }

    /// An edit to a song's arrangement or words. `change` returns whether
    /// anything changed; `map` says where each old arrangement entry went
    /// (`None`: removed), so the live slide stays on the same part.
    fn edit_song(
        &mut self,
        item: usize,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Song) -> bool,
        map: impl Fn(usize) -> Option<usize>,
    ) {
        let snapshot = self.live.read(cx).snapshot();
        let Some(song) = song_mut(&mut self.presentation, item) else {
            return;
        };
        let live_here = snapshot.cursor.filter(|c| c.item == item);
        let old = live_here.and_then(|c| song.layout().get(c.slide).copied());
        let old_lines = usize::from(song.lines_per_slide);
        let before = self.presentation.clone();
        let song = song_mut(&mut self.presentation, item).expect("checked above");
        if !change(song) {
            return;
        }
        let cursor = old.map(|at| {
            let entries = song.arrangement.len();
            let entry = map(at.entry)
                .unwrap_or(at.entry)
                .min(entries.saturating_sub(1));
            let new_lines = usize::from(song.lines_per_slide).max(1);
            let part = song.arrangement[entry];
            let count = song.part_slides(part).len();
            let within = (at.within * old_lines / new_lines).min(count.saturating_sub(1));
            Cursor::new(item, song.entry_start(entry) + within)
        });
        self.presentation.items[item].rebuild();
        let cursor = cursor.or(snapshot.cursor.filter(|c| c.item != item));
        self.push_edit(before, cursor, cx);
    }

    /// Sends an edit to the engine, moving the live slide to `cursor`, or
    /// takes it back if the engine refuses.
    fn push_edit(&mut self, before: Presentation, cursor: Option<Cursor>, cx: &mut Context<Self>) {
        if self.presentation == before {
            return;
        }
        let presentation = self.presentation.clone();
        let command = match cursor {
            Some(cursor) => Command::UpdateAt(presentation, cursor),
            None => Command::Update(presentation),
        };
        match self.live.update(cx, |live, cx| live.try_apply(command, cx)) {
            Ok(()) => {
                self.dirty = true;
                self.edits += 1;
            }
            Err(error) => {
                self.presentation = before;
                self.message = Some(format!("Could not make that change: {error}"));
            }
        }
        cx.notify();
    }

    /// Throws away the recovery copy; used when the operator chooses not to
    /// keep unsaved changes on quit.
    pub fn discard_changes(&mut self) {
        self.dirty = false;
        self.drop_recovery();
    }

    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Presentation)) {
        let before = self.presentation.clone();
        change(&mut self.presentation);
        if self.presentation == before {
            return;
        }
        match self.push_to_live(cx) {
            Ok(()) => {
                self.dirty = true;
                self.edits += 1;
            }
            Err(error) => {
                self.presentation = before;
                self.message = Some(format!("Could not change the slide: {error}"));
            }
        }
        cx.notify();
    }

    fn push_to_live(&self, cx: &mut Context<Self>) -> Result<(), String> {
        let presentation = self.presentation.clone();
        self.live.update(cx, |live, cx| {
            live.try_apply(Command::Update(presentation), cx)
        })
    }

    fn switch_to(
        &mut self,
        presentation: Presentation,
        path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.can_switch(cx)?;
        let loaded = presentation.clone();
        self.live
            .update(cx, |live, cx| live.try_apply(Command::Load(loaded), cx))?;
        self.drop_recovery();
        self.presentation = presentation;
        self.path = path;
        self.closed = false;
        self.dirty = false;
        self.edits = 0;
        self.autosaved = 0;
        Ok(())
    }

    fn autosave(&mut self) {
        if self.closed || !self.dirty || self.edits == self.autosaved {
            return;
        }
        match recovery::autosave(
            &folders::recovery(),
            &self.presentation,
            self.path.as_deref(),
        ) {
            Ok(file) => {
                self.recovery_file = Some(file);
                self.autosaved = self.edits;
            }
            Err(error) => eprintln!("Autosave failed: {error}"),
        }
    }

    fn drop_recovery(&mut self) {
        if let Some(file) = self.recovery_file.take() {
            let _ = recovery::discard(&file);
        }
    }

    fn remember(&self, path: &Path, cx: &mut Context<Self>) {
        let path = path.to_path_buf();
        self.settings.update(cx, |settings, cx| {
            settings.update(|s| s.add_recent(&path), cx)
        });
    }
}

fn song_mut(presentation: &mut Presentation, item: usize) -> Option<&mut Song> {
    presentation.items.get_mut(item)?.song.as_mut()
}

fn slide_mut(presentation: &mut Presentation, cursor: Cursor) -> Option<&mut Slide> {
    presentation
        .items
        .get_mut(cursor.item)?
        .slides
        .get_mut(cursor.slide)
}

/// A presentation id that won't repeat in practice.
/// The library: presentations saved one per file to use again.
///
/// A run of show keeps its own copy of each presentation, so it opens on
/// any computer. Items made from the library keep its id: edits to their
/// name, tags, words and lines per slide are saved back to the library, and
/// opening a run of show brings in library changes made since. The
/// arrangement and backgrounds stay with the run of show.
impl Document {
    /// The library's presentations.
    pub fn library(&self) -> &[Entry] {
        &self.library
    }

    /// Reads the library folder again.
    pub fn reload_library(&mut self, cx: &mut Context<Self>) {
        self.library = library::list(&folders::library());
        self.templates = templates::list(&templates_folder());
        cx.notify();
    }

    /// The library's templates, by name.
    pub fn templates(&self) -> &[Template] {
        &self.templates
    }

    /// Saves `template` in the library (replacing one of the same name)
    /// and redoes every slide and song of the run of show made from it.
    pub fn save_template(&mut self, template: Template, cx: &mut Context<Self>) {
        if let Err(error) = templates::save(&templates_folder(), &template) {
            self.message = Some(format!("Could not save the template: {error}"));
            cx.notify();
            return;
        }
        self.templates = templates::list(&templates_folder());
        self.edit(cx, |p| {
            for item in &mut p.items {
                if let Some(song) = item.song.as_mut() {
                    if song
                        .template
                        .as_ref()
                        .is_some_and(|t| t.name == template.name)
                    {
                        song.template = Some(template.clone());
                        item.rebuild();
                    }
                    continue;
                }
                for slide in &mut item.slides {
                    if slide.template.as_deref() == Some(template.name.as_str()) {
                        *slide = template.apply(slide);
                    }
                }
            }
        });
    }

    /// Deletes a template from the library. Slides made from it keep
    /// their look.
    pub fn remove_template(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Err(error) = templates::remove(&templates_folder(), name) {
            self.message = Some(format!("Could not delete the template: {error}"));
        }
        self.templates = templates::list(&templates_folder());
        cx.notify();
    }

    /// Redoes the slide at `cursor` (or, with `all`, every slide of its
    /// item) in the template named `name`.
    pub fn use_template(&mut self, cursor: Cursor, name: &str, all: bool, cx: &mut Context<Self>) {
        let Some(template) = self.templates.iter().find(|t| t.name == name).cloned() else {
            return;
        };
        self.edit(cx, |p| {
            let Some(item) = p.items.get_mut(cursor.item) else {
                return;
            };
            if item.song.is_some() {
                return;
            }
            for (i, slide) in item.slides.iter_mut().enumerate() {
                if all || i == cursor.slide {
                    *slide = template.apply(slide);
                }
            }
        });
    }

    /// Makes every slide of song `item` in the template named `name`, or
    /// plain with `None`.
    pub fn set_song_template(&mut self, item: usize, name: Option<&str>, cx: &mut Context<Self>) {
        let template = name.and_then(|n| self.templates.iter().find(|t| t.name == n).cloned());
        self.edit(cx, |p| {
            if let Some(song) = song_mut(p, item) {
                song.template = template;
                p.items[item].rebuild();
            }
        });
    }

    /// Adds a copy of a library presentation after item `after` (or at the
    /// end) and returns where it went.
    pub fn add_from_library(
        &mut self,
        after: Option<usize>,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let mut item = match library::open(path) {
            Ok(item) => item,
            Err(error) => {
                self.message = Some(format!("Could not open that presentation: {error}"));
                cx.notify();
                return None;
            }
        };
        item.id = lucerna_core::ItemId(self.next_item_id());
        let at = after.map_or(self.presentation.items.len(), |i| {
            (i + 1).min(self.presentation.items.len())
        });
        let mut added = None;
        let name = item.name.clone();
        self.edit_items(cx, |p| {
            p.items.insert(at, item);
            added = Some(at);
            Some(at)
        });
        if added.is_some() {
            self.message = Some(format!("Added {name}"));
        }
        added
    }

    /// Whether item `index` is kept in step with a library presentation.
    pub fn in_library(&self, index: usize) -> bool {
        self.presentation
            .items
            .get(index)
            .is_some_and(|item| item.library_id.is_some())
    }

    /// Saves item `index` to the library: a new library presentation if it
    /// has none yet, otherwise its name, tags, words and lines per slide go
    /// to the one it came from.
    pub fn save_to_library(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(item) = self.presentation.items.get(index) else {
            return;
        };
        let folder = folders::library();
        let mut item = item.clone();
        let new = item.library_id.is_none();
        if new {
            let id = format!("{:016x}", new_id());
            item.library_id = Some(id.clone());
            let before = self.presentation.clone();
            self.presentation.items[index].library_id = Some(id);
            let cursor = self.live.read(cx).snapshot().cursor;
            self.push_edit(before, cursor, cx);
        }
        let to_save = match item
            .library_id
            .as_deref()
            .and_then(|id| library::find(&folder, id))
        {
            Some(mut stored) => {
                stored.name = item.name.clone();
                stored.tags = item.tags.clone();
                copy_words(&item, &mut stored);
                stored
            }
            None => item,
        };
        match library::save(&folder, &to_save) {
            Ok(_) => {
                if new {
                    self.message = Some(format!("Saved {} to the library", to_save.name));
                }
            }
            Err(error) => {
                self.message = Some(format!("Could not save to the library: {error}"));
            }
        }
        self.library = library::list(&folder);
        cx.notify();
    }

    /// Sets item `index`'s tags from words separated by commas.
    pub fn set_tags(&mut self, index: usize, text: &str, cx: &mut Context<Self>) {
        let Some(item) = self.presentation.items.get(index) else {
            return;
        };
        let tags: Vec<String> = text
            .split(',')
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        if tags == item.tags {
            return;
        }
        let before = self.presentation.clone();
        self.presentation.items[index].tags = tags;
        let cursor = self.live.read(cx).snapshot().cursor;
        self.push_edit(before, cursor, cx);
    }

    /// Sets the tags of the library presentation in file `path`, from words
    /// separated by commas, and of every item in the run of show made from
    /// it.
    pub fn set_library_tags(&mut self, path: &Path, text: &str, cx: &mut Context<Self>) {
        let tags: Vec<String> = text
            .split(',')
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let mut stored = match library::open(path) {
            Ok(item) => item,
            Err(error) => {
                self.message = Some(format!("Could not open that presentation: {error}"));
                cx.notify();
                return;
            }
        };
        if stored.tags == tags {
            return;
        }
        stored.tags = tags.clone();
        let folder = folders::library();
        if let Err(error) = library::save(&folder, &stored) {
            self.message = Some(format!("Could not save to the library: {error}"));
        }
        self.library = library::list(&folder);
        let id = stored.library_id.clone();
        if id.is_some()
            && self
                .presentation
                .items
                .iter()
                .any(|i| i.library_id == id && i.tags != tags)
        {
            let before = self.presentation.clone();
            for item in &mut self.presentation.items {
                if item.library_id == id {
                    item.tags = tags.clone();
                }
            }
            let cursor = self.live.read(cx).snapshot().cursor;
            self.push_edit(before, cursor, cx);
        }
        cx.notify();
    }

    /// Brings library changes into an opened run of show.
    fn with_library_words(&self, mut presentation: Presentation) -> Presentation {
        let folder = folders::library();
        for item in &mut presentation.items {
            let Some(stored) = item
                .library_id
                .as_deref()
                .and_then(|id| library::find(&folder, id))
            else {
                continue;
            };
            item.name = stored.name.clone();
            item.tags = stored.tags.clone();
            copy_words(&stored, item);
        }
        presentation
    }
}

/// Copies the words (and for songs, lines per slide) from one presentation
/// to another of the same kind, keeping the target's arrangement by part
/// name and its backgrounds.
fn copy_words(from: &Item, to: &mut Item) {
    match (&from.song, &mut to.song) {
        (Some(from_song), Some(to_song)) => {
            to_song.set_text(&from_song.to_text());
            to_song.set_lines_per_slide(from_song.lines_per_slide);
            to.rebuild();
        }
        (None, None) => to.set_slides_text(&from.slides_text()),
        _ => {}
    }
}

fn new_id() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
}

/// Where templates are kept: a Templates folder in the library.
fn templates_folder() -> PathBuf {
    folders::library().join("Templates")
}
