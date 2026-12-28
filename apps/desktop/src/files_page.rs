//! Setup's Files page: which folder the operator's files are in, and taking
//! them along to another.

use crate::language::{t, tf};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use gpui::{Context, Div, Stateful, div, prelude::*, px};

use crate::{
    commands_page::boxed,
    folders,
    library_lists::listing,
    library_screen::{labeled, page},
    operator::OperatorWindow,
    present::tooltip_view,
    theme,
    ui::{detail, push_button},
};

/// Moving to another folder: on its way, done, or why not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Work {
    Copying,
    Done(String),
    Failed(String),
}

/// Copies what is in `from` to `to`. What is there already stays, except
/// what an earlier round put there (`copied`) and changed since `since`.
fn copy_all(
    from: &Path,
    to: &Path,
    since: Option<SystemTime>,
    copied: &mut HashSet<PathBuf>,
) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let about = fs::metadata(&source)?;
        if about.is_dir() {
            copy_all(&source, &target, since, copied)?;
            continue;
        }
        let newer = copied.contains(&target)
            && since.is_some_and(|since| about.modified().is_ok_and(|at| at >= since));
        if !target.exists() || newer {
            // Under another name first, so a copy that breaks off never
            // looks whole.
            let part =
                target.with_file_name(format!(".{}.part", entry.file_name().to_string_lossy()));
            fs::copy(&source, &part)
                .and_then(|_| fs::rename(&part, &target))
                .inspect_err(|_| {
                    let _ = fs::remove_file(&part);
                })?;
            copied.insert(target);
        }
    }
    Ok(())
}

/// The folder the files go to when the operator picks `picked`: itself if it
/// is empty or has Lucerna's files already, otherwise a new one in it, so
/// they don't mix with others.
fn home_in(picked: &Path) -> PathBuf {
    let empty = fs::read_dir(picked).is_ok_and(|mut d| d.next().is_none());
    let ours = picked.join("Library").is_dir() || picked.ends_with(folders::APP_FOLDER);
    if empty || ours {
        picked.to_path_buf()
    } else {
        picked.join(folders::APP_FOLDER)
    }
}

/// Why the files can't go from `from` to `to`, if they can't.
fn problem(from: &Path, to: &Path) -> Option<&'static str> {
    if from == to {
        Some(t("Your files are in that folder already"))
    } else if to.starts_with(from) {
        Some(t(
            "Choose a folder that isn\u{2019}t inside the one in use now",
        ))
    } else {
        None
    }
}

impl OperatorWindow {
    fn choose_files_folder(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t("Use this folder").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(picked) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.move_files(home_in(&picked), cx));
            }
        })
        .detach();
    }

    /// Copies the files to `to` and uses them there from then on. The old
    /// ones stay where they are.
    fn move_files(&mut self, to: PathBuf, cx: &mut Context<Self>) {
        let from = folders::presentations();
        if let Some(problem) = problem(&from, &to) {
            self.ui.files_work = Some(Work::Failed(format!("{problem}.")));
            cx.notify();
            return;
        }
        self.finish_typing(cx);
        self.document.update(cx, |d, cx| d.flush(cx));
        self.ui.files_work = Some(Work::Copying);
        cx.notify();
        let started = SystemTime::now();
        let copy = cx.background_executor().spawn({
            let (from, to) = (from.clone(), to.clone());
            async move {
                let mut copied = HashSet::new();
                copy_all(&from, &to, None, &mut copied).map(|()| copied)
            }
        });
        cx.spawn(async move |this, cx| {
            let copied = copy.await;
            let _ = this.update(cx, |this, cx| {
                let done = copied.and_then(|mut copied| {
                    this.finish_typing(cx);
                    this.leave_bench(cx);
                    this.document.update(cx, |d, cx| d.flush(cx));
                    // What was changed while the rest was on its way.
                    copy_all(&from, &to, Some(started), &mut copied)
                });
                this.ui.files_work = Some(match done {
                    Ok(()) => {
                        this.use_files_folder(&from, &to, cx);
                        Work::Done(tf(
                            "Your files are in the new folder now. The old ones are still in {}; \
                             delete them when you no longer want them.",
                            &[&from.display()],
                        ))
                    }
                    Err(error) => Work::Failed(tf(
                        "The files could not be copied, so nothing changed: {error}",
                        &[&error],
                    )),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Points everything at the files in `to`.
    fn use_files_folder(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) {
        let open = {
            let d = self.document.read(cx);
            d.path()
                .filter(|_| !d.is_closed())
                .and_then(|p| p.strip_prefix(from).ok())
                .map(|rest| to.join(rest))
        };
        let chosen = (to != folders::usual()).then(|| to.to_path_buf());
        folders::keep_in(chosen.clone());
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    s.move_paths(from, to);
                    s.files_folder = chosen;
                },
                cx,
            )
        });
        self.sequences.update(cx, |s, cx| s.reload(cx));
        crate::layouts::load(cx);
        crate::overlays::load(&self.settings.clone(), cx);
        crate::scripture::reload(&self.settings.clone(), cx);
        self.document.update(cx, |d, cx| {
            d.reload_library(cx);
            if let Some(path) = open.filter(|p| p.is_file()) {
                d.open(&path, cx);
            }
            d.reload_shows(cx);
        });
    }

    pub(crate) fn files_section(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let folder = folders::presentations();
        let there = folder.is_dir();
        let usual = folder == folders::usual();
        let copying = self.ui.files_work == Some(Work::Copying);
        // The open run of show is opened again from the new place, which
        // isn't for the middle of a service.
        let live = self.on_screens(cx);
        let can = !copying && !live;
        let why = if live {
            t("Click Clear all in Present first, or turn the outputs off")
        } else if copying {
            t("The files are being copied")
        } else {
            t("Your files are copied there; the old ones stay")
        };
        let button = |id: &'static str, picture, label: &'static str| {
            push_button(id, Some(picture), label, false)
                .tooltip(move |_, cx| tooltip_view(why.into(), cx))
                .when(!can, |d| d.opacity(0.5))
        };
        let show = folder.clone();
        let note = match &self.ui.files_work {
            None if live => Some(detail(t(
                "Something is on the screens now. To move your files, click Clear all in Present or \
                 turn the outputs off.",
            ))),
            Some(Work::Copying) => Some(detail(t("Copying your files\u{2026}"))),
            Some(Work::Done(words)) => Some(detail(words.clone())),
            Some(Work::Failed(words)) => Some(detail(words.clone()).text_color(theme::alert())),
            None => None,
        };
        listing("files")
            .child(page(
                t("Files"),
                t(
                    "Runs of show, presentations, templates, stage layouts, overlays, Bibles and \
                 imported slides are in this folder. Settings, sign-ins and backups stay on this \
                 computer, in its own place for app data.",
                ),
            ))
            .child(labeled(
                t("Your files are in"),
                boxed(
                    div()
                        .py_1()
                        .min_w_0()
                        .child(folder.to_string_lossy().into_owned()),
                )
                .max_w(px(640.0)),
            ))
            .children((!there).then(|| {
                detail(t(
                    "This folder can\u{2019}t be reached. If it is on another drive or on the \
                     network, connect that and start Lucerna again.",
                ))
                .text_color(theme::alert())
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        button("files-choose", "folder", t("Choose another folder\u{2026}")).when(
                            can,
                            |d| {
                                d.on_click(
                                    cx.listener(|this, _, _, cx| this.choose_files_folder(cx)),
                                )
                            },
                        ),
                    )
                    .children((!usual).then(|| {
                        button("files-usual", "undo-2", t("Back to Documents")).when(can, |d| {
                            d.on_click(
                                cx.listener(|this, _, _, cx| this.move_files(folders::usual(), cx)),
                            )
                        })
                    }))
                    .child(
                        push_button(
                            "files-open",
                            Some("folder-open"),
                            t("Open the folder"),
                            false,
                        )
                        .on_click(move |_, _, cx| cx.open_with_system(&show)),
                    ),
            )
            .children(note)
            .child(detail(t(
                "To take a run of show to another computer, right-click it in Library, Runs of \
                 show, and choose Export.",
            )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty folder for one test.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lucerna-files-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn files_go_along_and_none_is_overwritten() {
        let root = scratch("copy");
        let (from, to) = (root.join("old"), root.join("new"));
        fs::create_dir_all(from.join("Library/Slides")).unwrap();
        fs::create_dir_all(&to).unwrap();
        fs::write(from.join("a.lucerna"), "old a").unwrap();
        fs::write(from.join("b.lucerna"), "old b").unwrap();
        fs::write(from.join("Library/Slides/p.png"), "p").unwrap();
        fs::write(to.join("b.lucerna"), "kept").unwrap();
        let mut copied = HashSet::new();
        copy_all(&from, &to, None, &mut copied).unwrap();
        let read = |name: &str| fs::read_to_string(to.join(name)).unwrap();
        assert_eq!(read("a.lucerna"), "old a");
        assert_eq!(read("b.lucerna"), "kept");
        assert_eq!(read("Library/Slides/p.png"), "p");
        // Changed while the rest was copied.
        fs::write(from.join("a.lucerna"), "new a").unwrap();
        fs::write(from.join("b.lucerna"), "new b").unwrap();
        copy_all(&from, &to, Some(SystemTime::UNIX_EPOCH), &mut copied).unwrap();
        assert_eq!(read("a.lucerna"), "new a");
        assert_eq!(read("b.lucerna"), "kept");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn files_get_a_folder_of_their_own() {
        let root = scratch("home");
        assert_eq!(home_in(&root), root);
        fs::write(root.join("letter.docx"), "").unwrap();
        assert_eq!(home_in(&root), root.join(folders::APP_FOLDER));
        fs::create_dir(root.join("Library")).unwrap();
        assert_eq!(home_in(&root), root);
        assert!(problem(&root, &root).is_some());
        assert!(problem(&root, &root.join("in")).is_some());
        assert!(problem(&root.join("in"), &root).is_none());
        fs::remove_dir_all(root).unwrap();
    }
}
