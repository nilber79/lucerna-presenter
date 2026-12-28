//! Bringing in songs and presentations from other programs: files are read
//! on another thread, what is new goes into the library, and a box says
//! what came of it.

use std::path::{Path, PathBuf};

use gpui::{Context, Div, div, prelude::*, px};
use lucerna_core::Item;
use lucerna_import::decks;
use lucerna_storage::library;

use crate::{
    folders,
    operator::OperatorWindow,
    scrollbar::Scrolls,
    theme,
    ui::{Popover, detail, float, heading, menu_row, push_button},
};

/// What the import box shows.
#[derive(Debug, Clone, Default)]
pub(crate) enum ImportState {
    /// The choices.
    #[default]
    Start,
    /// Files are being read.
    Working,
    /// What came of it.
    Done(Outcome),
}

/// What came of an import.
#[derive(Debug, Clone, Default)]
pub(crate) struct Outcome {
    /// The library files of what was added.
    added: Vec<PathBuf>,
    /// How many were in the library before.
    before: usize,
    /// Files that gave nothing, and why.
    skipped: Vec<(String, String)>,
    /// PowerPoint files with charts or diagrams that slides here can't
    /// have, and how many.
    missing: Vec<(String, usize)>,
}

/// What to make of PowerPoint files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decks {
    /// A picture of every page: looks exactly the same.
    Pictures,
    /// Ordinary slides: can be changed.
    Slides,
}

/// Where the pictures of a deck go: a folder of their own in the library.
fn deck_folder(path: &Path) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Slides".into());
    let parent = folders::library().join("Slides");
    let mut folder = parent.join(&stem);
    let mut n = 2;
    while folder.exists() {
        folder = parent.join(format!("{stem} ({n})"));
        n += 1;
    }
    folder
}

/// Reads `paths` and adds what is new to the library.
fn bring_in(paths: Vec<PathBuf>, how: Decks, font: Option<&str>) -> Outcome {
    let (decks, others): (Vec<_>, Vec<_>) = paths
        .into_iter()
        .partition(|p| p.is_file() && decks::is_deck(p));
    let mut out = Outcome::default();
    let mut items: Vec<Item> = Vec::new();
    for deck in decks {
        let folder = deck_folder(&deck);
        let editable = how == Decks::Slides
            && deck
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("pptx") || e.eq_ignore_ascii_case("ppsx"));
        let read = if editable {
            decks::as_slides(&deck, &folder)
        } else {
            decks::as_pictures(&deck, &folder).map(|item| (item, 0))
        };
        match read {
            Ok((item, missing)) => {
                if missing > 0 {
                    out.missing.push((item.name.clone(), missing));
                }
                items.push(item)
            }
            Err(why) => {
                // Only what this import made; it goes if it is empty or
                // half done.
                let _ = std::fs::remove_dir_all(&folder);
                let name = deck.file_name().unwrap_or_default().to_string_lossy();
                out.skipped.push((name.into_owned(), why));
            }
        }
    }
    if !others.is_empty() {
        let mut read = lucerna_import::read(&others);
        for item in read.items.iter_mut().filter(|i| i.song.is_some()) {
            crate::new_font::on_item(item, font);
        }
        items.extend(read.items);
        out.skipped.extend(read.skipped);
    }
    for item in &mut items {
        item.library_id = Some(format!("{:016x}", crate::document::new_id()));
    }
    match library::add_new(&folders::library(), &items) {
        Ok((added, before)) => {
            out.added = added;
            out.before = before;
        }
        Err(why) => out
            .skipped
            .push(("The library".into(), format!("could not be written: {why}"))),
    }
    out
}

impl OperatorWindow {
    /// Reads files dropped on the window or picked, and adds them.
    pub(crate) fn import(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.import_as(paths, Decks::Slides, cx);
    }

    fn import_as(&mut self, paths: Vec<PathBuf>, how: Decks, cx: &mut Context<Self>) {
        if paths.is_empty() || matches!(self.ui.import, ImportState::Working) {
            return;
        }
        if let Some(export) = paths.iter().find(|p| lucerna_storage::package::is_one(p)) {
            self.look_at_export(export.clone(), cx);
            return;
        }
        self.ui.import = ImportState::Working;
        self.ui.popover = Some(Popover::Import);
        cx.notify();
        let font = crate::new_font::chosen(&self.settings, cx);
        let work = cx
            .background_executor()
            .spawn(async move { bring_in(paths, how, font.as_deref()) });
        cx.spawn(async move |this, cx| {
            let outcome = work.await;
            let _ = this.update(cx, |this, cx| {
                this.document.update(cx, |d, cx| d.reload_library(cx));
                // One presentation is shown at once, ready to use.
                if let [only] = outcome.added.as_slice() {
                    this.ui.picked_show = Some(only.clone());
                }
                this.ui.import = ImportState::Done(outcome);
                this.ui.popover = Some(Popover::Import);
                cx.notify();
            });
        })
        .detach();
    }

    fn pick_imports(&mut self, folder: bool, how: Decks, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: true,
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let _ = this.update(cx, |this, cx| this.import_as(paths, how, cx));
            }
        })
        .detach();
    }

    /// Opens the import box at its choices.
    pub(crate) fn open_import(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.ui.import, ImportState::Working) {
            self.ui.import = ImportState::Start;
        }
        self.toggle_popover(Popover::Import, cx);
    }

    /// The import box.
    pub(crate) fn import_popover(&self, cx: &mut Context<Self>) -> Div {
        let content = match &self.ui.import {
            ImportState::Start => self.import_choices(cx),
            ImportState::Working => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(heading("Import"))
                .child("Reading the files\u{2026}")
                .child(detail(
                    "A big slide deck can take a minute. You can keep working.",
                )),
            ImportState::Done(outcome) => self.import_outcome(outcome, cx),
        };
        float()
            .top(px(110.0))
            .right(px(24.0))
            .w(px(420.0))
            .p_3()
            .child(content)
    }

    fn import_choices(&self, cx: &mut Context<Self>) -> Div {
        let row = |id: &'static str, icon, label: &'static str, about: &'static str| {
            menu_row(id, icon, label)
                .child(div().flex_1())
                .child(crate::present::info(label, about))
        };
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_3()
                    .pb_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(heading("Import"))
                    .child(crate::present::info(
                        "import-info",
                        "You can also drop files on the Presentations list.",
                    )),
            )
            .child(
                row(
                    "import-files",
                    "file-text",
                    "Songs or slides\u{2026}",
                    "ProPresenter, EasyWorship, OpenLP, OpenSong, FreeShow, ChordPro, \
                     SongBeamer, MediaShout, VideoPsalm, Quelea, text or CSV files. PowerPoint \
                     slides can be edited here. PDF and Keynote pages come in as pictures.",
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.pick_imports(false, Decks::Slides, cx);
                })),
            )
            .child(
                row(
                    "import-folder",
                    "folder",
                    "A whole folder of songs\u{2026}",
                    "Every song file in it and in the folders inside it.",
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.pick_imports(true, Decks::Slides, cx);
                })),
            )
            .child(
                row(
                    "import-pictures",
                    "image",
                    "PowerPoint, as pictures\u{2026}",
                    "Looks exactly the same, one picture a slide, but the words can\u{2019}t be \
                     changed here.",
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.pick_imports(false, Decks::Pictures, cx);
                })),
            )
    }

    fn import_outcome(&self, outcome: &Outcome, cx: &mut Context<Self>) -> Div {
        let count = |n: usize| {
            if n == 1 {
                "1 presentation".to_string()
            } else {
                format!("{n} presentations")
            }
        };
        let main = match (outcome.added.len(), outcome.before) {
            (0, 0) => "Nothing was added.".to_string(),
            (0, _) => "Everything was in your library already.".into(),
            (n, _) => format!("Added {} to your library.", count(n)),
        };
        let mut skipped = div()
            .id("import-skipped")
            .flex()
            .flex_col()
            .gap_2()
            .max_h(px(260.0))
            .scrolls_over("import-skipped");
        for (name, why) in &outcome.skipped {
            skipped = skipped.child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(13.0)).child(name.clone()))
                    .child(detail(format!("{why}."))),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Import"))
            .child(main)
            .when(outcome.before > 0 && !outcome.added.is_empty(), |d| {
                d.child(detail(format!(
                    "{} there already and left as they are.",
                    if outcome.before == 1 {
                        "1 was".to_string()
                    } else {
                        format!("{} were", outcome.before)
                    }
                )))
            })
            .children(outcome.missing.iter().map(|(name, n)| {
                div().text_color(theme::soft_gold()).child(format!(
                    "\u{201c}{name}\u{201d} has {} that didn\u{2019}t come along. To keep {}, import \
                     it as pictures.",
                    if *n == 1 {
                        "a chart or diagram".to_string()
                    } else {
                        format!("{n} charts or diagrams")
                    },
                    if *n == 1 { "it" } else { "them" },
                ))
            }))
            .when(!outcome.skipped.is_empty(), |d| {
                d.child(
                    div()
                        .text_color(theme::soft_gold())
                        .child("These could not be read:"),
                )
                .child(skipped)
            })
            .child(div().flex().justify_end().child(
                push_button("import-done", None, "Done", true).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.ui.popover = None;
                        cx.notify();
                    },
                )),
            ))
    }
}
