//! The list of runs of show: every `.lucerna` file in a folder, read just
//! enough to show its name, date, size and tags.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{EXTENSION, StorageError};

/// A run of show as a list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShowEntry {
    /// The file.
    pub path: PathBuf,
    /// Its name: the file's name without the extension.
    pub name: String,
    /// The day it is for, as "2026-12-27".
    pub date: Option<String>,
    /// The operator's words for finding it.
    pub tags: Vec<String>,
    /// What is in it: each row's name, and "Song", "Heading", "Action",
    /// "Playlist", "Video", "Web page" or "Presentation".
    pub rows: Vec<(String, &'static str)>,
    /// When the file last changed, in seconds since 1970.
    pub changed: u64,
}

impl ShowEntry {
    /// Whether every word of `query` is in the name, date, tags or rows,
    /// ignoring case. An empty query matches everything.
    pub fn matches(&self, query: &str) -> bool {
        let mut haystack = format!(
            "{} {} {}",
            self.name,
            self.date.as_deref().unwrap_or_default(),
            self.tags.join(" ")
        );
        for (name, _) in &self.rows {
            haystack.push(' ');
            haystack.push_str(name);
        }
        let haystack = haystack.to_lowercase();
        query
            .to_lowercase()
            .split_whitespace()
            .all(|word| haystack.contains(word))
    }

    /// How many rows it has, headings aside.
    pub fn size(&self) -> usize {
        self.rows.iter().filter(|(_, k)| *k != "Heading").count()
    }
}

#[derive(Deserialize)]
struct Head {
    presentation: HeadShow,
}

#[derive(Deserialize)]
struct HeadShow {
    #[serde(default)]
    items: Vec<HeadItem>,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct HeadItem {
    name: String,
    #[serde(default)]
    song: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    row: Option<crate::format::RowData>,
    #[serde(default)]
    slides: Vec<HeadSlide>,
}

#[derive(Deserialize)]
struct HeadSlide {
    #[serde(default)]
    elements: Vec<serde::de::IgnoredAny>,
    #[serde(default)]
    background: Option<crate::format::MediaData>,
}

/// Reads one file's entry; `None` if it isn't a readable run of show.
pub fn read(path: &Path) -> Option<ShowEntry> {
    let bytes = std::fs::read(path).ok()?;
    let head: Head = serde_json::from_slice(&bytes).ok()?;
    let changed = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    use crate::format::RowData;
    Some(ShowEntry {
        path: path.to_path_buf(),
        name: path.file_stem()?.to_string_lossy().into_owned(),
        date: head.presentation.date,
        tags: head.presentation.tags,
        rows: head
            .presentation
            .items
            .into_iter()
            .map(|i| {
                let kind = match i.row {
                    Some(RowData::Header) => "Heading",
                    Some(RowData::Action(_)) => "Action",
                    Some(RowData::Playlist(_)) => "Playlist",
                    None if i.song.is_some() => "Song",
                    None => match &i.slides[..] {
                        // One video or page and nothing else.
                        [
                            HeadSlide {
                                background: Some(b),
                                elements,
                            },
                        ] if elements.is_empty() && !b.looping => {
                            if b.path.contains("://") {
                                "Web page"
                            } else {
                                "Video"
                            }
                        }
                        _ => "Presentation",
                    },
                };
                (i.name, kind)
            })
            .collect(),
        changed,
    })
}

/// Every run of show in `folder`, and those of `others` (recent files kept
/// elsewhere), the newest first.
pub fn list(folder: &Path, others: &[PathBuf]) -> Vec<ShowEntry> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
        })
        .collect();
    for other in others {
        if !paths.contains(other) {
            paths.push(other.clone());
        }
    }
    let mut entries: Vec<ShowEntry> = paths.iter().filter_map(|p| read(p)).collect();
    entries.sort_by(|a, b| b.changed.cmp(&a.changed).then(a.name.cmp(&b.name)));
    entries
}

/// `name` as a file name: without characters file systems refuse.
pub fn file_stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').trim();
    if cleaned.is_empty() {
        "Run of show".into()
    } else {
        cleaned.into()
    }
}

/// A path in `folder` for a run of show called `name` that no file has
/// yet: "Sunday", "Sunday 2" and so on.
pub fn free_path(folder: &Path, name: &str) -> PathBuf {
    let stem = file_stem(name);
    let mut path = folder.join(format!("{stem}.{EXTENSION}"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{stem} {n}.{EXTENSION}"));
        n += 1;
    }
    path
}

/// Moves `path` into `bin` (Lucerna's own folder of deleted files), so a
/// deleted run of show can still be found.
pub fn discard(path: &Path, bin: &Path) -> Result<(), StorageError> {
    std::fs::create_dir_all(bin).map_err(|e| StorageError::io(e, bin))?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let to = free_path(bin, &name);
    if std::fs::rename(path, &to).is_err() {
        std::fs::copy(path, &to).map_err(|e| StorageError::io(e, &to))?;
        std::fs::remove_file(path).map_err(|e| StorageError::io(e, path))?;
    }
    Ok(())
}

/// Moves a media file, or a folder of them, into `bin` under its own name.
pub fn discard_media(path: &Path, bin: &Path) -> Result<(), StorageError> {
    std::fs::create_dir_all(bin).map_err(|e| StorageError::io(e, bin))?;
    let name = path
        .file_name()
        .map(Path::new)
        .unwrap_or(Path::new("Media"));
    let (stem, ending) = match name.extension().filter(|_| path.is_file()) {
        Some(ending) => (
            name.file_stem().unwrap_or_default().to_string_lossy(),
            format!(".{}", ending.to_string_lossy()),
        ),
        None => (name.to_string_lossy(), String::new()),
    };
    let mut to = bin.join(name);
    let mut n = 2;
    while to.exists() {
        to = bin.join(format!("{stem} {n}{ending}"));
        n += 1;
    }
    if std::fs::rename(path, &to).is_ok() {
        return Ok(());
    }
    // Lucerna's own folder can be on another drive.
    copy_all(path, &to)?;
    let gone = if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    gone.map_err(|e| StorageError::io(e, path))
}

fn copy_all(from: &Path, to: &Path) -> Result<(), StorageError> {
    if !from.is_dir() {
        std::fs::copy(from, to).map_err(|e| StorageError::io(e, from))?;
        return Ok(());
    }
    std::fs::create_dir_all(to).map_err(|e| StorageError::io(e, to))?;
    for entry in std::fs::read_dir(from).map_err(|e| StorageError::io(e, from))? {
        let entry = entry.map_err(|e| StorageError::io(e, from))?;
        copy_all(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

/// Every file of Lucerna's in `folder` and the folders inside it.
pub fn files_below(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(files_below(&path));
        } else if path
            .extension()
            .is_some_and(|e| e.to_string_lossy().starts_with("luc"))
        {
            files.push(path);
        }
    }
    files
}

/// The first of `files` that mentions the media at `path`: a file, or a
/// folder with something in it. It looks for the name with the folder it is
/// in, as files write it on any system.
pub fn first_user_of<'a>(path: &Path, files: &'a [PathBuf]) -> Option<&'a Path> {
    let part = |p: Option<&std::ffi::OsStr>| {
        let text = serde_json::to_string(&p.unwrap_or_default().to_string_lossy());
        let text = text.unwrap_or_default();
        // Without the quotes around it.
        text.get(1..text.len().saturating_sub(1))
            .unwrap_or_default()
            .to_string()
    };
    let (folder, name) = (
        part(path.parent().and_then(Path::file_name)),
        part(path.file_name()),
    );
    let end = |slash: &str| {
        if path.is_dir() {
            slash.to_string()
        } else {
            "\"".into()
        }
    };
    let wanted = ["/", "\\\\"].map(|s| format!("{folder}{s}{name}{}", end(s)));
    files.iter().map(PathBuf::as_path).find(|file| {
        std::fs::read_to_string(file).is_ok_and(|text| wanted.iter().any(|w| text.contains(w)))
    })
}

/// Copies `path` into `folder` with the time in its name and keeps the
/// newest `keep` copies of it.
pub fn back_up(path: &Path, folder: &Path, stamp: &str, keep: usize) -> Result<(), StorageError> {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let folder = folder.join(file_stem(&stem));
    std::fs::create_dir_all(&folder).map_err(|e| StorageError::io(e, &folder))?;
    let to = folder.join(format!("{stem} {stamp}.{EXTENSION}"));
    std::fs::copy(path, &to).map_err(|e| StorageError::io(e, &to))?;
    let mut copies: Vec<PathBuf> = std::fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    copies.sort();
    while copies.len() > keep {
        let _ = std::fs::remove_file(copies.remove(0));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use lucerna_core::{Item, ItemKind, Presentation, Song, SongPart};

    use super::*;

    #[test]
    fn media_in_use_is_found_and_deleted_media_kept() {
        let dir = tempfile::tempdir().unwrap();
        let lesson = dir.path().join("Media").join("Lesson \"1\"");
        std::fs::create_dir_all(&lesson).unwrap();
        let (used, unused) = (lesson.join("Intro.mp4"), lesson.join("Intro.mp4.mp4"));
        std::fs::write(&used, "a").unwrap();
        std::fs::write(&unused, "b").unwrap();
        let show = dir.path().join("Sunday.lucerna");
        let mut slide = lucerna_core::Slide::text(1, "x");
        slide.background = Some(lucerna_core::MediaRef::looping(used.to_string_lossy()));
        let item = Item::new(1, "Lesson", vec![slide]);
        crate::save(&show, &Presentation::new(1, "Sunday", vec![item])).unwrap();
        let files = [dir.path().join("gone.lucerna"), show.clone()];
        assert_eq!(first_user_of(&used, &files), Some(show.as_path()));
        assert_eq!(first_user_of(&lesson, &files), Some(show.as_path()));
        assert_eq!(first_user_of(&unused, &files), None);
        // As a file from Windows has it.
        std::fs::write(&show, r#"{"path": "C:\\Media\\Lesson \"1\"\\Intro.mp4"}"#).unwrap();
        assert_eq!(first_user_of(&used, &files), Some(show.as_path()));

        let bin = dir.path().join("Deleted");
        discard_media(&unused, &bin).unwrap();
        std::fs::write(&unused, "c").unwrap();
        discard_media(&unused, &bin).unwrap();
        discard_media(&lesson, &bin).unwrap();
        assert!(bin.join("Intro.mp4.mp4").exists());
        assert!(bin.join("Intro.mp4 2.mp4").exists());
        assert!(bin.join("Lesson \"1\"").join("Intro.mp4").exists());
        assert!(!lesson.exists());
    }

    #[test]
    fn lists_names_dates_and_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = free_path(dir.path(), "Sunday: 27");
        assert!(path.ends_with("Sunday- 27.lucerna"));
        let mut show = Presentation::new(
            1,
            "Sunday",
            vec![
                Item::row(1, "Worship", ItemKind::Header),
                Item::song(2, "Holy", Song::new(vec![SongPart::new("Verse 1", "x")])),
                Item::row(3, "Lights", ItemKind::Action(4)),
            ],
        );
        show.date = Some("2026-12-27".into());
        show.tags = vec!["Youth".into()];
        crate::save(&path, &show).unwrap();
        assert_eq!(crate::open(&path).unwrap(), show);
        let list = list(dir.path(), std::slice::from_ref(&path));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].size(), 2);
        assert_eq!(list[0].rows[0], ("Worship".to_string(), "Heading"));
        assert!(list[0].matches("youth holy"));
        assert!(!list[0].matches("easter"));
        assert!(free_path(dir.path(), "Sunday: 27").ends_with("Sunday- 27 2.lucerna"));
    }

    #[test]
    fn backups_keep_the_newest_and_deleted_files_move() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("A.lucerna");
        crate::save(&path, &Presentation::new(1, "A", vec![])).unwrap();
        let backups = dir.path().join("b");
        for n in 0..5 {
            back_up(&path, &backups, &format!("2026-01-0{n}"), 3).unwrap();
        }
        assert_eq!(std::fs::read_dir(backups.join("A")).unwrap().count(), 3);
        assert!(!backups.join("A").join("A 2026-01-01.lucerna").exists());
        let bin = dir.path().join("bin");
        discard(&path, &bin).unwrap();
        assert!(!path.exists() && bin.join("A.lucerna").exists());
    }
}
