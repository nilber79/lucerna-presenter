//! The library: presentations (songs and others) saved one per file, so
//! they can be used again in any run of show.
//!
//! Each file is JSON with the `.lucpres` extension, named after the
//! presentation so the folder reads well in a file browser. The file's own
//! `library_id` is what ties it to run-of-show items, so renaming a
//! presentation (which renames its file) keeps the link.

use std::path::{Path, PathBuf};

use lucerna_core::Item;
use serde::{Deserialize, Serialize};

use crate::{
    StorageError,
    format::ItemData,
    migrate::{self, CURRENT_VERSION},
    paths, write,
};

/// The extension of library presentation files, without the dot.
pub const EXTENSION: &str = "lucpres";

/// A whole `.lucpres` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryFile {
    /// Format version; see [`CURRENT_VERSION`].
    pub schema_version: u64,
    /// The presentation: an item, with its `library_id` set.
    pub presentation: ItemData,
}

/// A library presentation as the library list shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The file.
    pub path: PathBuf,
    /// Ties run-of-show items to this file.
    pub library_id: String,
    /// The presentation's name.
    pub name: String,
    /// "Song" or "Presentation".
    pub kind: &'static str,
    /// The operator's words for finding it.
    pub tags: Vec<String>,
    /// The first line of words, to tell similar names apart.
    pub first_line: String,
}

impl Entry {
    /// Whether every word of `query` is in the name, tags, kind or first
    /// line, ignoring case. An empty query matches everything.
    pub fn matches(&self, query: &str) -> bool {
        let haystack = format!(
            "{} {} {} {}",
            self.name,
            self.kind,
            self.tags.join(" "),
            self.first_line
        )
        .to_lowercase();
        query
            .to_lowercase()
            .split_whitespace()
            .all(|word| haystack.contains(word))
    }
}

/// The file name for a presentation: its name, without characters file
/// systems refuse.
fn file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').trim();
    let stem = if cleaned.is_empty() {
        "Untitled"
    } else {
        cleaned
    };
    format!("{stem}.{EXTENSION}")
}

/// Saves `item` in the library folder `folder` and returns its file. The
/// item must have a `library_id`. A file for the same presentation under an
/// old name is removed; a different presentation with the same name keeps
/// its file and this one gets a numbered name.
pub fn save(folder: &Path, item: &Item) -> Result<PathBuf, StorageError> {
    let Some(id) = item.library_id.as_deref() else {
        return Err(StorageError::encode("a library presentation needs an id"));
    };
    std::fs::create_dir_all(folder).map_err(|e| StorageError::io(e, folder))?;
    let existing = list(folder);
    let old = existing.iter().find(|e| e.library_id == id);
    let mut name = file_name(&item.name);
    let mut n = 2;
    while existing
        .iter()
        .any(|e| e.library_id != id && file_is(&e.path, &name))
    {
        let stem = name.trim_end_matches(&format!(".{EXTENSION}")).to_string();
        let base = stem.rsplit_once(" (").map_or(stem.as_str(), |(b, _)| b);
        name = format!("{base} ({n}).{EXTENSION}");
        n += 1;
    }
    let path = folder.join(&name);
    let file = LibraryFile {
        schema_version: CURRENT_VERSION,
        presentation: ItemData::from_core(item, &|media| paths::to_stored(media, folder)),
    };
    let json = serde_json::to_vec_pretty(&file).map_err(StorageError::encode)?;
    write::replace(&path, &json)?;
    if let Some(old) = old
        && !file_is(&old.path, &name)
    {
        let _ = std::fs::remove_file(&old.path);
    }
    Ok(path)
}

fn file_is(path: &Path, name: &str) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(name))
}

/// Opens one library presentation.
pub fn open(path: &Path) -> Result<Item, StorageError> {
    let bytes = std::fs::read(path).map_err(|e| StorageError::io(e, path))?;
    let base = path.parent().unwrap_or(Path::new(""));
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(StorageError::corrupt)?;
    let value = migrate::to_current(value, migrate::LIBRARY_MIGRATIONS)?;
    let file: LibraryFile = serde_json::from_value(value).map_err(StorageError::corrupt)?;
    Ok(file
        .presentation
        .into_core(&|media| paths::from_stored(media, base)))
}

/// Every presentation in the library folder, sorted by name. Files that
/// can't be read are left out.
pub fn list(folder: &Path) -> Vec<Entry> {
    let Ok(dir) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(EXTENSION))
        .filter_map(|path| {
            let item = open(&path).ok()?;
            let library_id = item.library_id.clone()?;
            let first_line = first_line(&item);
            Some(Entry {
                path,
                library_id,
                name: item.name.clone(),
                kind: item.kind_name(),
                tags: item.tags.clone(),
                first_line,
            })
        })
        .collect();
    entries.sort_by_key(|e| e.name.to_lowercase());
    entries
}

/// Finds a library presentation by id.
pub fn find(folder: &Path, library_id: &str) -> Option<Item> {
    list(folder)
        .into_iter()
        .find(|e| e.library_id == library_id)
        .and_then(|e| open(&e.path).ok())
}

/// Deletes a library presentation's file.
/// Run-of-show items made from it keep their copy.
pub fn remove(path: &Path) -> Result<(), StorageError> {
    std::fs::remove_file(path).map_err(|e| StorageError::io(e, path))
}

fn first_line(item: &Item) -> String {
    let text = match &item.song {
        Some(song) => song
            .parts
            .iter()
            .flat_map(|p| p.lines())
            .next()
            .unwrap_or_default()
            .to_string(),
        None => item
            .slides_text()
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default()
            .to_string(),
    };
    text.trim().to_string()
}
