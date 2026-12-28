//! Taking a run of show to another computer: one file with what it uses,
//! and a punch list of what the other computer still needs. Opening such a
//! file shows what it will add first.

use crate::language::{look_up, t, tf, tr};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
};

use gpui::{Context, Div, FontWeight, PathPromptOptions, Task, div, prelude::*, px};
use lucerna_storage::package::{self, Export, Here, Note, Opening, Package, Sources};

use crate::{
    fetch::Progress,
    find_media, folders,
    icons::icon,
    operator::OperatorWindow,
    pdf::{Look, Pdf},
    present::info,
    scrollbar::Scrolls,
    theme,
    ui::{Popover, detail, float, heading, push_button, switch},
};

/// The box for exporting, or for opening what was exported.
#[derive(Default)]
pub(crate) struct ExportBox {
    what: Option<What>,
    /// A copy on its way, or the opened file being looked at.
    work: Option<Work>,
    failed: Option<String>,
}

enum What {
    Out(Out),
    In(In),
}

struct Out {
    show: lucerna_core::Presentation,
    export: Export,
    by_hand: bool,
    media: bool,
    /// Where it was saved.
    saved: Option<PathBuf>,
}

struct In {
    name: String,
    plan: Opening,
    /// It was added; what is left to do still shows.
    done: bool,
}

struct Work {
    progress: Option<Arc<Progress>>,
    #[allow(dead_code, reason = "dropping it ends the wait")]
    task: Task<()>,
}

/// How deep and how many files to look through for one with a name.
const DEEP: usize = 8;
const MANY: usize = 200_000;

/// The files in `folders` by name, in small letters.
fn by_name(folders: &[PathBuf]) -> HashMap<String, Vec<PathBuf>> {
    let mut found: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let mut count = 0;
    let mut open: Vec<(PathBuf, usize)> = folders.iter().map(|f| (f.clone(), 0)).collect();
    while let Some((folder, deep)) = open.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && deep < DEEP {
                open.push((entry.path(), deep + 1));
            } else if kind.is_file() && count < MANY {
                count += 1;
                let name = entry.file_name().to_string_lossy().to_lowercase();
                found.entry(name).or_default().push(entry.path());
            }
        }
    }
    found
}

/// "12 MB" or "3.4 GB".
fn size(bytes: u64) -> String {
    match bytes as f64 {
        b if b >= 1e9 => tf("{} GB", &[&format!("{:.1}", b / 1e9)]),
        b => tf("{} MB", &[&format!("{:.0}", (b / 1e6).ceil())]),
    }
}

/// `notes` by kind, in their order: "Song" and the names.
fn grouped(notes: &[Note]) -> Vec<(&'static str, Vec<&Note>)> {
    let mut out: Vec<(&'static str, Vec<&Note>)> = Vec::new();
    for note in notes {
        match out.iter_mut().find(|(kind, _)| *kind == note.kind) {
            Some((_, list)) => list.push(note),
            None => out.push((note.kind, vec![note])),
        }
    }
    out
}

/// "3 songs" or "1 song".
fn counted(kind: &str, n: usize) -> String {
    let (one, more) = match kind {
        "Song" => (t("1 song"), tr!("{n} songs")),
        "Presentation" => (t("1 presentation"), tr!("{n} presentations")),
        "Run of show" => (t("1 run of show"), tr!("{n} runs of show")),
        "Template" => (t("1 template"), tr!("{n} templates")),
        "Overlay" => (t("1 overlay"), tr!("{n} overlays")),
        "Layout" => (t("1 layout"), tr!("{n} layouts")),
        "Look" => (t("1 look"), tr!("{n} looks")),
        "Timer" => (t("1 timer"), tr!("{n} timers")),
        "Message" => (t("1 message"), tr!("{n} messages")),
        "Action" => (t("1 action"), tr!("{n} actions")),
        "Playlist" => (t("1 playlist"), tr!("{n} playlists")),
        "Command" => (t("1 command"), tr!("{n} commands")),
        "Variable" => (t("1 variable"), tr!("{n} variables")),
        "Sound button" => (t("1 sound button"), tr!("{n} sound buttons")),
        "Output" => (t("1 output"), tr!("{n} outputs")),
        "TV or projector" => (t("1 TV or projector"), tr!("{n} TVs or projectors")),
        "Font" => (t("1 font"), tr!("{n} fonts")),
        "Folder" => (t("1 folder"), tr!("{n} folders")),
        "Internet" => (t("1 from the internet"), tr!("{n} from the internet")),
        "File" => (t("1 file"), tr!("{n} files")),
        other => (t("1 more"), {
            debug_assert!(false, "no words for {other}");
            tr!("{n} more")
        }),
    };
    if n == 1 { one.into() } else { tf(more, &[&n]) }
}

/// The punch list on paper.
fn punch_list(name: &str, to_do: &[Note], inside: &[Note]) -> Option<Vec<u8>> {
    let look = |size, bold, gray| Look { size, bold, gray };
    let small = look(9.0, false, 0.4);
    let title = tf("{name}: punch list", &[&name]);
    let mut pdf = Pdf::new(&title)?;
    let wide = Pdf::width();
    pdf.text(0.0, wide, &title, look(20.0, true, 0.0));
    let about = match to_do.is_empty() {
        true => t("Nothing is left to do on the other computer."),
        false => t(
            "What the other computer needs besides the exported file. Lucerna checks this list \
             again when the file is opened there.",
        ),
    };
    pdf.text(0.0, wide, about, small);
    pdf.space(12.0);
    for (kind, notes) in grouped(to_do) {
        pdf.keep(50.0);
        pdf.space(6.0);
        pdf.text(0.0, wide, kind, look(11.5, true, 0.0));
        pdf.space(2.0);
        pdf.rule();
        pdf.space(6.0);
        for note in notes {
            pdf.keep(34.0);
            pdf.beside("[  ]", look(11.0, false, 0.3), 11.0);
            pdf.text(26.0, wide - 26.0, &note.name, look(11.0, false, 0.0));
            if !note.more.is_empty() {
                pdf.text(26.0, wide - 26.0, &look_up(&note.more), small);
            }
            pdf.space(6.0);
        }
    }
    if !inside.is_empty() {
        pdf.keep(60.0);
        pdf.space(14.0);
        pdf.text(0.0, wide, t("In the file"), look(11.5, true, 0.0));
        pdf.space(2.0);
        pdf.rule();
        pdf.space(6.0);
        for (kind, notes) in grouped(inside) {
            pdf.keep(34.0);
            pdf.text(0.0, wide, &counted(kind, notes.len()), look(9.0, true, 0.0));
            let names: Vec<&str> = notes.iter().map(|n| n.name.as_str()).collect();
            pdf.text(0.0, wide, &names.join(", "), small);
            pdf.space(6.0);
        }
    }
    Some(pdf.finish())
}

/// Where the punch list for the export at `path` goes.
fn list_beside(path: &Path) -> PathBuf {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(tf("{name} punch list.pdf", &[&name]))
}

impl OperatorWindow {
    /// Opens the box for exporting the run of show in `path`.
    pub(crate) fn open_export(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        // One is still being written.
        if self.ui.export.work.is_some() {
            self.ui.popover = Some(Popover::Export);
            cx.notify();
            return;
        }
        let document = self.document.read(cx);
        let made = if document.path() == Some(path) {
            Ok(document.presentation().clone())
        } else {
            lucerna_storage::open(path)
        };
        let mut show = match made {
            Ok(show) => show,
            Err(error) => {
                let said = tf("Could not open that run of show: {error}", &[&error]);
                self.document.update(cx, |d, cx| d.tell(said, cx));
                return;
            }
        };
        // It goes by its file's name everywhere.
        if let Some(name) = path.file_stem() {
            show.name = name.to_string_lossy().into_owned();
        }
        self.keep_timers(cx);
        let export = self.make_export(&show, true, cx);
        self.ui.export = ExportBox {
            what: Some(What::Out(Out {
                show,
                export,
                by_hand: true,
                media: false,
                saved: None,
            })),
            ..ExportBox::default()
        };
        self.ui.popover = Some(Popover::Export);
        cx.notify();
    }

    /// The timers there are from the start are in the settings only once
    /// they are saved.
    fn keep_timers(&self, cx: &mut Context<Self>) {
        self.timers.update(cx, |t, cx| t.keep(cx));
    }

    /// The settings, with the two outputs every computer starts with.
    fn settings_with_outputs(&self, cx: &Context<Self>) -> lucerna_storage::settings::Settings {
        let mut settings = self.settings.read(cx).get().clone();
        settings.outputs = self.outputs.read(cx).to_keep();
        settings
    }

    fn make_export(
        &self,
        show: &lucerna_core::Presentation,
        by_hand: bool,
        cx: &Context<Self>,
    ) -> Export {
        Export::new(Sources {
            show,
            settings: &self.settings_with_outputs(cx),
            library: &folders::library(),
            by_hand,
            made_with: env!("CARGO_PKG_VERSION"),
        })
    }

    fn change_export(&mut self, change: impl FnOnce(&mut Out), cx: &mut Context<Self>) {
        let Some(What::Out(out)) = &mut self.ui.export.what else {
            return;
        };
        let before = out.by_hand;
        change(out);
        out.saved = None;
        let (show, by_hand, media) = (out.show.clone(), out.by_hand, out.media);
        let new = (before != by_hand).then(|| self.make_export(&show, by_hand, cx));
        if let Some(What::Out(out)) = &mut self.ui.export.what {
            if let Some(new) = new {
                out.export = new;
            }
            out.export.with_media(media);
        }
        cx.notify();
    }

    /// Asks where to, and writes the file and its punch list.
    fn save_export(&mut self, cx: &mut Context<Self>) {
        let Some(What::Out(out)) = &self.ui.export.what else {
            return;
        };
        let export = out.export.clone();
        let name = lucerna_storage::shows::file_stem(export.name());
        let start = dirs::document_dir().unwrap_or_else(folders::presentations);
        let path = cx.prompt_for_new_path(&start, Some(&format!("{name}.{}", package::EXTENSION)));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut path))) = path.await {
                if !package::is_one(&path) {
                    path = path.with_added_extension(package::EXTENSION);
                }
                let _ = this.update(cx, |this, cx| this.write_export(export, path, cx));
            }
        })
        .detach();
    }

    fn write_export(&mut self, export: Export, path: PathBuf, cx: &mut Context<Self>) {
        let progress = Arc::new(Progress::default());
        progress.all.store(export.size(), Ordering::Relaxed);
        let work = cx.background_spawn({
            let (progress, path) = (progress.clone(), path.clone());
            async move {
                export.write(&path, &|piece| {
                    progress.done.fetch_add(piece, Ordering::Relaxed);
                    !progress.is_stopped()
                })?;
                let list = punch_list(export.name(), &export.needs(), &export.inside());
                if let Some(list) = list {
                    // The export is whole without it, and the list shows here.
                    if let Err(why) = std::fs::write(list_beside(&path), list) {
                        eprintln!("Could not save the punch list: {why}");
                    }
                }
                Ok::<(), lucerna_storage::StorageError>(())
            }
        });
        let task = cx.spawn({
            let progress = progress.clone();
            async move |this, cx| {
                let done = work.await;
                let _ = this.update(cx, |this, cx| {
                    let box_ = &mut this.ui.export;
                    box_.work = None;
                    match done {
                        Ok(()) => {
                            if let Some(What::Out(out)) = &mut box_.what {
                                out.saved = Some(path);
                            }
                        }
                        Err(_) if progress.is_stopped() => {}
                        Err(why) => box_.failed = Some(tf("Could not export it: {why}", &[&why])),
                    }
                    cx.notify();
                });
            }
        });
        self.ui.export.failed = None;
        self.ui.export.work = Some(Work {
            progress: Some(progress),
            task,
        });
        cx.notify();
    }

    /// Asks for a run of show: one of Lucerna's own or an exported one.
    pub(crate) fn choose_show(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Open run of show").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    if package::is_one(&path) {
                        this.look_at_export(path, cx);
                    } else {
                        this.document.update(cx, |d, cx| d.open(&path, cx));
                    }
                });
            }
        })
        .detach();
    }

    /// Shows what opening the exported run of show in `path` will do.
    pub(crate) fn look_at_export(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.may_pop(&Popover::Export, cx) || self.ui.export.work.is_some() {
            return;
        }
        self.finish_typing(cx);
        self.keep_timers(cx);
        let settings = self.settings_with_outputs(cx);
        let fonts = cx.text_system().all_font_names();
        let work = cx.background_spawn(async move {
            let package = Package::open(&path)?;
            with_here(&settings, &fonts, |here| {
                Ok((package.name().to_string(), package.plan(here)?))
            })
        });
        let task = cx.spawn(async move |this, cx| {
            let looked: Result<_, lucerna_storage::StorageError> = work.await;
            let _ = this.update(cx, |this, cx| {
                let box_ = &mut this.ui.export;
                box_.work = None;
                match looked {
                    Ok((name, plan)) => {
                        let done = false;
                        box_.what = Some(What::In(In { name, plan, done }));
                    }
                    Err(why) => box_.failed = Some(tf("Could not open it: {why}", &[&why])),
                }
                cx.notify();
            });
        });
        self.ui.export = ExportBox {
            work: Some(Work {
                progress: None,
                task,
            }),
            ..ExportBox::default()
        };
        self.ui.popover = Some(Popover::Export);
        cx.notify();
    }

    /// Adds what the exported run of show brings, and opens it.
    fn add_export(&mut self, cx: &mut Context<Self>) {
        let Some(What::In(opened)) = &self.ui.export.what else {
            return;
        };
        let mut plan = opened.plan.clone();
        let progress = Arc::new(Progress::default());
        progress.all.store(plan.size, Ordering::Relaxed);
        self.document.update(cx, |d, cx| d.flush(cx));
        let settings = self.settings_with_outputs(cx);
        let work = cx.background_spawn({
            let progress = progress.clone();
            async move {
                let path = with_here(&settings, &[], |here| {
                    plan.write(here, &|piece| {
                        progress.done.fetch_add(piece, Ordering::Relaxed);
                        !progress.is_stopped()
                    })
                })?;
                Ok::<_, lucerna_storage::StorageError>((path, plan))
            }
        });
        let task = cx.spawn({
            let progress = progress.clone();
            async move |this, cx| {
                let done = work.await;
                let _ = this.update(cx, |this, cx| {
                    this.ui.export.work = None;
                    match done {
                        Ok((path, plan)) => this.export_added(&path, &plan, cx),
                        Err(_) if progress.is_stopped() => {}
                        Err(why) => {
                            this.ui.export.failed =
                                Some(tf("Nothing was added, because of this: {why}", &[&why]));
                        }
                    }
                    cx.notify();
                });
            }
        });
        self.ui.export.failed = None;
        self.ui.export.work = Some(Work {
            progress: Some(progress),
            task,
        });
        cx.notify();
    }

    fn export_added(&mut self, path: &Path, plan: &Opening, cx: &mut Context<Self>) {
        self.settings
            .update(cx, |s, cx| s.update(|s| plan.add_to(s), cx));
        self.timers.update(cx, |t, cx| t.take_new(cx));
        self.sequences.update(cx, |s, cx| s.reload(cx));
        crate::variables::load(&self.live.clone(), &self.settings.clone(), cx);
        crate::layouts::load(cx);
        crate::overlays::load(&self.settings.clone(), cx);
        self.document.update(cx, |d, cx| {
            d.reload_library(cx);
            d.reload_shows(cx);
            d.open(path, cx);
        });
        self.screen = crate::operator::Screen::Present;
        if plan.to_do.is_empty() {
            self.ui.popover = None;
        } else if let Some(What::In(opened)) = &mut self.ui.export.what {
            opened.done = true;
        }
    }

    /// Saves the punch list that shows, as a PDF.
    fn save_punch_list(&mut self, cx: &mut Context<Self>) {
        if let Some(What::In(opened)) = &self.ui.export.what {
            let pdf = punch_list(&opened.name, &opened.plan.to_do, &[]);
            let name = tf("{} punch list", &[&opened.name]);
            self.save_pdf(&name, pdf, cx);
        }
    }

    pub(crate) fn export_popover(&mut self, cx: &mut Context<Self>) -> Div {
        let width = (f32::from(self.viewport.width) - 48.0).clamp(480.0, 860.0);
        let height = (f32::from(self.viewport.height) - 330.0).clamp(160.0, 460.0);
        let body = match &self.ui.export.what {
            Some(What::Out(out)) => self.export_view(out, height, cx),
            Some(What::In(opened)) => self.opening_view(opened, height, cx),
            None => div().child(detail(match self.ui.export.work {
                Some(_) => t("Looking at what is in the file\u{2026}"),
                None => "",
            })),
        };
        float()
            .top(px(60.0))
            .left(px(
                ((f32::from(self.viewport.width) - width) / 2.0).max(12.0)
            ))
            .w(px(width))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(body)
            .child(self.export_buttons(cx))
    }

    fn export_view(&self, out: &Out, height: f32, cx: &mut Context<Self>) -> Div {
        let (files, bytes) = out.export.media();
        let media = match files {
            0 => t("Videos and sounds (none are used)").to_string(),
            1 => tf("Videos and sounds (1 file, {})", &[&size(bytes)]),
            n => tf("Videos and sounds ({n} files, {})", &[&n, &size(bytes)]),
        };
        let (inside, needs) = (out.export.inside(), out.export.needs());
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                title(tf("Export \u{201c}{}\u{201d}", &[&out.export.name()])).child(info(
                    "export-about",
                    t(
                        "Makes one file to open on another computer: in the menu with the runs of \
                     show there, click Open a file. It has the songs, presentations, templates, \
                     layouts, overlays and everything else this run of show uses, with its \
                     pictures. Opening it never changes what is already on that computer.\n\
                     Outputs, TVs, passwords, keyboard shortcuts, the calendar and the mixer \
                     stay on each computer.",
                    ),
                )),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_5()
                    .child(
                        switch("export-media", media, out.media && files > 0)
                            .when(files == 0, |d| d.opacity(0.5))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.change_export(|o| o.media = !o.media, cx)
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                switch(
                                    "export-by-hand",
                                    t("What you start by hand in Present"),
                                    out.by_hand,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.change_export(|o| o.by_hand = !o.by_hand, cx)
                                    },
                                )),
                            )
                            .child(info(
                                "export-by-hand-about",
                                t(
                                    "Every timer, action, message, overlay, playlist, sound button \
                                 and variable that shows in Present. When this is off, only \
                                 those that the slides and rows start by themselves go along.",
                                ),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(column("export-inside", t("In the file"), height).child(kinds(&inside)))
                    .child(
                        column(
                            "export-needs",
                            t("Punch list for the other computer"),
                            height,
                        )
                        .child(to_do(&needs)),
                    ),
            )
    }

    fn opening_view(&self, opened: &In, height: f32, _cx: &mut Context<Self>) -> Div {
        let plan = &opened.plan;
        let list = to_do(&plan.to_do);
        if opened.done {
            return div()
                .flex()
                .flex_col()
                .gap_3()
                .child(title(tf(
                    "\u{201c}{}\u{201d} is open. This is left to do:",
                    &[&opened.name],
                )))
                .child(column("opened-to-do", t("Punch list"), height).child(list));
        }
        let mut left = column("opening-added", t("Will be added"), height);
        left = left.child(if plan.added.is_empty() {
            detail(t("Nothing new."))
        } else {
            kinds(&plan.added)
        });
        if !plan.renamed.is_empty() {
            left = left
                .child(heading(t("Will be added under another name")).pt_2())
                .child(to_do(&plan.renamed));
        }
        if !plan.same.is_empty() {
            left = left
                .child(heading(t("Already here, the same")).pt_2())
                .child(kinds(&plan.same));
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                title(tf("Open \u{201c}{}\u{201d}", &[&opened.name])).child(info(
                    "opening-about",
                    t("This run of show was exported on another computer. Nothing you have here is \
                     changed or replaced: what differs from yours is added beside it."),
                )),
            )
            .child(
                div().flex().gap_4().child(left).child(
                    column("opening-to-do", t("Punch list for this computer"), height).child(list),
                ),
            )
    }

    fn export_buttons(&self, cx: &mut Context<Self>) -> Div {
        let box_ = &self.ui.export;
        let row = div().flex().items_center().gap_3();
        if let Some(work) = &box_.work {
            let words = work
                .progress
                .as_ref()
                .map_or_else(String::new, |p| p.words());
            let stop = work.progress.clone();
            return row
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(!words.is_empty(), |d| {
                            d.child(tf("Copying: {words}", &[&words]))
                        }),
                )
                .children(stop.map(|progress| {
                    push_button("export-stop", None, t("Stop"), false)
                        .on_click(cx.listener(move |_, _, _, _| progress.stop()))
                }));
        }
        let line = |picture, color, words: String| {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .child(icon(picture, 16.0, color))
                .child(div().min_w_0().truncate().child(words))
        };
        let close = |label: &'static str| {
            push_button("export-close", None, label, false).on_click(cx.listener(
                |this, _, _, cx| {
                    this.ui.popover = None;
                    cx.notify();
                },
            ))
        };
        let said = box_
            .failed
            .clone()
            .map(|why| line("triangle-alert", theme::alert(), why));
        match &box_.what {
            None => row
                .child(said.unwrap_or_else(|| div().flex_1()))
                .child(close(t("Close"))),
            Some(What::Out(Out {
                saved: Some(path), ..
            })) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let path = path.clone();
                row.child(line(
                    "check",
                    theme::meter_green(),
                    tf(
                        "Saved {name}, with the punch list as a PDF beside it",
                        &[&name],
                    ),
                ))
                .child(
                    push_button(
                        "export-show",
                        Some("folder-open"),
                        t("Show the file"),
                        false,
                    )
                    .on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&path))),
                )
                .child(close(t("Close")))
            }
            Some(What::Out(out)) => row
                .child(said.unwrap_or_else(|| {
                    div()
                        .flex_1()
                        .child(detail(tf("About {}", &[&size(out.export.size() + 1)])))
                }))
                .child(close(t("Cancel")))
                .child(
                    push_button("export-save", Some("upload"), t("Export\u{2026}"), true)
                        .on_click(cx.listener(|this, _, _, cx| this.save_export(cx))),
                ),
            Some(What::In(opened)) if opened.done => row
                .child(div().flex_1())
                .child(
                    push_button("export-list", Some("download"), t("Save as PDF"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.save_punch_list(cx))),
                )
                .child(close(t("Close"))),
            Some(What::In(_)) => row
                .child(said.unwrap_or_else(|| div().flex_1()))
                .child(close(t("Cancel")))
                .child(
                    push_button("export-add", Some("check"), t("Add and open"), true)
                        .on_click(cx.listener(|this, _, _, cx| this.add_export(cx))),
                ),
        }
    }
}

/// Runs `f` with this computer as an exported run of show finds it.
fn with_here<T>(
    settings: &lucerna_storage::settings::Settings,
    fonts: &[String],
    f: impl FnOnce(&Here) -> T,
) -> T {
    let (shows, library, media) = (
        folders::presentations(),
        folders::library(),
        find_media::folder(),
    );
    let mut look = settings.media_folders.clone();
    look.extend([media.clone(), library.join("Slides")]);
    let files = by_name(&look);
    f(&Here {
        settings,
        shows: &shows,
        library: &library,
        media: &media,
        find: &|name| files.get(name).cloned().unwrap_or_default(),
        fonts,
    })
}

fn title(words: String) -> Div {
    div().flex().items_center().gap_2().child(
        div()
            .min_w_0()
            .truncate()
            .text_size(px(18.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(words),
    )
}

/// One of the two lists, with its heading.
fn column(id: &'static str, name: &'static str, height: f32) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h(px(height))
        .flex()
        .flex_col()
        .gap_2()
        .scrolls_over(id)
        .child(heading(name))
}

/// How many of each kind, with their names.
fn kinds(notes: &[Note]) -> Div {
    let mut list = div().flex().flex_col().gap_2();
    for (kind, notes) in grouped(notes) {
        let names: Vec<&str> = notes.iter().map(|n| n.name.as_str()).collect();
        list = list.child(
            div()
                .child(counted(kind, notes.len()))
                .child(detail(names.join(", "))),
        );
    }
    list
}

/// What to do, one under another.
fn to_do(notes: &[Note]) -> Div {
    let mut list = div().flex().flex_col().gap_2();
    if notes.is_empty() {
        return list.child(detail(t("Nothing. It has all it needs.")));
    }
    for note in notes {
        list = list.child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().min_w_0().child(note.name.clone()))
                        .child(detail(note.kind).flex_none().pt(px(2.0))),
                )
                .when(!note.more.is_empty(), |d| {
                    d.child(detail(look_up(&note.more)))
                }),
        );
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(kind: &'static str, name: &str) -> Note {
        Note {
            kind,
            name: name.into(),
            more: String::new(),
        }
    }

    #[test]
    fn kinds_are_counted_in_words() {
        let notes = [note("Song", "A"), note("Timer", "B"), note("Song", "C")];
        let groups = grouped(&notes);
        assert_eq!(groups[0].1.len(), 2);
        assert_eq!(counted("Song", 2), "2 songs");
        assert_eq!(counted("Run of show", 1), "1 run of show");
        assert_eq!(counted("TV or projector", 2), "2 TVs or projectors");
        assert_eq!(size(1), "1 MB");
        assert_eq!(size(3_400_000_000), "3.4 GB");
    }

    #[test]
    fn a_punch_list_is_a_pdf() {
        let many: Vec<Note> = (0..90).map(|n| note("File", &format!("{n}.mp4"))).collect();
        let pdf = punch_list("Sunday", &many, &[note("Song", "A")]).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        let beside = list_beside(Path::new("/x/Sunday.lucshow"));
        assert_eq!(beside, Path::new("/x/Sunday punch list.pdf"));
    }
}
