//! Songs and presentations from other programs.
//!
//! [`read`] takes any files, works out what each one is from its extension
//! and contents, and returns ordinary Lucerna items ready for the library.
//! It reads:
//!
//! - ProPresenter 4 to 7 (`.pro4`, `.pro5`, `.pro6`, `.pro`, and bundles)
//! - EasyWorship 6 and later (`Songs.db` beside `SongWords.db`)
//! - OpenLP (`songs.sqlite`) and OpenLyrics (`.xml`)
//! - OpenSong (files with no extension), Quelea (`.qsp`)
//! - FreeShow (`.show` files and projects)
//! - ChordPro, SongBeamer (`.sng`), VideoPsalm (`.json`, `.vpc`)
//! - MediaShout (`.xml`, `.mdb`), plain text and spreadsheets as CSV
//!
//! What a file can't tell is left out; what can't be read is listed in
//! [`Imported::skipped`] with the reason, so nothing disappears silently.

use std::path::{Path, PathBuf};

use lucerna_core::Item;

mod databases;
pub mod decks;
mod freeshow;
pub mod online;
pub mod planning;
mod powerpoint;
mod propresenter;
mod rtf;
mod song;
mod text;
mod videopsalm;
mod wire;
pub mod words;
mod xml;

pub use rtf::to_text as rtf_to_text;

/// What came out of some files.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Imported {
    /// The songs and presentations, in the order found.
    pub items: Vec<Item>,
    /// Files that gave nothing: the file's name and why.
    pub skipped: Vec<(String, String)>,
}

/// Biggest file read. Song files are small; this stops a video picked by
/// mistake from filling the memory.
const BIGGEST: u64 = 512 * 1024 * 1024;

/// Reads songs and presentations from `paths`. Folders are searched for
/// files this crate knows; other files in them are passed over quietly.
pub fn read(paths: &[PathBuf]) -> Imported {
    let mut out = Imported::default();
    let mut done: Vec<PathBuf> = Vec::new();
    for path in paths {
        if path.is_dir() {
            let mut files = Vec::new();
            files_in(path, 0, &mut files);
            files.sort();
            if files.is_empty() {
                out.skipped
                    .push((name_of(path), "nothing in it Lucerna can read".into()));
            }
            for file in files {
                one(&file, true, &mut out, &mut done);
            }
        } else {
            one(path, false, &mut out, &mut done);
        }
    }
    for (index, item) in out.items.iter_mut().enumerate() {
        item.id = lucerna_core::ItemId(index as u64 + 1);
    }
    out
}

fn files_in(folder: &Path, depth: usize, files: &mut Vec<PathBuf>) {
    let Ok(dir) = std::fs::read_dir(folder) else {
        return;
    };
    for path in dir.flatten().map(|e| e.path()) {
        let hidden = name_of(&path).starts_with('.');
        if hidden {
            continue;
        }
        // Links aren't followed, so a loop of folders ends.
        if path.is_dir() && !path.is_symlink() {
            if depth < 8 {
                files_in(&path, depth + 1, files);
            }
        } else if known(&extension(&path)) {
            files.push(path);
        }
    }
}

/// Whether files with this extension are worth trying in a folder.
fn known(extension: &str) -> bool {
    matches!(
        extension,
        "" | "pro"
            | "pro4"
            | "pro5"
            | "pro6"
            | "probundle"
            | "pro6x"
            | "proplaylist"
            | "db"
            | "sqlite"
            | "mdb"
            | "xml"
            | "openlyrics"
            | "qsp"
            | "show"
            | "project"
            | "json"
            | "vpc"
            | "sng"
            | "cho"
            | "crd"
            | "chopro"
            | "chordpro"
            | "txt"
            | "csv"
    )
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn one(path: &Path, quiet: bool, out: &mut Imported, done: &mut Vec<PathBuf>) {
    if done.iter().any(|d| d == path) {
        return;
    }
    done.push(path.to_path_buf());
    let read = match extension(path).as_str() {
        "db" => databases::easyworship(path, done),
        "sqlite" => databases::openlp(path),
        "mdb" => databases::mediashout(path),
        _ => std::fs::metadata(path)
            .and_then(|m| {
                if m.len() > BIGGEST {
                    return Err(std::io::Error::other("the file is too big for a song"));
                }
                std::fs::read(path)
            })
            .map_err(|e| e.to_string())
            .and_then(|bytes| contents(&name_of(path), &bytes, 0)),
    };
    match read {
        Ok(items) if !items.is_empty() => out.items.extend(items),
        Ok(_) if quiet => {}
        Ok(_) => out.skipped.push((name_of(path), "no words in it".into())),
        Err(_) if quiet && extension(path).is_empty() => {}
        Err(why) => out.skipped.push((name_of(path), why)),
    }
}

/// Reads one file's bytes. `depth` counts files inside files.
fn contents(name: &str, bytes: &[u8], depth: u8) -> Result<Vec<Item>, String> {
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = extension(path);
    if bytes.starts_with(b"PK\x03\x04") {
        return archive(bytes, depth);
    }
    match extension.as_str() {
        "pro" => return propresenter::seven(&stem, bytes),
        "docx" | "doc" | "pptx" | "ppt" | "pdf" | "key" => {
            return Err("not a song file".into());
        }
        _ => {}
    }
    let text = text::decode(bytes);
    let start = text.trim_start();
    match extension.as_str() {
        "sng" if !start.starts_with('<') => return Ok(text::songbeamer(&stem, &text)),
        "cho" | "crd" | "chopro" | "chordpro" => return Ok(text::chordpro(&stem, &text)),
        "csv" => return text::csv(&text),
        "show" | "project" => return freeshow::read(&stem, &text),
        "txt" if !start.starts_with('<') => return Ok(text::plain(&stem, &text)),
        _ => {}
    }
    if start.starts_with('<') {
        return xml::read(&stem, &text);
    }
    if start.starts_with(['{', '[']) && matches!(extension.as_str(), "json" | "vpc" | "") {
        return freeshow::read(&stem, &text).or_else(|_| videopsalm::read(&text));
    }
    if extension.is_empty() || !known(&extension) {
        return Err("Lucerna doesn't know this kind of file".into());
    }
    Ok(text::plain(&stem, &text))
}

fn archive(bytes: &[u8], depth: u8) -> Result<Vec<Item>, String> {
    use std::io::Read;
    if depth > 1 {
        return Ok(Vec::new());
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("the bundle can't be opened: {e}"))?;
    let mut items = Vec::new();
    let mut failed = None;
    for index in 0..zip.len() {
        let Ok(file) = zip.by_index(index) else {
            continue;
        };
        let Ok(name) = file.name().map(|n| n.replace('\\', "/")) else {
            continue;
        };
        let name = name.rsplit('/').next().unwrap_or_default().to_string();
        let kind = extension(Path::new(&name));
        if file.is_dir() || name.starts_with('.') || kind.is_empty() || !known(&kind) {
            continue;
        }
        let mut inside = Vec::new();
        if file.take(BIGGEST).read_to_end(&mut inside).is_err() {
            continue;
        }
        match contents(&name, &inside, depth + 1) {
            Ok(found) => items.extend(found),
            Err(why) => failed = Some(why),
        }
    }
    match failed {
        Some(why) if items.is_empty() => Err(why),
        _ => Ok(items),
    }
}
