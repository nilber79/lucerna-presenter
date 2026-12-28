//! Programs that keep their songs in a database: EasyWorship, OpenLP and
//! MediaShout. The files are only read, never changed.

use std::path::{Path, PathBuf};

use lucerna_core::{Item, parts_from_text};
use rusqlite::{Connection, OpenFlags, types::ValueRef};

use crate::{rtf, song::Builder, text};

fn open(path: &Path) -> Result<Connection, String> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| e.to_string())?;
    db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
        .map_err(|_| match std::fs::read(path) {
            // EasyWorship 2009 and older used another kind of database.
            Ok(_) => "not a database Lucerna can read (EasyWorship 6 and later work)".into(),
            Err(e) => e.to_string(),
        })?;
    Ok(db)
}

/// Every row of `sql`, as text.
fn rows(db: &Connection, sql: &str) -> Result<Vec<Vec<String>>, String> {
    let mut statement = db.prepare(sql).map_err(|e| e.to_string())?;
    let columns = statement.column_count();
    let rows = statement
        .query_map([], |row| {
            (0..columns)
                .map(|i| {
                    Ok(match row.get_ref(i)? {
                        ValueRef::Null => String::new(),
                        ValueRef::Integer(n) => n.to_string(),
                        ValueRef::Real(n) => n.to_string(),
                        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => text::decode(bytes),
                    })
                })
                .collect::<Result<Vec<String>, _>>()
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

fn has_table(db: &Connection, name: &str) -> bool {
    db.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND lower(name) = ?1",
        [name],
        |row| row.get::<_, i64>(0),
    )
    .is_ok_and(|n| n > 0)
}

/// EasyWorship 6 and later: titles in `Songs.db`, words in `SongWords.db`
/// beside it. Either one may be picked.
pub(crate) fn easyworship(path: &Path, done: &mut Vec<PathBuf>) -> Result<Vec<Item>, String> {
    let picked = open(path)?;
    if has_table(&picked, "songs") {
        return openlp(path);
    }
    let (songs, words) = if has_table(&picked, "song") {
        let other = beside(path, "songwords.db")
            .ok_or("SongWords.db is needed too: keep it in the same folder")?;
        let words = open(&other)?;
        done.push(other);
        (picked, words)
    } else if has_table(&picked, "word") {
        let other =
            beside(path, "songs.db").ok_or("Songs.db is needed too: keep it in the same folder")?;
        let songs = open(&other)?;
        done.push(other);
        (songs, picked)
    } else if path.extension().is_some_and(|e| e == "sqlite") {
        return Err("Lucerna doesn't know this kind of file".into());
    } else {
        // EasyWorship's folder has other databases (media, themes).
        return Err("no songs in it: pick Songs.db".into());
    };
    let words = rows(&words, "SELECT song_id, words FROM word")?;
    Ok(rows(
        &songs,
        "SELECT rowid, title, author, copyright, reference_number FROM song",
    )?
    .iter()
    .filter_map(|row| {
        let [id, title, author, copyright, ccli] = row.as_slice() else {
            return None;
        };
        let mut song = Builder::new(title.clone());
        song.details.author = author.clone();
        song.details.copyright = copyright.clone();
        song.details.ccli = ccli.clone();
        for (_, words) in words
            .iter()
            .filter_map(|r| Some((r.first()?, r.get(1)?)))
            .filter(|(song, _)| *song == id)
        {
            for part in parts_from_text(&rtf::to_text(words)) {
                song.sing(&part.name, &part.text);
            }
        }
        song.finish()
    })
    .collect())
}

fn beside(path: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name))
        })
}

/// OpenLP's `songs.sqlite`.
pub(crate) fn openlp(path: &Path) -> Result<Vec<Item>, String> {
    let db = open(path)?;
    if !has_table(&db, "songs") {
        return Err("no songs in it".into());
    }
    let authors = rows(
        &db,
        "SELECT s.song_id, a.display_name FROM authors_songs s JOIN authors a ON a.id = s.author_id",
    )
    .unwrap_or_default();
    let topics = rows(
        &db,
        "SELECT s.song_id, t.name FROM songs_topics s JOIN topics t ON t.id = s.topic_id",
    )
    .unwrap_or_default();
    let of = |list: &[Vec<String>], id: &str| -> Vec<String> {
        list.iter()
            .filter(|r| r.first().is_some_and(|i| i == id))
            .filter_map(|r| r.get(1).cloned())
            .collect()
    };
    Ok(rows(
        &db,
        "SELECT id, title, lyrics, verse_order, copyright, ccli_number FROM songs",
    )?
    .iter()
    .filter_map(|row| {
        let [id, title, lyrics, order, copyright, ccli] = row.as_slice() else {
            return None;
        };
        let mut song = Builder::new(title.clone());
        song.details.author = of(&authors, id).join(", ");
        song.details.copyright = copyright.clone();
        song.details.ccli = ccli.clone();
        song.tags = of(&topics, id);
        let document = roxmltree::Document::parse(lyrics).ok()?;
        for verse in document.descendants().filter(|n| n.has_tag_name("verse")) {
            let kind = verse.attribute("type").unwrap_or("v");
            let number = verse.attribute("label").unwrap_or_default();
            let words: String = verse
                .descendants()
                .filter(|n| n.is_text())
                .filter_map(|n| n.text())
                .collect();
            song.sing(&format!("{kind}{number}"), &openlp_words(&words));
        }
        song.order(order.split_whitespace());
        song.finish()
    })
    .collect())
}

/// Leaves out OpenLP's marks: `{b}` for bold, and `[---]` for a new slide.
/// Chords stay in their brackets.
fn openlp_words(words: &str) -> String {
    let words = words.replace("[---]", "\n\n").replace("[--}{--]", "\n\n");
    let mut out = String::new();
    let mut until = None;
    for c in words.chars() {
        match (until, c) {
            (Some(end), c) if c == end => until = None,
            (Some(_), _) => {}
            (None, '{') => until = Some('}'),
            (None, c) => out.push(c),
        }
    }
    let lines: Vec<String> = out.lines().map(crate::text::only_chords).collect();
    lines.join("\n")
}

/// MediaShout 6's song library, a Microsoft Access file.
pub(crate) fn mediashout(path: &Path) -> Result<Vec<Item>, String> {
    let table = |name: &str| -> Result<Vec<Vec<(String, String)>>, String> {
        let bad = |e: jetdb::FileError| format!("the database can't be read: {e}");
        let mut reader = jetdb::PageReader::open(path).map_err(bad)?;
        let catalog = jetdb::read_catalog(&mut reader).map_err(bad)?;
        let entry = catalog
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
            .ok_or("no songs in it")?;
        let def = jetdb::read_table_def(&mut reader, &entry.name, entry.table_page).map_err(bad)?;
        let read = jetdb::read_table_rows(&mut reader, &def).map_err(bad)?;
        Ok(read
            .rows
            .iter()
            .map(|row| {
                def.columns
                    .iter()
                    .zip(row)
                    .map(|(column, value)| (column.name.to_lowercase(), cell(value)))
                    .collect()
            })
            .collect())
    };
    let get = |row: &[(String, String)], key: &str| -> String {
        row.iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let songs = table("Songs")?;
    let verses = table("Verses")?;
    Ok(songs
        .iter()
        .filter_map(|row| {
            let mut song = Builder::new(get(row, "title"));
            song.details.author = get(row, "author");
            song.details.copyright = get(row, "copyright");
            song.details.ccli = get(row, "ccli");
            let id = get(row, "record");
            let mut verses: Vec<_> = verses.iter().filter(|v| get(v, "record") == id).collect();
            verses.sort_by_key(|v| get(v, "number").parse::<i64>().unwrap_or(0));
            for verse in verses {
                let (label, words) = text::label_above(&rtf::to_text(&get(verse, "text")));
                if !words.trim().is_empty() {
                    song.sing(&label, &words);
                }
            }
            song.finish()
        })
        .collect())
}

fn cell(value: &jetdb::data::Value) -> String {
    use jetdb::data::Value;
    match value {
        Value::Text(text) => text.clone(),
        Value::Byte(n) => n.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Long(n) => n.to_string(),
        _ => String::new(),
    }
}
