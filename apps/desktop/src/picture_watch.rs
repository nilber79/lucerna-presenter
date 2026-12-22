//! Linked pictures: a picture on a slide is shown from its file, so when
//! the file changes on disk (re-exported from another program) the slide
//! shows the new picture within a second, on every screen.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use gpui::{App, AppContext, Entity, ImageSource};
use lucerna_core::{ElementKind, Presentation};

use crate::document::Document;

/// How often picture files are looked at.
const EVERY: Duration = Duration::from_secs(1);

/// Picture files shown by a presentation: pictures on slides and picture
/// backgrounds.
fn pictures(presentation: &Presentation) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for slide in presentation.items.iter().flat_map(|i| &i.slides) {
        for e in &slide.elements {
            if let ElementKind::Picture(p) = &e.kind {
                out.push(PathBuf::from(&p.path));
            }
        }
        if let Some(b) = &slide.background
            && crate::media::is_image(&b.path)
        {
            out.push(PathBuf::from(&b.path));
        }
    }
    out.sort();
    out.dedup();
    out
}

fn modified(path: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Starts watching the pictures of `document`'s presentation.
pub fn start(document: Entity<Document>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut seen: HashMap<PathBuf, Option<SystemTime>> = HashMap::new();
        loop {
            cx.background_executor().timer(EVERY).await;
            let paths = cx.read_entity(&document, |d, _| pictures(d.presentation()));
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
                        ImageSource::from(path).remove_asset(cx);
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
