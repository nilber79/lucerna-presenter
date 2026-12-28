//! The library: presentations (songs and others) saved one per file, so
//! they can be used again in any run of show.
//!
//! Each file is JSON with the `.lucpres` extension, named after the
//! presentation so the folder reads well in a file browser. The file's own
//! `library_id` is what ties it to run-of-show items, so renaming a
//! presentation (which renames its file) keeps the link.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, PoisonError},
    time::SystemTime,
};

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
    /// Every word in it, in small letters, to search in.
    pub words: String,
}

impl Entry {
    /// Whether every word of `query` is in the name, tags, kind or words,
    /// ignoring case. An empty query matches everything.
    pub fn matches(&self, query: &str) -> bool {
        self.rank(query).is_some()
    }

    /// How well `query` fits, or `None` if it doesn't: 0 when it is in the
    /// name, 1 when the tags and kind are needed too, 2 when it is a line
    /// of the words, 3 when its words are only somewhere in there.
    pub fn rank(&self, query: &str) -> Option<u8> {
        let query = query.to_lowercase();
        let query = query.split_whitespace().collect::<Vec<_>>();
        let has_all = |text: &str| query.iter().all(|word| text.contains(word));
        let mut text = self.name.to_lowercase();
        if has_all(&text) {
            return Some(0);
        }
        text += &format!(" {} {}", self.kind, self.tags.join(" ")).to_lowercase();
        if has_all(&text) {
            return Some(1);
        }
        if self.words.contains(&query.join(" ")) {
            return Some(2);
        }
        text += " ";
        text += &self.words;
        has_all(&text).then_some(3)
    }
}

/// The entries that seem to be the same thing saved more than once, in
/// groups by place in `entries`: two of a kind with the same name, apart
/// from a number or "copy" at its end, or with the same words.
pub fn twins(entries: &[Entry]) -> Vec<Vec<usize>> {
    let plain = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .replace(['\'', '\u{2019}'], "")
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let name = |entry: &Entry| {
        let mut words = plain(&entry.name);
        while words.len() > 1
            && words
                .last()
                .is_some_and(|w| w == "copy" || (w.len() == 1 && w.chars().all(|c| c.is_numeric())))
        {
            words.pop();
        }
        words.join(" ")
    };
    let mut groups: Vec<Vec<usize>> = Vec::new();
    // The group each name and each text is in.
    let mut known: HashMap<(&str, bool, String), usize> = HashMap::new();
    for (index, entry) in entries.iter().enumerate() {
        let text = plain(&entry.words).join(" ");
        let mut keys = vec![(entry.kind, false, name(entry))];
        // A few words can be the same by chance.
        if text.len() > 40 {
            keys.push((entry.kind, true, text));
        }
        let mut into: Vec<usize> = keys.iter().filter_map(|k| known.get(k).copied()).collect();
        into.sort_unstable();
        into.dedup();
        let group = into.first().copied().unwrap_or_else(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        // It can bring two groups together.
        for &other in into.iter().skip(1) {
            let moved = std::mem::take(&mut groups[other]);
            groups[group].extend(moved);
            for at in known.values_mut().filter(|at| **at == other) {
                *at = group;
            }
        }
        groups[group].push(index);
        known.extend(keys.into_iter().map(|k| (k, group)));
    }
    groups.retain(|g| g.len() > 1);
    groups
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
    // What it is in a plan belongs to the run of show.
    let mut item = item.clone();
    item.planned = None;
    write_file(&path, folder, &item)?;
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

/// What was read from each file, with its size and when it was changed, so
/// a big library isn't read again after every edit.
static READ: LazyLock<Mutex<HashMap<PathBuf, Read>>> = LazyLock::new(Mutex::default);
type Read = (u64, SystemTime, Entry);

/// Every presentation in the library folder, sorted by name. Files that
/// can't be read are left out.
pub fn list(folder: &Path) -> Vec<Entry> {
    let Ok(dir) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    let mut entries: Vec<Entry> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(EXTENSION))
        .filter_map(|path| {
            let about = std::fs::metadata(&path).ok()?;
            let changed = about.modified().ok()?;
            if let Some((size, at, entry)) = read.get(&path)
                && *size == about.len()
                && *at == changed
            {
                return Some(entry.clone());
            }
            let entry = entry(&path)?;
            read.insert(path, (about.len(), changed, entry.clone()));
            Some(entry)
        })
        .collect();
    entries.sort_by_key(|e| e.name.to_lowercase());
    entries
}

fn entry(path: &Path) -> Option<Entry> {
    let item = open(path).ok()?;
    Some(Entry {
        path: path.to_path_buf(),
        library_id: item.library_id.clone()?,
        name: item.name.clone(),
        kind: item.kind_name(),
        tags: item.tags.clone(),
        first_line: first_line(&item),
        words: words(&item),
    })
}

/// Everything `item` says, in small letters with single spaces.
fn words(item: &Item) -> String {
    let text = match &item.song {
        Some(song) => song
            .parts
            .iter()
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        None => item.slides_text(),
    };
    text.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Adds new presentations, each with its `library_id` set. One whose name
/// and words are in the library already is passed over. Returns the files
/// of the ones added and how many were there before.
pub fn add_new(folder: &Path, items: &[Item]) -> Result<(Vec<PathBuf>, usize), StorageError> {
    std::fs::create_dir_all(folder).map_err(|e| StorageError::io(e, folder))?;
    let known = list(folder);
    let mut there: HashSet<(String, String)> = known
        .iter()
        .map(|e| (e.name.to_lowercase(), e.words.clone()))
        .collect();
    let mut names: HashSet<String> = std::fs::read_dir(folder)
        .map_err(|e| StorageError::io(e, folder))?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_lowercase())
        .collect();
    let mut added = Vec::new();
    let mut before = 0;
    for item in items {
        if !there.insert((item.name.to_lowercase(), words(item))) {
            before += 1;
            continue;
        }
        let first = file_name(&item.name);
        let stem = first.trim_end_matches(&format!(".{EXTENSION}")).to_string();
        let mut name = first;
        let mut n = 2;
        while !names.insert(name.to_lowercase()) {
            name = format!("{stem} ({n}).{EXTENSION}");
            n += 1;
        }
        let path = folder.join(name);
        write_file(&path, folder, item)?;
        added.push(path);
    }
    Ok((added, before))
}

fn write_file(path: &Path, folder: &Path, item: &Item) -> Result<(), StorageError> {
    let file = LibraryFile {
        schema_version: CURRENT_VERSION,
        presentation: ItemData::from_core(item, &|media| paths::to_stored(media, folder)),
    };
    let json = serde_json::to_vec_pretty(&file).map_err(StorageError::encode)?;
    write::replace(path, &json)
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
            .map(str::to_string)
            .unwrap_or_else(|| match item.slides.len() {
                1 => "1 slide".into(),
                n => format!("{n} slides"),
            }),
    };
    text.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_is_saved_twice() {
        let entry = |name: &str, kind: &'static str, words: &str| Entry {
            path: name.into(),
            library_id: name.into(),
            name: name.into(),
            kind,
            tags: Vec::new(),
            first_line: String::new(),
            words: words.into(),
        };
        let long = "amazing grace, how sweet the sound that saved someone like me";
        let all = [
            entry("Amazing Grace", "Song", long),
            entry("Amazing Grace 2", "Song", "other words"),
            entry("Amazing Grace", "Presentation", ""),
            entry("Grace", "Song", &long.replace(',', "")),
            entry("Psalm 23", "Song", "short"),
            entry("Psalm 24", "Song", "short"),
        ];
        assert_eq!(twins(&all), [vec![0, 1, 3]]);
    }
}
