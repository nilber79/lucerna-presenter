//! Opening files, "Save as…", and what happens when the app closes.
//! Changes save by themselves (see `Document::flush`).

use gpui::{App, Entity, PathPromptOptions, PromptLevel, Window};
use lucerna_storage::recovery;

use crate::{document::Document, folders};

/// Asks for a run of show's file and opens it.
pub fn open_presentation(document: Entity<Document>, cx: &mut App) {
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Open run of show".into()),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = paths.await
            && let Some(path) = paths.into_iter().next()
        {
            document.update(cx, |d, cx| d.open(&path, cx));
        }
    })
    .detach();
}

/// Asks where to save the run of show, then saves it there.
pub fn save_as(document: Entity<Document>, cx: &mut App) {
    let (folder, name) = document.read(cx).save_as_start();
    let path = cx.prompt_for_new_path(&folder, Some(&name));
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(path))) = path.await {
            document.update(cx, |d, cx| d.save_to(&path, cx));
        }
    })
    .detach();
}

/// Saves and runs `then`. If saving fails, asks before losing anything.
pub fn save_then(
    document: Entity<Document>,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut App) + 'static,
) {
    document.update(cx, |d, cx| d.flush(cx));
    if !document.read(cx).dirty() {
        then(cx);
        return;
    }
    let why = document.read(cx).message().unwrap_or_default().to_string();
    let answer = window.prompt(
        PromptLevel::Warning,
        "The run of show could not be saved",
        Some(&format!(
            "{why} A recovery copy is offered the next time Lucerna starts."
        )),
        &["Close anyway", "Cancel"],
        cx,
    );
    cx.spawn(async move |cx| {
        if matches!(answer.await, Ok(0)) {
            cx.update(then);
        }
    })
    .detach();
}

/// Opens the run of show that was used last, so Save goes straight to its
/// file again. Does nothing if there is none or it has gone.
fn reopen_last(document: Entity<Document>, cx: &mut App) {
    let last = document
        .read(cx)
        .settings()
        .read(cx)
        .get()
        .recent
        .first()
        .cloned();
    if let Some(path) = last.filter(|path| path.is_file()) {
        document.update(cx, |d, cx| d.open(&path, cx));
    }
}

/// Offers back the newest autosaved copy left by a crash; with none, opens
/// the last run of show.
pub fn offer_recovery(document: Entity<Document>, window: &mut Window, cx: &mut App) {
    let (mut found, broken) = recovery::list(&folders::recovery());
    for (file, error) in broken {
        eprintln!(
            "Ignoring unreadable recovery file {}: {error}",
            file.display()
        );
    }
    if found.is_empty() {
        reopen_last(document, cx);
        return;
    }
    let newest = found.remove(0);
    let when = jiff::Timestamp::from_second(newest.saved_at as i64)
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%A %-d %B at %-I:%M %p")
                .to_string()
        })
        .unwrap_or_default();
    let answer = window.prompt(
        PromptLevel::Warning,
        &format!(
            "Lucerna closed without saving \u{201c}{}\u{201d}",
            newest.presentation.name
        ),
        Some(&format!(
            "Changes autosaved {when} can be restored. Restore them?"
        )),
        &["Restore", "Discard"],
        cx,
    );
    cx.spawn(async move |cx| {
        let restore = matches!(answer.await, Ok(0));
        cx.update(|cx| {
            if restore {
                document.update(cx, |d, cx| d.restore(newest, cx));
            } else {
                let _ = recovery::discard(&newest.file);
            }
        });
    })
    .detach();
}
