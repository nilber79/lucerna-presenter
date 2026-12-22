//! New, Open, Save and Save as…, with the "save changes?" question before
//! unsaved work would be lost.

use std::path::PathBuf;

use gpui::{App, Entity, PathPromptOptions, PromptLevel, Window};
use lucerna_storage::recovery;

use crate::{document::Document, folders};

type Then = Box<dyn FnOnce(&mut App)>;

/// Starts an untitled presentation.
pub fn new_presentation(document: Entity<Document>, window: &mut Window, cx: &mut App) {
    switch_then(
        document,
        window,
        cx,
        "End show and start a new one",
        |doc, cx| {
            doc.update(cx, |d, cx| d.start_new(cx));
        },
    );
}

/// Asks for a presentation file and opens it.
pub fn open_presentation(document: Entity<Document>, window: &mut Window, cx: &mut App) {
    // Ask for the file first, so nothing ends if the operator cancels.
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Open run of show".into()),
    });
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = paths.await
            && let Some(path) = paths.into_iter().next()
        {
            let _ = handle.update(cx, |_, window, cx| open_recent(document, path, window, cx));
        }
    })
    .detach();
}

/// Opens a presentation from the recent list.
pub fn open_recent(document: Entity<Document>, path: PathBuf, window: &mut Window, cx: &mut App) {
    switch_then(document, window, cx, "End show and open", move |doc, cx| {
        doc.update(cx, |d, cx| d.open(&path, cx));
    });
}

/// Replaces the run of show with another one. While a slide is live it
/// asks first, since the screens clear; then, as always, it asks about
/// unsaved changes. The show ends only once both are answered.
fn switch_then(
    document: Entity<Document>,
    window: &mut Window,
    cx: &mut App,
    end_label: &'static str,
    then: impl FnOnce(&Entity<Document>, &mut App) + 'static,
) {
    let doc = document.clone();
    let switch = move |window: &mut Window, cx: &mut App| {
        let doc2 = doc.clone();
        confirm_then(doc.clone(), window, cx, move |cx| {
            doc2.update(cx, |d, cx| d.end_show(cx));
            then(&doc2, cx);
        });
    };
    if !document.read(cx).is_live(cx) {
        switch(window, cx);
        return;
    }
    let answer = window.prompt(
        PromptLevel::Warning,
        "End the show and switch?",
        Some("A slide is live. Switching clears the audience and stage screens."),
        &[end_label, "Cancel"],
        cx,
    );
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        if matches!(answer.await, Ok(0)) {
            let _ = handle.update(cx, |_, window, cx| switch(window, cx));
        }
    })
    .detach();
}

/// Closes the presentation, asking first if the show is live and, as
/// always, about unsaved changes.
pub fn close_presentation(document: Entity<Document>, window: &mut Window, cx: &mut App) {
    if document.read(cx).is_closed() {
        return;
    }
    let live = document.read(cx).is_live(cx);
    let doc = document.clone();
    let close = move |window: &mut Window, cx: &mut App| {
        let doc2 = doc.clone();
        confirm_then(doc.clone(), window, cx, move |cx| {
            doc2.update(cx, |d, cx| d.close(cx));
        });
    };
    if !live {
        close(window, cx);
        return;
    }
    let answer = window.prompt(
        PromptLevel::Warning,
        "End the show and close?",
        Some("A slide is live. Closing clears the audience and stage screens."),
        &["End show and close", "Cancel"],
        cx,
    );
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        if matches!(answer.await, Ok(0)) {
            let _ = handle.update(cx, |_, window, cx| close(window, cx));
        }
    })
    .detach();
}

/// Saves to the current file, or asks where if there is none.
pub fn save(document: Entity<Document>, cx: &mut App) {
    if document.read(cx).path().is_some() {
        document.update(cx, |d, cx| d.save(cx));
    } else {
        save_as(document, cx, None);
    }
}

/// Asks where to save, then saves and runs `then` if it worked.
pub fn save_as(document: Entity<Document>, cx: &mut App, then: Option<Then>) {
    let (folder, name) = document.read(cx).save_as_start();
    let path = cx.prompt_for_new_path(&folder, Some(&name));
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(path))) = path.await {
            let saved = document.update(cx, |d, cx| d.save_to(&path, cx));
            if saved && let Some(then) = then {
                cx.update(then);
            }
        }
    })
    .detach();
}

/// Runs `then` at once if there are no unsaved changes; otherwise asks
/// whether to save them first. Cancel runs nothing.
pub fn confirm_then(
    document: Entity<Document>,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut App) + 'static,
) {
    if !document.read(cx).dirty() {
        then(cx);
        return;
    }
    let name = document.read(cx).presentation().name.clone();
    let answer = window.prompt(
        PromptLevel::Warning,
        &format!("Save changes to \u{201c}{name}\u{201d}?"),
        Some("Your changes will be lost if you don't save them."),
        &["Save", "Don't save", "Cancel"],
        cx,
    );
    cx.spawn(async move |cx| match answer.await {
        Ok(0) => cx.update(|cx| {
            if document.read(cx).path().is_some() {
                if document.update(cx, |d, cx| d.save(cx)) {
                    then(cx);
                }
            } else {
                save_as(document, cx, Some(Box::new(then)));
            }
        }),
        Ok(1) => cx.update(|cx| {
            document.update(cx, |d, _| d.discard_changes());
            then(cx);
        }),
        _ => {}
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
