//! Linked pictures: a picture on a slide is shown from its file, so when
//! the file changes on disk (re-exported from another program) the slide
//! shows the new picture within a second, on every screen.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use gpui::{App, AppContext, Entity};
use lucerna_core::{ElementKind, PictureFilter, Presentation, Slide};

use crate::{document::Document, live::Live, pictures};

/// How often picture files are looked at.
const EVERY: Duration = Duration::from_secs(1);

/// Picture files shown by a slide, and how they look.
fn pictures_of(slide: &Slide) -> Vec<(PathBuf, PictureFilter)> {
    let on_it = slide.elements.iter().filter_map(|e| match &e.kind {
        ElementKind::Picture(p) => Some((PathBuf::from(&p.path), PictureFilter::default())),
        _ => None,
    });
    let behind = slide
        .background
        .iter()
        .filter(|b| crate::media::is_image(&b.path))
        .map(|b| (PathBuf::from(&b.path), b.filter));
    on_it.chain(behind).collect()
}

/// Picture files shown by a presentation: pictures on slides and picture
/// backgrounds.
fn pictures_in_show(presentation: &Presentation) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = presentation
        .items
        .iter()
        .flat_map(|i| &i.slides)
        .flat_map(pictures_of)
        .map(|(path, _)| path)
        .collect();
    out.sort();
    out.dedup();
    out
}

fn modified(path: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The pictures of the slides that may come next.
fn coming(live: &Live) -> Vec<(PathBuf, PictureFilter)> {
    let snapshot = live.snapshot();
    let (Some(show), Some(cursor)) = (&snapshot.presentation, snapshot.cursor) else {
        return Vec::new();
    };
    let Some(item) = show.items.get(cursor.item) else {
        return Vec::new();
    };
    let before = cursor.slide.checked_sub(1).and_then(|s| item.slides.get(s));
    let after = snapshot
        .next_cursor()
        .and_then(|n| show.slide(n.item, n.slide));
    [before, after]
        .into_iter()
        .flatten()
        .flat_map(pictures_of)
        .collect()
}

/// Starts watching the pictures of `document`'s presentation, and keeps
/// those `live` shows next ready.
pub fn start(document: Entity<Document>, live: Entity<Live>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut seen: HashMap<PathBuf, Option<SystemTime>> = HashMap::new();
        loop {
            cx.background_executor().timer(EVERY).await;
            cx.update(|cx| {
                for (path, filter) in coming(live.read(cx)) {
                    pictures::get_ready(&path.to_string_lossy(), filter, cx);
                }
                pictures::tidy(cx);
            });
            let paths = cx.read_entity(&document, |d, _| pictures_in_show(d.presentation()));
            // Looking at the files happens off the main thread.
            let times: Vec<(PathBuf, Option<SystemTime>)> = cx
                .background_executor()
                .spawn(async move {
                    paths
                        .into_iter()
                        .map(|p| (p.clone(), modified(&p)))
                        .collect()
                })
                .await;
            let mut changed = Vec::new();
            for (path, time) in times {
                match seen.insert(path.clone(), time) {
                    Some(before) if before != time => changed.push(path),
                    _ => {}
                }
            }
            if !changed.is_empty() {
                cx.update(|cx| {
                    for path in changed {
                        pictures::forget(path, cx);
                    }
                    cx.refresh_windows();
                });
            }
        }
    })
    .detach();
}

/// The picture files in `folder`, in the order people number them:
/// SLIDE2 before SLIDE10.
pub fn pictures_in(folder: &std::path::Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && crate::media::is_image(&p.to_string_lossy()))
        .collect();
    out.sort_by_key(|p| {
        natural_key(
            &p.file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default(),
        )
    });
    out
}

/// A sort key that compares runs of digits as numbers.
fn natural_key(name: &str) -> Vec<(u8, u64, String)> {
    let mut key = Vec::new();
    let mut chars = name.chars().peekable();
    while let Some(&c) = chars.peek() {
        let digits = c.is_ascii_digit();
        let mut run = String::new();
        while let Some(&c) = chars.peek() {
            if c.is_ascii_digit() != digits {
                break;
            }
            run.push(c);
            chars.next();
        }
        if digits {
            key.push((0, run.parse().unwrap_or(u64::MAX), String::new()));
        } else {
            key.push((1, 0, run));
        }
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_slides_sort_by_number() {
        let mut names = vec!["SLIDE10.png", "SLIDE2.png", "SLIDE1.png", "Notes.png"];
        names.sort_by_key(|n| natural_key(&n.to_lowercase()));
        assert_eq!(
            names,
            ["Notes.png", "SLIDE1.png", "SLIDE2.png", "SLIDE10.png"]
        );
    }
}
