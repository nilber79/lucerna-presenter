//! The presentation being worked on: its file, unsaved changes, autosave.
//!
//! Edits go to this copy and, through [`Command::Update`], straight to the
//! engine, so a change to the live slide shows at once.

use crate::language::{t, tf};
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui::{AppContext, Context, Entity, Task};
use lucerna_core::{
    Command, Cursor, Element, ElementKind, Item, ItemId, MediaRef, Picture, PictureFit, PlanLink,
    Presentation, Rect, Slide, Song, Template, Timing,
};
use lucerna_storage::{
    library::{self, Entry},
    recovery::{self, Recovered},
    settings::Right,
    shows::{self, ShowEntry},
    templates,
};

use crate::{folders, live::Live, settings::AppSettings};

/// How often the app looks for changes to save.
const AUTOSAVE_INTERVAL: Duration = Duration::from_millis(1000);

/// How many older copies of each run of show are kept.
const BACKUPS: usize = 20;

/// What is on the bench: one thing of the library, edited on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bench {
    /// A song or presentation.
    Presentation,
    /// The template with this name.
    Template(String),
    /// The output layout with this name.
    Layout(String),
    /// The overlay with this name.
    Overlay(String),
}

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
    /// The edits at the last look: saving waits until typing pauses.
    seen: u64,
    /// Whether this file's older version was put aside since it was opened.
    backed_up: bool,
    /// Every run of show, as last read from the folder.
    shows: Vec<ShowEntry>,
    recovery_file: Option<PathBuf>,
    message: Option<Said>,
    /// Takes the message away once it was there long enough to read.
    _clear: Option<Task<()>>,
    /// No presentation is open: the operator closed it.
    closed: bool,
    /// It holds one thing from the library being edited on its own, not a
    /// run of show: saving puts it back there.
    bench: Option<Bench>,
    /// The library's presentations, as last read from its folder.
    library: Vec<Entry>,
    /// The library's templates, as last read from its folder.
    templates: Vec<Template>,
    _autosave: Task<()>,
}

/// Something told to the operator.
struct Said {
    text: String,
    /// Whether it is already due to go away.
    timed: bool,
}

fn said(text: String) -> Option<Said> {
    (!text.is_empty()).then_some(Said { text, timed: false })
}

/// How long a message stays: time to notice it, and to read it.
fn reading_time(text: &str) -> Duration {
    Duration::from_millis((6000 + 100 * text.chars().count() as u64).min(30_000))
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
                if this.update(cx, |this, cx| this.autosave(cx)).is_err() {
                    break;
                }
            }
        });
        cx.observe_self(Self::time_message).detach();
        Document {
            live,
            settings,
            presentation,
            path: None,
            dirty: false,
            edits: 0,
            autosaved: 0,
            seen: 0,
            backed_up: false,
            shows: Vec::new(),
            recovery_file: None,
            message: None,
            _clear: None,
            closed: false,
            bench: None,
            library: library::list(&folders::library()),
            templates: templates::list(&templates_folder()),
            _autosave: autosave,
        }
    }

    /// A document for editing one thing of the library, away from the
    /// screens.
    pub fn for_bench(settings: Entity<AppSettings>, cx: &mut Context<Self>) -> Self {
        let empty = Presentation::new(new_id(), "Library", Vec::new());
        let live = cx.new(|_| Live::new(empty.clone()));
        let mut bench = Self::new(live, settings, empty, cx);
        bench.bench = Some(Bench::Presentation);
        bench.closed = true;
        bench
    }

    /// Puts something on the bench.
    pub fn take_up(&mut self, item: Item, bench: Bench, cx: &mut Context<Self>) {
        self.flush(cx);
        self.closed = false;
        self.bench = Some(bench);
        self.presentation = Presentation::new(new_id(), "Library", vec![item]);
        self.reset_counts();
        let _ = self.push_to_live(cx);
        cx.notify();
    }

    /// Marks a new thing on the bench as not saved yet, so it is.
    pub fn touch(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        self.edits += 1;
        self.flush(cx);
    }

    /// Takes over the templates another document listed.
    pub fn set_templates(&mut self, templates: Vec<Template>) {
        self.templates = templates;
    }

    /// What is on the bench, if this is it.
    pub fn bench(&self) -> Option<&Bench> {
        self.bench.as_ref()
    }

    /// Follows a new name of the template, layout or overlay on the bench,
    /// so that it is saved there from now on.
    pub fn bench_renamed(&mut self, to: &str, cx: &mut Context<Self>) {
        if let Some(Bench::Template(name) | Bench::Layout(name) | Bench::Overlay(name)) =
            &mut self.bench
        {
            *name = to.to_string();
        }
        self.templates = templates::list(&templates_folder());
        cx.notify();
    }

    /// Tells the operator something, at the bottom of Present.
    pub fn tell(&mut self, message: String, cx: &mut Context<Self>) {
        self.message = said(message);
        cx.notify();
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

    /// Closes the run of show, saving it first. The screens clear.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.flush(cx);
        let name = self.display_name();
        self.live.update(cx, |live, cx| {
            live.apply(Command::Blank(false), cx);
            live.apply(Command::End, cx);
            live.apply(Command::Unload, cx);
        });
        self.presentation = Presentation::new(new_id(), "Untitled", Vec::new());
        self.path = None;
        self.reset_counts();
        self.closed = true;
        self.message = said(tf("Closed {name}", &[&name]));
        cx.notify();
    }

    fn reset_counts(&mut self) {
        self.dirty = false;
        self.edits = 0;
        self.autosaved = 0;
        self.seen = 0;
        self.backed_up = false;
    }

    /// Saves now if anything changed, giving a new run of show its file.
    /// If that fails, a recovery copy is kept and the change stays marked.
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        if self.closed || !self.dirty {
            return;
        }
        if let Some(bench) = &self.bench {
            if let Some(item) = self.presentation.items.first() {
                let design = |name: &str| Template::from_slide(name, &item.slides[0]);
                let saved = match bench {
                    Bench::Presentation => library::save(&folders::library(), item).map(|_| ()),
                    Bench::Template(name) => {
                        templates::save(&templates_folder(), &design(name)).map(|_| ())
                    }
                    Bench::Layout(name) => crate::layouts::save(&design(name), cx),
                    Bench::Overlay(name) => {
                        let saved = crate::overlays::save(&design(name), cx);
                        self.overlay_changed(&name.clone(), cx);
                        saved
                    }
                };
                match saved {
                    Ok(()) => {
                        self.dirty = false;
                        self.autosaved = self.edits;
                    }
                    Err(error) => {
                        self.message =
                            said(tf("Could not save to the library: {error}", &[&error]));
                    }
                }
            }
            self.library = library::list(&folders::library());
            self.templates = templates::list(&templates_folder());
            cx.notify();
            return;
        }
        let path = self.path.clone().unwrap_or_else(|| {
            shows::free_path(&folders::presentations(), &self.presentation.name)
        });
        if !self.backed_up && path.exists() {
            let stamp = jiff::Zoned::now().strftime("%Y-%m-%d %H%M%S").to_string();
            if let Err(error) = shows::back_up(&path, &folders::backups(), &stamp, BACKUPS) {
                eprintln!("Backup failed: {error}");
            }
            self.backed_up = true;
        }
        match lucerna_storage::save(&path, &self.presentation) {
            Ok(()) => {
                let new = self.path.is_none();
                self.path = Some(path.clone());
                self.dirty = false;
                self.autosaved = self.edits;
                self.drop_recovery();
                if new {
                    self.remember(&path, cx);
                    self.reload_shows(cx);
                }
            }
            Err(error) => {
                self.message = said(tf("Could not save: {error}", &[&error]));
                self.keep_recovery();
            }
        }
        cx.notify();
    }

    /// Notes that the design of an overlay changed, which may be on the
    /// screens.
    fn overlay_changed(&self, name: &str, cx: &mut Context<Self>) {
        let id = self
            .settings
            .read(cx)
            .get()
            .overlays
            .iter()
            .find(|o| o.name == name)
            .map(|o| o.id);
        if let Some(id) = id {
            let kind = lucerna_core::OverlayKind::Design;
            crate::messages::refresh(&self.live, &self.settings, kind, id, cx);
        }
    }

    /// Every run of show, as last read.
    pub fn shows(&self) -> &[ShowEntry] {
        &self.shows
    }

    /// Reads the runs of show again, without holding up the screen.
    pub fn reload_shows(&mut self, cx: &mut Context<Self>) {
        let recent = self.settings.read(cx).get().recent.clone();
        let read = cx
            .background_executor()
            .spawn(async move { shows::list(&folders::presentations(), &recent) });
        cx.spawn(async move |this, cx| {
            let list = read.await;
            let _ = this.update(cx, |this, cx| {
                this.shows = list;
                cx.notify();
            });
        })
        .detach();
    }

    /// Gives the run of show in `path` a new name: its file is renamed.
    pub fn rename_show(&mut self, path: &Path, name: &str, cx: &mut Context<Self>) {
        if !self.may_change(cx) {
            return;
        }
        let stem = shows::file_stem(name);
        if name.trim().is_empty() || path.file_stem().is_some_and(|s| s == stem.as_str()) {
            return;
        }
        let open = self.path.as_deref() == Some(path);
        if open {
            self.flush(cx);
        }
        let to = shows::free_path(path.parent().unwrap_or(Path::new("")), &stem);
        match std::fs::rename(path, &to) {
            Ok(()) => {
                if open {
                    self.path = Some(to.clone());
                    self.presentation.name = stem;
                    let _ = self.push_to_live(cx);
                }
                let from = path.to_path_buf();
                self.settings.update(cx, |s, cx| {
                    s.update(
                        |s| {
                            for p in s.recent.iter_mut().filter(|p| **p == from) {
                                *p = to.clone();
                            }
                        },
                        cx,
                    )
                });
            }
            Err(error) => self.message = said(tf("Could not rename it: {error}", &[&error])),
        }
        self.reload_shows(cx);
        cx.notify();
    }

    /// Changes something of the run of show in `path` (its date or tags),
    /// whether or not it is the open one.
    pub fn edit_show(
        &mut self,
        path: &Path,
        change: impl FnOnce(&mut Presentation),
        cx: &mut Context<Self>,
    ) {
        if !self.may_change(cx) {
            return;
        }
        if self.path.as_deref() == Some(path) {
            self.edit(cx, change);
            self.flush(cx);
        } else {
            let result = lucerna_storage::open(path).and_then(|mut show| {
                change(&mut show);
                lucerna_storage::save(path, &show)
            });
            if let Err(error) = result {
                self.message = said(tf("Could not change it: {error}", &[&error]));
            }
        }
        self.reload_shows(cx);
        cx.notify();
    }

    /// Makes a copy of the run of show in `path` and returns its file.
    pub fn copy_show(&mut self, path: &Path, cx: &mut Context<Self>) -> Option<PathBuf> {
        if !self.may_change(cx) {
            return None;
        }
        if self.path.as_deref() == Some(path) {
            self.flush(cx);
        }
        let name = path.file_stem()?.to_string_lossy().into_owned();
        let to = shows::free_path(
            path.parent().unwrap_or(Path::new("")),
            &tf("{name} copy", &[&name]),
        );
        let result = lucerna_storage::open(path).and_then(|mut show| {
            show.id = lucerna_core::PresentationId(new_id());
            show.date = None;
            lucerna_storage::save(&to, &show)
        });
        self.reload_shows(cx);
        match result {
            Ok(()) => Some(to),
            Err(error) => {
                self.message = said(tf("Could not copy it: {error}", &[&error]));
                cx.notify();
                None
            }
        }
    }

    /// Deletes the run of show in `path` (its file goes to Lucerna's
    /// Deleted folder). The open one can't be deleted.
    pub fn delete_show(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !self.may_change(cx) {
            return;
        }
        if self.path.as_deref() == Some(path) {
            self.message = said(t("That run of show is open. Open another one first.").into());
        } else if let Err(error) = shows::discard(path, &folders::deleted()) {
            self.message = said(tf("Could not delete it: {error}", &[&error]));
        } else {
            let gone = path.to_path_buf();
            self.settings.update(cx, |s, cx| {
                s.update(|s| s.recent.retain(|p| *p != gone), cx)
            });
            self.message = said(t("Deleted. A copy is in Lucerna's Deleted folder.").into());
        }
        self.reload_shows(cx);
        cx.notify();
    }

    /// The app's settings.
    pub fn settings(&self) -> &Entity<AppSettings> {
        &self.settings
    }

    /// Takes the message away.
    pub fn hush(&mut self, cx: &mut Context<Self>) {
        self.message = None;
        cx.notify();
    }

    /// Lets a new message go by itself after a while.
    fn time_message(&mut self, cx: &mut Context<Self>) {
        let Some(said) = self.message.as_mut().filter(|said| !said.timed) else {
            return;
        };
        said.timed = true;
        let stays = reading_time(&said.text);
        self._clear = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(stays).await;
            let _ = this.update(cx, |this, cx| this.hush(cx));
        }));
    }

    /// The last thing to tell the operator, for a while after it was said.
    pub fn message(&self) -> Option<&str> {
        self.message.as_ref().map(|said| said.text.as_str())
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

    /// Replaces the presentation with a new, untitled one.
    pub fn start_new(&mut self, cx: &mut Context<Self>) {
        if !self.may_change(cx) {
            return;
        }
        let presentation = Presentation::new(new_id(), "New run of show", Vec::new());
        if self.switch_to(presentation, None, cx).is_ok() {
            // It gets its file at once, so it is in every list.
            self.dirty = true;
            self.flush(cx);
        }
        cx.notify();
    }

    /// Replaces the presentation with a new one that has these rows, made
    /// from a plan in another program. Says whether it did.
    pub fn start_with(
        &mut self,
        name: &str,
        date: Option<String>,
        plan: PlanLink,
        items: Vec<Item>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.may_change(cx) {
            return false;
        }
        let mut presentation = Presentation::new(new_id(), name, items);
        presentation.date = date;
        presentation.plan = Some(plan);
        let done = self.switch_to(presentation, None, cx).is_ok();
        if done {
            self.library = library::list(&folders::library());
            self.dirty = true;
            self.flush(cx);
        }
        cx.notify();
        done
    }

    /// Replaces the rows with `items`, some of which are the ones there
    /// are. What is on the screens has to stay in it.
    pub fn set_items(&mut self, items: Vec<Item>, cx: &mut Context<Self>) -> bool {
        let live = self.live.read(cx).snapshot().cursor;
        let live = live.and_then(|c| Some(self.presentation.items.get(c.item)?.id));
        if live.is_some_and(|id| !items.iter().any(|i| i.id == id)) {
            self.message = said(
                t(
                    "What is on the screens isn\u{2019}t in the plan any more. Clear the slide \
                   first, then update.",
                )
                .into(),
            );
            cx.notify();
            return false;
        }
        self.library = library::list(&folders::library());
        self.edit_items(cx, |p| {
            p.items = items;
            None
        });
        true
    }

    /// Opens a saved presentation.
    pub fn open(&mut self, path: &Path, cx: &mut Context<Self>) {
        let result = lucerna_storage::open(path)
            .map_err(|error| error.to_string())
            .and_then(|presentation| {
                let missing = lucerna_storage::missing_media(&presentation);
                let presentation = self.with_library_words(presentation, Some(path));
                self.switch_to(presentation, Some(path.to_path_buf()), cx)?;
                Ok(missing)
            });
        self.message = said(match result {
            Ok(missing) => {
                self.remember(path, cx);
                if missing.is_empty() {
                    String::new()
                } else {
                    let names: Vec<String> = missing
                        .iter()
                        .map(|path| crate::background_bar::media_name(path))
                        .collect();
                    let names = names.join(", ");
                    match missing.len() {
                        1 => tf("Opened, but a media file is missing: {}", &[&names]),
                        n => tf("Opened, but {} media files are missing: {}", &[&n, &names]),
                    }
                }
            }
            Err(error) => tf("Could not open {}: {error}", &[&path.display(), &error]),
        });
        cx.notify();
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
                self.backed_up = false;
                self.drop_recovery();
                self.message = None;
                self.remember(&path, cx);
                self.reload_shows(cx);
                true
            }
            Err(error) => {
                self.message = said(tf("Could not save: {error}", &[&error]));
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
                self.edits = 1;
                self.message = said(t("Restored unsaved changes.").into());
            }
            Err(error) => self.message = said(error),
        }
        cx.notify();
    }

    /// Slides that show the web page at `from` show the one at `to`. Says
    /// whether there were any.
    pub fn move_web_page(&mut self, from: &str, to: &str, cx: &mut Context<Self>) -> bool {
        let before = self.edits;
        self.edit(cx, |p| {
            for item in &mut p.items {
                let song = item.song.as_mut().map(|s| &mut s.background);
                let slides = item.slides.iter_mut().map(|s| &mut s.background);
                for media in song.into_iter().chain(slides).flatten() {
                    if media.path == from {
                        media.path = to.to_string();
                    }
                }
            }
        });
        self.edits != before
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

    /// Replaces the slide at `cursor` with `slide` as changed in the
    /// designer. A song takes over its look for every slide and its words
    /// for the part.
    pub fn set_slide(&mut self, cursor: Cursor, slide: Slide, cx: &mut Context<Self>) {
        if song_mut(&mut self.presentation, cursor.item).is_some() {
            self.edit_song(
                cursor.item,
                cx,
                |song| {
                    let before = song.clone();
                    song.set_slide(cursor.slide, &slide);
                    *song != before
                },
                Some,
            );
            return;
        }
        self.edit(cx, |p| {
            if let Some(old) = slide_mut(p, cursor) {
                *old = slide;
            }
        });
    }

    /// Changes item `index`, keeping the live slide on the same number or
    /// the last one left.
    fn edit_item(&mut self, index: usize, cx: &mut Context<Self>, change: impl FnOnce(&mut Item)) {
        let cursor = self.live.read(cx).snapshot().cursor;
        let before = self.presentation.clone();
        let Some(item) = self.presentation.items.get_mut(index) else {
            return;
        };
        change(item);
        let last = item.slides.len().saturating_sub(1);
        let cursor = cursor.map(|c| {
            if c.item == index {
                Cursor::new(index, c.slide.min(last))
            } else {
                c
            }
        });
        self.push_edit(before, cursor, cx);
    }

    /// Puts an earlier version of item `index` back.
    pub fn set_item(&mut self, index: usize, item: Item, cx: &mut Context<Self>) {
        self.edit_item(index, cx, |old| *old = item);
    }

    /// Adds a slide after the one at `at`: a copy of it, or an empty one
    /// that looks the same.
    pub fn add_slide(&mut self, at: Cursor, copy: bool, cx: &mut Context<Self>) {
        self.edit_item(at.item, cx, |item| {
            let Some(mut slide) = item.slides.get(at.slide).cloned() else {
                return;
            };
            if !copy {
                slide.stage_notes.clear();
                slide.cue = lucerna_core::Cue::default();
                slide.background = slide.background.filter(|b| b.looping);
                for element in &mut slide.elements {
                    let keeps = matches!(element.slot, Some(lucerna_core::Slot::Design));
                    if let Some(text) = element.text_box_mut()
                        && !keeps
                    {
                        text.runs.clear();
                        text.tidy();
                    }
                }
            }
            item.slides.insert(at.slide + 1, slide);
            number_slides(item);
        });
    }

    /// Deletes a slide; the last one stays.
    pub fn delete_slide(&mut self, at: Cursor, cx: &mut Context<Self>) {
        self.edit_item(at.item, cx, |item| {
            if item.slides.len() > 1 && at.slide < item.slides.len() {
                item.slides.remove(at.slide);
                number_slides(item);
            }
        });
    }

    /// Moves a slide within its presentation.
    pub fn move_slide(&mut self, item: usize, from: usize, to: usize, cx: &mut Context<Self>) {
        self.edit_item(item, cx, |item| {
            if from < item.slides.len() && to < item.slides.len() {
                let slide = item.slides.remove(from);
                item.slides.insert(to, slide);
                number_slides(item);
            }
        });
    }

    /// Adds an empty verse to a song.
    pub fn song_add_part(&mut self, item: usize, cx: &mut Context<Self>) {
        self.edit_song(
            item,
            cx,
            |song| {
                let number = (1..)
                    .find(|n| {
                        let name = tf("Verse {n}", &[&n]);
                        song.parts.iter().all(|p| p.name != name)
                    })
                    .unwrap_or(1);
                song.parts.push(lucerna_core::SongPart::new(
                    tf("Verse {number}", &[&number]),
                    "",
                ));
                song.arrangement.push(song.parts.len() - 1);
                true
            },
            Some,
        );
    }

    /// Changes a song's details or kept arrangements.
    pub fn change_song(
        &mut self,
        item: usize,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Song),
    ) {
        self.edit_song(
            item,
            cx,
            |song| {
                let before = song.clone();
                change(song);
                *song != before
            },
            Some,
        );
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

    /// Replaces a song's words as [`Self::song_set_text`] does, with the
    /// chords the text has.
    pub fn song_set_chart(&mut self, item: usize, text: &str, cx: &mut Context<Self>) {
        self.edit_song(item, cx, |song| song.set_chart(text), Some);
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

    /// Renames a row of the run of show. One that is kept in the library is
    /// that presentation, so it gets the name there too.
    pub fn rename_row(&mut self, index: usize, name: &str, cx: &mut Context<Self>) {
        let kept = self
            .presentation
            .items
            .get(index)
            .and_then(|i| i.library_id.clone());
        let entry = kept.and_then(|id| {
            let mut library = library::list(&folders::library()).into_iter();
            library.find(|e| e.library_id == id)
        });
        match entry {
            Some(entry) => self.rename_in_library(&entry.path, name.trim(), cx),
            None => self.rename_item(index, name, cx),
        }
    }

    /// Sets what Next does at the action or playlist in row `index`.
    pub fn set_reach(&mut self, index: usize, reach: lucerna_core::Reach, cx: &mut Context<Self>) {
        self.edit(cx, |p| {
            if let Some(item) = p.items.get_mut(index) {
                item.reach = reach;
            }
        });
    }

    /// Sets how long an item's slides take to fade in, in milliseconds;
    /// `None` is each output's own.
    pub fn set_item_fade(&mut self, item: usize, fade: Option<u32>, cx: &mut Context<Self>) {
        self.edit(cx, |p| {
            if let Some(item) = p.items.get_mut(item) {
                item.fade_ms = fade;
            }
        });
    }

    /// Changes when the slides of item `id` come on along with a
    /// recording. Without anything left of it, there is no timing.
    pub fn change_timing(
        &mut self,
        id: ItemId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Timing),
    ) {
        self.edit(cx, |p| {
            if let Some(item) = p.items.iter_mut().find(|i| i.id == id) {
                let mut timing = item.timing.take().unwrap_or_default();
                change(&mut timing);
                item.timing = (timing != Timing::default()).then_some(timing);
            }
        });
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
        let mut item = Item::song(self.next_item_id(), name, song);
        let font = self.new_text_font(cx);
        crate::new_font::on_item(&mut item, font.as_deref());
        let mut added = None;
        self.edit_items(cx, |p| {
            p.items.insert(at, item);
            added = Some(at);
            Some(at)
        });
        added
    }

    /// Adds a row without slides (a heading, an action or a playlist), or
    /// any ready-made item, after item `after`.
    pub fn add_item(
        &mut self,
        after: Option<usize>,
        mut item: Item,
        cx: &mut Context<Self>,
    ) -> usize {
        let at = after.map_or(self.presentation.items.len(), |i| {
            (i + 1).min(self.presentation.items.len())
        });
        item.id = lucerna_core::ItemId(self.next_item_id());
        self.edit_items(cx, |p| {
            p.items.insert(at, item);
            Some(at)
        });
        at
    }

    /// The font new text starts with, if one is chosen.
    pub fn new_text_font(&self, cx: &gpui::App) -> Option<String> {
        crate::new_font::chosen(&self.settings, cx)
    }

    /// Adds an item of plain text slides after item `after`.
    pub fn add_slides(&mut self, after: Option<usize>, cx: &mut Context<Self>) -> Option<usize> {
        let at = after.map_or(self.presentation.items.len(), |i| {
            (i + 1).min(self.presentation.items.len())
        });
        let slides = vec![Slide::text(1, "")];
        let mut item = Item::new(self.next_item_id(), t("New presentation"), slides);
        let font = self.new_text_font(cx);
        crate::new_font::on_item(&mut item, font.as_deref());
        let mut added = None;
        self.edit_items(cx, |p| {
            p.items.insert(at, item);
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

    /// Removes item `index`. The live item can't be removed; see
    /// [`crate::operator::OperatorWindow::remove_row`], which lets go of one
    /// that nobody sees.
    pub fn remove_item(&mut self, index: usize, cx: &mut Context<Self>) {
        let live_item = self.live.read(cx).snapshot().cursor.map(|c| c.item);
        if live_item == Some(index) {
            self.message =
                said(t("This is on the screens. Clear the slide first, then remove it.").into());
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
        // Past the last words is the slide with only the credits.
        let on_credits = live_here.is_some_and(|c| c.slide == song.layout().len());
        let old_lines = usize::from(song.lines_per_slide);
        let before = self.presentation.clone();
        let song = song_mut(&mut self.presentation, item).expect("checked above");
        if !change(song) {
            return;
        }
        let credits = song.credits_slide().unwrap_or(song.layout().len() - 1);
        let on_credits = on_credits.then(|| Cursor::new(item, credits));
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
        let cursor = cursor
            .or(on_credits)
            .or(snapshot.cursor.filter(|c| c.item != item));
        self.push_edit(before, cursor, cx);
    }

    /// Sends an edit to the engine, moving the live slide to `cursor`, or
    /// takes it back if the engine refuses.
    fn push_edit(&mut self, before: Presentation, cursor: Option<Cursor>, cx: &mut Context<Self>) {
        if self.presentation == before {
            return;
        }
        if !self.may_change(cx) {
            self.presentation = before;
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
                self.message = said(tf("Could not make that change: {error}", &[&error]));
            }
        }
        cx.notify();
    }

    /// Whether the profile in use may change what is open. Says so if not.
    pub fn may_change(&mut self, cx: &mut Context<Self>) -> bool {
        let right = match self.bench {
            Some(Bench::Layout(_)) => Right::Outputs,
            _ => Right::Slides,
        };
        let may = self.settings.read(cx).get().may(right);
        if !may {
            self.tell(
                t("This profile can\u{2019}t change the run of show or the library.").into(),
                cx,
            );
        }
        may
    }

    /// Changes the run of show; the live slide keeps its place.
    pub fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Presentation)) {
        if self.may_change(cx) {
            self.take_over(cx, change);
        }
    }

    /// As [`Document::edit`], for what comes by itself: changes from the
    /// library or another computer.
    fn take_over(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Presentation)) {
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
                self.message = said(tf("Could not change the slide: {error}", &[&error]));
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
        self.flush(cx);
        // A failed save left a recovery copy: it stays for the next start.
        let unsaved = self.dirty;
        let loaded = presentation.clone();
        self.live
            .update(cx, |live, cx| live.try_apply(Command::Load(loaded), cx))?;
        if unsaved {
            self.recovery_file = None;
        } else {
            self.drop_recovery();
        }
        self.presentation = presentation;
        self.path = path;
        self.closed = false;
        self.reset_counts();
        Ok(())
    }

    /// Saves once a change has settled, so a word being typed isn't saved
    /// letter by letter.
    fn autosave(&mut self, cx: &mut Context<Self>) {
        if self.closed || !self.dirty || self.edits == self.autosaved {
            return;
        }
        if self.edits != self.seen {
            self.seen = self.edits;
            return;
        }
        self.flush(cx);
        // A failed save waits for the next change.
        self.autosaved = self.edits;
    }

    fn keep_recovery(&mut self) {
        match recovery::autosave(
            &folders::recovery(),
            &self.presentation,
            self.path.as_deref(),
        ) {
            Ok(file) => {
                self.recovery_file = Some(file);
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

/// Numbers a presentation's slides from 1 again.
fn number_slides(item: &mut Item) {
    for (n, slide) in item.slides.iter_mut().enumerate() {
        slide.id = lucerna_core::SlideId(n as u64 + 1);
    }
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
            self.message = said(tf("Could not save the template: {error}", &[&error]));
            cx.notify();
            return;
        }
        self.templates = templates::list(&templates_folder());
        self.edit(cx, |p| restyle(p, &template));
    }

    /// Gives a template another name, also in the open run of show.
    pub fn rename_template(&mut self, from: &str, to: &str, cx: &mut Context<Self>) {
        let Some(mut template) = self.templates.iter().find(|t| t.name == from).cloned() else {
            return;
        };
        template.name = to.to_string();
        if let Err(error) = templates::rename(&templates_folder(), from, &template) {
            self.message = said(tf("Could not rename the template: {error}", &[&error]));
            cx.notify();
            return;
        }
        self.templates = templates::list(&templates_folder());
        self.edit(cx, |p| {
            for item in &mut p.items {
                if let Some(song) = item.song.as_mut()
                    && follow_template(song, from, &template)
                {
                    item.rebuild();
                }
                for slide in &mut item.slides {
                    if slide.template.as_deref() == Some(from) {
                        slide.template = Some(to.to_string());
                    }
                }
            }
        });
    }

    /// Deletes a template from the library. Slides made from it keep
    /// their look.
    pub fn remove_template(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Err(error) = templates::remove(&templates_folder(), name) {
            self.message = said(tf("Could not delete the template: {error}", &[&error]));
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
        let templates = self.templates.clone();
        self.edit(cx, |p| {
            let Some(item) = p.items.get_mut(cursor.item) else {
                return;
            };
            if item.song.is_some() {
                return;
            }
            for (i, slide) in item.slides.iter_mut().enumerate() {
                if all || i == cursor.slide {
                    let old = templates
                        .iter()
                        .find(|t| t.name != name && Some(&t.name) == slide.template.as_ref());
                    *slide = match old {
                        Some(old) => template.replace(old, slide),
                        None => template.apply(slide),
                    };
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

    /// Makes the slide with the credits of song `item` in the template named
    /// `name`, or like the rest of the song with `None`.
    pub fn set_credits_template(
        &mut self,
        item: usize,
        name: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let template = name.and_then(|n| self.templates.iter().find(|t| t.name == n).cloned());
        self.edit(cx, |p| {
            if let Some(song) = song_mut(p, item) {
                song.credits_template = template;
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
                self.message = said(tf("Could not open that presentation: {error}", &[&error]));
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
            self.message = said(tf("Added {name}", &[&name]));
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
        if !self.may_change(cx) {
            return;
        }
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
                if item.song.is_some() {
                    copy_words(&item, &mut stored);
                } else {
                    stored.slides = item.slides.clone();
                }
                // Times are for these slides in this order.
                if item.slides.len() == stored.slides.len() {
                    stored.timing = item.timing.clone();
                }
                stored
            }
            None => item,
        };
        match library::save(&folder, &to_save) {
            Ok(_) => {
                if new {
                    self.message = None;
                }
            }
            Err(error) => {
                self.message = said(tf("Could not save to the library: {error}", &[&error]));
            }
        }
        self.library = library::list(&folder);
        cx.notify();
    }

    /// Takes over what changed in the library, in every item of the open
    /// run of show that came from it or, when `template` changed, is made
    /// from that.
    pub fn follow_library(&mut self, template: Option<&str>, cx: &mut Context<Self>) {
        self.library = library::list(&folders::library());
        self.templates = templates::list(&templates_folder());
        let mut fresh = self.with_library_words(self.presentation.clone(), None);
        if let Some(template) = self
            .templates
            .iter()
            .find(|t| Some(t.name.as_str()) == template)
        {
            restyle(&mut fresh, template);
        }
        self.take_over(cx, |p| *p = fresh);
        cx.notify();
    }

    /// Replaces presentations in the library with `items`, and rows of the
    /// open run of show that aren't in the library with `rows`.
    pub fn put_back(&mut self, items: &[Item], rows: &[Item], cx: &mut Context<Self>) -> bool {
        let folder = folders::library();
        for item in items {
            if let Err(error) = library::save(&folder, item) {
                self.message = said(tf("Could not save {}: {error}", &[&item.name, &error]));
                self.follow_library(None, cx);
                return false;
            }
        }
        if !rows.is_empty() {
            self.edit(cx, |p| {
                for row in rows {
                    if let Some(item) = p.items.iter_mut().find(|i| i.id == row.id) {
                        *item = row.clone();
                    }
                }
            });
        }
        self.follow_library(None, cx);
        true
    }

    /// Copies a presentation in the library. Gives the file of the copy.
    pub fn copy_in_library(&mut self, path: &Path, cx: &mut Context<Self>) -> Option<PathBuf> {
        if !self.may_change(cx) {
            return None;
        }
        let folder = folders::library();
        let id = format!("{:016x}", new_id());
        let result = library::open(path).and_then(|mut item| {
            let taken = |name: &str| self.library.iter().any(|e| e.name == name);
            let wanted = tf("{name} copy", &[&item.name]);
            item.name = crate::design_pages::free(&wanted, taken);
            item.library_id = Some(id.clone());
            library::save(&folder, &item)
        });
        if let Err(error) = &result {
            self.message = said(tf("Could not copy it: {error}", &[&error]));
        }
        self.library = library::list(&folder);
        cx.notify();
        result.ok()?;
        let copy = self.library.iter().find(|e| e.library_id == id);
        copy.map(|e| e.path.clone())
    }

    /// Deletes a presentation from the library; its file goes to Lucerna's
    /// Deleted folder.
    pub fn delete_from_library(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !self.may_change(cx) {
            return;
        }
        self.message = said(match shows::discard(path, &folders::deleted()) {
            Ok(()) => t("Deleted. A copy is in Lucerna\u{2019}s Deleted folder.").into(),
            Err(error) => tf("Could not delete it: {error}", &[&error]),
        });
        self.library = library::list(&folders::library());
        cx.notify();
    }

    /// Puts media of Lucerna's own into its Deleted folder, unless a
    /// presentation, run of show, template or setting still uses it. Gives
    /// what to wait for before the folders are read again.
    pub fn delete_media(
        &mut self,
        media: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        if !self.may_change(cx) {
            return None;
        }
        let mut files: Vec<PathBuf> = self.shows.iter().map(|s| s.path.clone()).collect();
        files.extend(self.path.clone());
        files.push(folders::settings_file());
        let work = cx.background_spawn(async move {
            files.extend(shows::files_below(&folders::library()));
            let (mut kept, mut why) = (None, None);
            for path in media {
                if let Some(user) = shows::first_user_of(&path, &files) {
                    kept = Some(if user == folders::settings_file() {
                        t("Setup").to_string()
                    } else {
                        let name = user.file_stem().unwrap_or_default();
                        name.to_string_lossy().into_owned()
                    });
                } else if let Err(error) = shows::discard_media(&path, &folders::deleted()) {
                    why = Some(error);
                } else if let Some(folder) = path.parent()
                    && folder != crate::find_media::folder()
                {
                    // Only goes if nothing is left in it.
                    let _ = std::fs::remove_dir(folder);
                }
            }
            (kept, why)
        });
        Some(cx.spawn(async move |this, cx| {
            let (kept, why) = work.await;
            let _ = this.update(cx, |this, cx| {
                this.message = said(match (why, kept) {
                    (Some(error), _) => tf("Could not delete it: {error}", &[&error]),
                    (None, Some(user)) => tf(
                        "\u{201c}{user}\u{201d} still uses that media, so it stays.",
                        &[&user],
                    ),
                    _ => t("Deleted. A copy is in Lucerna\u{2019}s Deleted folder.").into(),
                });
                cx.notify();
            });
        }))
    }

    /// Every tag in the library and the runs of show, with how many use it.
    pub fn all_tags(&self) -> Vec<(String, usize)> {
        let mut tags = std::collections::BTreeMap::new();
        for tag in self
            .library
            .iter()
            .flat_map(|e| &e.tags)
            .chain(self.shows.iter().flat_map(|s| &s.tags))
        {
            *tags.entry(tag.clone()).or_insert(0) += 1;
        }
        tags.into_iter().collect()
    }

    /// Renames a tag everywhere, or takes it off everything.
    pub fn replace_tag(&mut self, tag: &str, new: Option<&str>, cx: &mut Context<Self>) {
        let change = |tags: &[String]| {
            let mut out: Vec<String> = Vec::new();
            for t in tags {
                let t = if t == tag { new } else { Some(t.as_str()) };
                if let Some(t) = t
                    && !t.is_empty()
                    && !out.iter().any(|o| o == t)
                {
                    out.push(t.to_string());
                }
            }
            out
        };
        for entry in self.library.clone() {
            if entry.tags.iter().any(|t| t == tag) {
                self.set_library_tags(&entry.path, &change(&entry.tags).join(","), cx);
            }
        }
        for show in self.shows.clone() {
            if show.tags.iter().any(|t| t == tag) {
                let tags = change(&show.tags);
                self.edit_show(&show.path, |p| p.tags = tags, cx);
            }
        }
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
        if !self.may_change(cx) {
            return;
        }
        let tags: Vec<String> = text
            .split(',')
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let mut stored = match library::open(path) {
            Ok(item) => item,
            Err(error) => {
                self.message = said(tf("Could not open that presentation: {error}", &[&error]));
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
            self.message = said(tf("Could not save to the library: {error}", &[&error]));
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

    /// Gives a library presentation another name, in the open run of show
    /// too.
    pub fn rename_in_library(&mut self, path: &Path, name: &str, cx: &mut Context<Self>) {
        if !self.may_change(cx) {
            return;
        }
        let mut stored = match library::open(path) {
            Ok(item) => item,
            Err(error) => {
                self.message = said(tf("Could not open that presentation: {error}", &[&error]));
                cx.notify();
                return;
            }
        };
        if name.is_empty() || stored.name == name {
            return;
        }
        stored.name = name.to_string();
        let folder = folders::library();
        if let Err(error) = library::save(&folder, &stored) {
            self.message = said(tf("Could not save to the library: {error}", &[&error]));
        }
        self.library = library::list(&folder);
        let same = |i: &Item| i.library_id == stored.library_id;
        if stored.library_id.is_some() && self.presentation.items.iter().any(same) {
            let before = self.presentation.clone();
            for item in self.presentation.items.iter_mut().filter(|i| same(i)) {
                item.name = name.to_string();
            }
            let cursor = self.live.read(cx).snapshot().cursor;
            self.push_edit(before, cursor, cx);
        }
        cx.notify();
    }

    /// Brings library changes into an opened run of show.
    /// `presentation` with each library song's words, and each library
    /// presentation's slides where the library's are newer than `file`.
    fn with_library_words(
        &self,
        mut presentation: Presentation,
        file: Option<&Path>,
    ) -> Presentation {
        let changed = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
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
            item.fade_ms = stored.fade_ms;
            if item.song.is_some() {
                copy_words(&stored, item);
            } else if stored.song.is_none() {
                let entry = self
                    .library
                    .iter()
                    .find(|e| Some(e.library_id.as_str()) == item.library_id.as_deref());
                let newer = match (entry, file) {
                    (Some(entry), Some(file)) => changed(&entry.path) > changed(file),
                    _ => true,
                };
                if newer {
                    item.slides = stored.slides.clone();
                }
            }
        }
        presentation
    }
}

/// Puts `template` wherever `song` uses the one called `name`. Returns
/// whether it does.
fn follow_template(song: &mut Song, name: &str, template: &Template) -> bool {
    let mut used = false;
    for own in [&mut song.template, &mut song.credits_template] {
        if own.as_ref().is_some_and(|t| t.name == name) {
            *own = Some(template.clone());
            used = true;
        }
    }
    used
}

/// Redoes everything in `p` made from `template` in its design as it is
/// now.
fn restyle(p: &mut Presentation, template: &Template) {
    for item in &mut p.items {
        if let Some(song) = item.song.as_mut() {
            if follow_template(song, &template.name, template) {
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
}

/// Copies the words (and for songs, lines per slide) from one presentation
/// to another of the same kind, keeping the target's arrangement by part
/// name and its backgrounds.
fn copy_words(from: &Item, to: &mut Item) {
    match (&from.song, &mut to.song) {
        (Some(from_song), Some(to_song)) => {
            to_song.set_parts(from_song.parts.clone());
            to_song.set_lines_per_slide(from_song.lines_per_slide);
            to_song.details = from_song.details.clone();
            to_song.template = from_song.template.clone();
            to_song.credits_template = from_song.credits_template.clone();
            to_song.extras = from_song.extras.clone();
            to_song.lyricsfile = from_song.lyricsfile.clone();
            to.rebuild();
        }
        (None, None) => to.set_slides_text(&from.slides_text()),
        _ => {}
    }
}

pub(crate) fn new_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    // Many can be asked for within one tick of the clock.
    LAST.fetch_max(now, Ordering::Relaxed);
    LAST.fetch_add(1, Ordering::Relaxed)
}

/// Where templates are kept: a Templates folder in the library.
pub fn templates_folder() -> PathBuf {
    folders::library().join("Templates")
}
