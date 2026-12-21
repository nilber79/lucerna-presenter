//! The presentation being worked on: its file, unsaved changes, autosave.
//!
//! Edits go to this copy and, through [`Command::Update`], straight to the
//! engine, so a change to the live slide shows at once.

use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui::{Context, Entity, Task};
use lucerna_core::{Command, Cursor, Item, MediaRef, Presentation, Slide};
use lucerna_storage::recovery::{self, Recovered};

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

    /// The last thing to tell the operator about files.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Shows `message` to the operator.
    pub fn set_message(&mut self, message: String, cx: &mut Context<Self>) {
        self.message = Some(message);
        cx.notify();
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

    /// Whether another presentation may replace this one now.
    pub fn can_switch(&self, cx: &gpui::App) -> Result<(), String> {
        if self.live.read(cx).snapshot().is_live() {
            Err("End the show before opening another presentation".into())
        } else {
            Ok(())
        }
    }

    /// Replaces the presentation with a new, untitled one.
    pub fn start_new(&mut self, cx: &mut Context<Self>) {
        let presentation = Presentation::new(
            new_id(),
            "Untitled",
            vec![Item::new(1, "Slides", vec![Slide::text(1, "")])],
        );
        if self.switch_to(presentation, None, cx).is_ok() {
            self.message = Some("New presentation".into());
        }
        cx.notify();
    }

    /// Opens a saved presentation.
    pub fn open(&mut self, path: &Path, cx: &mut Context<Self>) {
        let result = lucerna_storage::open(path)
            .map_err(|error| error.to_string())
            .and_then(|presentation| {
                let missing = lucerna_storage::missing_media(&presentation);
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

    /// Puts `media` behind the slide at `cursor`.
    pub fn set_background(&mut self, cursor: Cursor, media: MediaRef, cx: &mut Context<Self>) {
        self.edit(cx, |p| {
            if let Some(slide) = slide_mut(p, cursor) {
                slide.background = Some(media);
            }
        });
    }

    /// Sets the trim (own sound level, in dB) of the background of the
    /// slide at `cursor`.
    pub fn set_trim(&mut self, cursor: Cursor, trim_db: i32, cx: &mut Context<Self>) {
        self.edit(cx, |p| {
            if let Some(media) = slide_mut(p, cursor).and_then(|s| s.background.as_mut()) {
                *media = media.clone().with_trim(trim_db);
            }
        });
    }

    /// Removes the background of the slide at `cursor`.
    pub fn remove_background(&mut self, cursor: Cursor, cx: &mut Context<Self>) {
        self.edit(cx, |p| {
            if let Some(slide) = slide_mut(p, cursor) {
                slide.background = None;
            }
        });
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
        self.dirty = false;
        self.edits = 0;
        self.autosaved = 0;
        Ok(())
    }

    fn autosave(&mut self) {
        if !self.dirty || self.edits == self.autosaved {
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

fn slide_mut(presentation: &mut Presentation, cursor: Cursor) -> Option<&mut Slide> {
    presentation
        .items
        .get_mut(cursor.item)?
        .slides
        .get_mut(cursor.slide)
}

/// A presentation id that won't repeat in practice.
fn new_id() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
}
