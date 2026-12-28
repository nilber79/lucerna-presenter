//! Syncing with other computers while Lucerna runs, and its part of Setup's
//! Files page.

use std::{collections::HashSet, path::PathBuf, time::Duration};

use gpui::{Context, Div, PathPromptOptions, div, prelude::*, px};

use crate::{
    commands_page::boxed,
    document::Bench,
    folders,
    library_screen::labeled,
    operator::OperatorWindow,
    present::{info, tooltip_view},
    sync::{self, Known, Report},
    theme,
    ui::{detail, heading, push_button},
};

/// How often the two folders are compared.
const EVERY: Duration = Duration::from_secs(15);

/// How syncing goes, for the Files page.
#[derive(Debug, Default)]
pub(crate) struct SyncState {
    running: bool,
    /// What to say, and whether it is trouble.
    told: Option<(String, bool)>,
}

fn known_file() -> PathBuf {
    folders::app_data().join("sync.json")
}

/// The name of the file for a design or run of show, without its folder.
fn file_name(path: &std::path::Path) -> Option<String> {
    Some(path.file_name()?.to_string_lossy().to_lowercase())
}

impl OperatorWindow {
    pub(crate) fn start_syncing(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                if this.update(cx, |this, cx| this.sync_now(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn choose_sync_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Sync with this folder".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(picked) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    match sync::prepare(&picked, &folders::presentations()) {
                        Ok(shared) => {
                            this.set_sync_folder(Some(shared), cx);
                            this.sync_now(cx);
                        }
                        Err(why) => this.ui.sync.told = Some((why, true)),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn set_sync_folder(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        self.ui.sync.told = None;
        self.settings
            .update(cx, |s, cx| s.update(|s| s.sync_folder = folder, cx));
        cx.notify();
    }

    /// The names of the files being worked on here, which others' versions
    /// may not replace now.
    fn files_in_use(&self, cx: &Context<Self>) -> HashSet<String> {
        let mut used = HashSet::new();
        let document = self.document.read(cx);
        used.extend(document.path().and_then(file_name));
        if self.benching {
            let bench = self.bench.read(cx);
            match bench.bench() {
                Some(Bench::Presentation) => {
                    let item = bench.presentation().items.first();
                    let id = item.and_then(|i| i.library_id.as_deref());
                    let entry = document
                        .library()
                        .iter()
                        .find(|e| Some(e.library_id.as_str()) == id);
                    used.extend(entry.and_then(|e| file_name(&e.path)));
                }
                Some(Bench::Template(name) | Bench::Layout(name) | Bench::Overlay(name)) => {
                    let file = lucerna_storage::templates::file_for(&PathBuf::new(), name);
                    used.extend(file_name(&file));
                }
                None => {}
            }
        }
        used
    }

    /// Compares the folders now, unless something is on the screens.
    pub(crate) fn sync_now(&mut self, cx: &mut Context<Self>) {
        let Some(shared) = self.settings.read(cx).get().sync_folder.clone() else {
            return;
        };
        let copying = self.ui.files_work == Some(crate::files_page::Work::Copying);
        if self.ui.sync.running || copying {
            return;
        }
        if self.on_screens(cx) {
            let told = "Something is on the screens. Syncing goes on when they are clear.";
            self.ui.sync.told = Some((told.into(), false));
            return;
        }
        self.ui.sync.running = true;
        let used = self.files_in_use(cx);
        let here = folders::presentations();
        let work = cx.background_spawn(async move {
            let mut known = Known::load(&known_file());
            let held = |path: &str| {
                let name = path.rsplit('/').next().unwrap_or(path);
                used.contains(&name.to_lowercase())
            };
            let bin = folders::deleted();
            let report = sync::sync(&here, &shared, &mut known, &held, None, &bin);
            // Not being able to keep this only means reading more next time.
            if report.is_ok()
                && let Err(why) = known.save(&known_file())
            {
                eprintln!("Could not keep what was synced: {why}");
            }
            report
        });
        cx.spawn(async move |this, cx| {
            let report = work.await;
            let _ = this.update(cx, |this, cx| {
                this.ui.sync.running = false;
                match report {
                    Ok(report) => this.synced(report, cx),
                    Err(why) => {
                        let told = if why.kind() == std::io::ErrorKind::NotFound {
                            "The shared folder can\u{2019}t be reached now. Your files are on this \
                             computer too, and syncing goes on when it is back."
                                .to_string()
                        } else {
                            format!("Syncing stopped: {why}. Lucerna tries again.")
                        };
                        this.ui.sync.told = Some((told, true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows what a sync brought.
    fn synced(&mut self, mut report: Report, cx: &mut Context<Self>) {
        let open = self.take_open_show(&mut report, cx);
        let under = |folder: &str| {
            report
                .changed
                .iter()
                .any(|p| p.starts_with(&format!("Library/{folder}")))
        };
        if under("") {
            crate::layouts::load(cx);
            crate::overlays::load(&self.settings.clone(), cx);
            self.document.update(cx, |d, cx| d.follow_library(None, cx));
        }
        if under("Bibles") {
            crate::scripture::reload(&self.settings.clone(), cx);
        }
        if report
            .changed
            .iter()
            .any(|p| p.starts_with("Dictionaries/"))
        {
            crate::spelling::turn(!self.settings.read(cx).get().no_spell_check);
        }
        if !report.changed.is_empty() {
            self.document.update(cx, |d, cx| d.reload_shows(cx));
        }
        let files = |n: usize| match n {
            1 => "1 file".to_string(),
            n => format!("{n} files"),
        };
        let mut told = format!(
            "Up to date at {}.",
            jiff::Zoned::now().strftime("%-I:%M %p")
        );
        if !report.waiting.is_empty() {
            told += &format!(
                " {} open here changed on another computer too, and will follow when closed.",
                files(report.waiting.len())
            );
        }
        if report.failed > 0 {
            told += &format!(
                " {} couldn\u{2019}t be copied yet; Lucerna tries again.",
                files(report.failed)
            );
        }
        if report.put_back {
            told += " Many files were gone on one side at once, so they were put back.";
        }
        self.ui.sync.told = Some((told, false));
        let name = |path: &str| {
            let file = path.rsplit('/').next().unwrap_or(path);
            file.rsplit_once('.').map_or(file, |(n, _)| n).to_string()
        };
        let message = match report.both.as_slice() {
            [] => open.map(|open| {
                format!(
                    "\u{201c}{}\u{201d} was changed on another computer and is up to date now",
                    name(&open)
                )
            }),
            [one] => Some(format!(
                "\u{201c}{0}\u{201d} was changed on two computers. The newer one is in use; the \
                 other is \u{201c}{0} (older version)\u{201d}.",
                name(one)
            )),
            many => Some(format!(
                "{} files were changed on two computers. The older ones have \u{201c}(older \
                 version)\u{201d} in their names.",
                many.len()
            )),
        };
        if let Some(message) = message {
            self.document.update(cx, |d, cx| d.tell(message, cx));
        }
    }

    /// Opens the newer version of the open run of show, when nothing of it
    /// is on the screens or waits to be saved. Gives its file.
    fn take_open_show(&mut self, report: &mut Report, cx: &mut Context<Self>) -> Option<String> {
        let path = self.document.read(cx).path()?.to_path_buf();
        let here = folders::presentations();
        let shared = self.settings.read(cx).get().sync_folder.clone()?;
        let inside = path.strip_prefix(&here).ok()?;
        let file = inside
            .iter()
            .map(|p| p.to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let busy = self.document.read(cx).dirty()
            || self.on_screens(cx)
            || self.ui.field.is_some()
            || self
                .design
                .as_ref()
                .is_some_and(|d| d.editing_words.is_some());
        // One that was deleted elsewhere stays while it is open here.
        let there = shared.join(inside).is_file();
        if !report.waiting.contains(&file) || busy || !there {
            return None;
        }
        let mut known = Known::load(&known_file());
        let bin = folders::deleted();
        let one = sync::sync(&here, &shared, &mut known, &|_| false, Some(&file), &bin).ok()?;
        let _ = known.save(&known_file());
        report.both.extend(one.both);
        if !one.changed.contains(&file) {
            return None;
        }
        report.waiting.remove(&file);
        report.changed.extend(one.changed);
        self.design = None;
        self.document.update(cx, |d, cx| d.open(&path, cx));
        Some(file)
    }

    pub(crate) fn sync_section(&self, cx: &mut Context<Self>) -> Div {
        let shared = self.settings.read(cx).get().sync_folder.clone();
        let on = shared.is_some();
        let note =
            self.ui.sync.told.clone().map(|(words, trouble)| {
                detail(words).when(trouble, |d| d.text_color(theme::alert()))
            });
        let note = if self.ui.sync.running && note.is_none() {
            Some(detail("Comparing the files\u{2026}"))
        } else {
            note
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .pt_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(heading("Sync between computers"))
                    .child(info(
                        "sync-about",
                        "Why not choose the same folder in \u{201c}Your files are in\u{201d} on \
                         both computers? Then both work in the same files: Lucerna needs that \
                         folder all the time, and when both are open, one can undo what the other \
                         saved. That is fine when only one computer is used at a time and it can \
                         always reach the folder.\n\
                         To sync, pick a folder that your computers can all reach: one in OneDrive, Google \
                         Drive or Dropbox, one on your network, or one on a USB stick. Pick the \
                         same one on each computer. Runs of show, songs, presentations, \
                         templates, layouts, overlays, Bibles and your dictionary then stay the \
                         same everywhere. Outputs, timers, actions and other settings stay on \
                         each computer, and so do videos and pictures from other folders.",
                    )),
            )
            .child(detail(
                "For two or more computers, such as one at home and one at church. Each keeps its \
                 own copy, so it works offline, and nothing changes while something is on the \
                 screens. With one computer you don\u{2019}t need this.",
            ))
            .children(shared.map(|folder| {
                labeled(
                    "Synced with",
                    boxed(
                        div()
                            .py_1()
                            .min_w_0()
                            .child(folder.to_string_lossy().into_owned()),
                    )
                    .max_w(px(640.0)),
                )
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        push_button(
                            "sync-choose",
                            Some("folder"),
                            if on {
                                "Choose another shared folder\u{2026}"
                            } else {
                                "Choose a shared folder\u{2026}"
                            },
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.choose_sync_folder(cx))),
                    )
                    .when(on, |d| {
                        d.child(
                            push_button("sync-now", Some("refresh-cw"), "Sync now", false)
                                .tooltip(|_, cx| {
                                    tooltip_view(
                                        "Lucerna does this by itself every 15 seconds".into(),
                                        cx,
                                    )
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.ui.sync.told = None;
                                    this.sync_now(cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            push_button("sync-stop", Some("x"), "Stop syncing", false)
                                .tooltip(|_, cx| {
                                    tooltip_view(
                                        "Your files stay on this computer and in the shared folder"
                                            .into(),
                                        cx,
                                    )
                                })
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.set_sync_folder(None, cx)),
                                ),
                        )
                    }),
            )
            .children(note)
    }
}
