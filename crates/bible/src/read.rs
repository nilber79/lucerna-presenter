//! Reading the files translations come in: USFX, OSIS, Zefania, OpenSong
//! and the like, whose elements have different names for the same things,
//! and FreeShow's own.

use roxmltree::{Document, Node, ParsingOptions};
use serde_json::Value;

use crate::{Bible, Book, books};

/// Reads a translation from a file's text. `name` is the file's name,
/// used when the file doesn't say what it is.
pub fn read(name: &str, text: &str) -> Result<Bible, String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut bible = if text.trim_start().starts_with(['{', '[']) {
        json(text)?
    } else {
        xml(text)?
    };
    bible
        .books
        .retain(|b| b.chapters.iter().any(|c| !c.is_empty()));
    if bible.books.is_empty() {
        return Err("There are no Bible verses in this file".into());
    }
    bible.books.sort_by_key(|b| {
        books::KNOWN
            .iter()
            .position(|k| k.code == b.code)
            .unwrap_or(books::KNOWN.len())
    });
    if bible.name.trim().is_empty() {
        bible.name = name.to_string();
    }
    if bible.short.trim().is_empty() {
        bible.short = initials(&bible.name);
    }
    Ok(bible)
}

/// "KJV" from "King James Version"; a short name stays as it is.
fn initials(name: &str) -> String {
    if name.chars().count() <= 8 {
        return name.to_string();
    }
    name.split(|c: char| !c.is_alphanumeric())
        .filter_map(|w| w.chars().next())
        .filter(|c| c.is_uppercase())
        .take(6)
        .collect()
}

struct Reader {
    bible: Bible,
    chapter: usize,
    /// The verse being read.
    verse: Option<usize>,
}

/// The number at the start of `text`, such as 16 in "16-17".
fn leading_number(text: &str) -> Option<usize> {
    let digits: String = text
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok().filter(|n| (1..=200).contains(n))
}

/// The number an element gives itself: `n="3"`, `id="3"` or, in OSIS,
/// the last part of "John.3.16".
fn number(node: Node) -> Option<usize> {
    ["n", "number", "vnumber", "cnumber", "id"]
        .iter()
        .find_map(|a| leading_number(node.attribute(*a)?))
        .or_else(|| {
            let id = node.attribute("osisID").or(node.attribute("sID"))?;
            leading_number(id.split_whitespace().next()?.rsplit('.').next()?)
        })
}

impl Reader {
    fn start_book(&mut self, code: usize, name: Option<String>) {
        let known = &books::KNOWN[code];
        self.add_book(known.code.into(), name.unwrap_or(known.name.into()));
    }

    fn add_book(&mut self, code: String, name: String) {
        self.chapter = 0;
        self.verse = None;
        self.bible.books.push(Book {
            code,
            name,
            chapters: Vec::new(),
        });
    }

    fn put(&mut self, text: &str) {
        let (Some(verse), Some(book)) = (self.verse, self.bible.books.last_mut()) else {
            return;
        };
        if self.chapter == 0 {
            return;
        }
        if book.chapters.len() < self.chapter {
            book.chapters.resize(self.chapter, Vec::new());
        }
        let verses = &mut book.chapters[self.chapter - 1];
        if verses.len() < verse {
            verses.resize(verse, String::new());
        }
        verses[verse - 1].push_str(text);
    }

    /// A book's element: which it is and what the file calls it.
    fn book(&mut self, node: Node) {
        let name = ["bname", "name", "n"]
            .iter()
            .find_map(|a| node.attribute(*a))
            .filter(|n| leading_number(n).is_none() || n.contains(char::is_alphabetic))
            .map(str::to_string);
        let name = name.or_else(|| {
            node.children()
                .find(|c| c.has_tag_name("h"))
                .and_then(|h| h.text())
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
        });
        let by_code = ["osisID", "id", "code", "bsname"]
            .iter()
            .find_map(|a| node.attribute(*a))
            .and_then(books::known);
        let by_name = || name.as_deref().and_then(books::known);
        let by_number = || {
            ["bnumber", "number", "n", "id"]
                .iter()
                .find_map(|a| leading_number(node.attribute(*a)?))
                .map(|n| n - 1)
                .filter(|n| *n < books::KNOWN.len())
        };
        match by_code.or_else(by_name).or_else(by_number) {
            Some(known) => self.start_book(known, name),
            None => {
                let id = node.attribute("id").or(node.attribute("osisID"));
                let name = name.or(id.map(str::to_string)).unwrap_or_default();
                self.add_book(id.unwrap_or(&name).to_string(), name);
            }
        }
    }

    fn walk(&mut self, node: Node) {
        for child in node.children() {
            if let Some(text) = child.text().filter(|_| child.is_text()) {
                self.put(text);
                continue;
            }
            if !child.is_element() {
                continue;
            }
            let tag = child.tag_name().name().to_lowercase();
            let style = child
                .attribute("style")
                .or(child.attribute("sfm"))
                .unwrap_or_default();
            match tag.as_str() {
                // Notes, headings and what is about the file.
                "f" | "x" | "fn" | "note" | "title" | "h" | "id" | "ide" | "toc" | "rem"
                | "fig" | "s" | "cp" | "ca" | "vp" | "header" | "information" | "work"
                | "languagecode" | "caption" => {}
                "p" if ["mt", "ms", "mr", "is", "ip", "io", "sr", "sp"]
                    .iter()
                    .any(|s| style.starts_with(s))
                    || style == "r"
                    || style == "s"
                    || style == "d" => {}
                "biblebook" | "book" => {
                    self.book(child);
                    self.walk(child);
                }
                // In OpenSong a book; in USFX an empty line.
                "b" if child.has_attribute("n") => {
                    self.book(child);
                    self.walk(child);
                }
                "div" if child.attribute("type") == Some("book") => {
                    self.book(child);
                    self.walk(child);
                }
                "c" | "chapter" => {
                    if !child.has_attribute("eID") {
                        self.chapter = number(child).unwrap_or(self.chapter + 1);
                        self.verse = None;
                    }
                    self.walk(child);
                }
                "v" | "vers" | "verse" => {
                    if child.has_attribute("eID") {
                        self.verse = None;
                        continue;
                    }
                    self.verse = number(child);
                    if child.has_children() {
                        self.walk(child);
                        self.verse = None;
                    }
                }
                "ve" => self.verse = None,
                "p" | "q" | "l" | "lg" | "lb" | "b" | "br" | "table" | "tr" | "tc" => {
                    self.put(" ");
                    self.walk(child);
                    self.put(" ");
                }
                _ => self.walk(child),
            }
        }
    }
}

/// One space between words, none around, and no paragraph signs.
fn tidy(text: &str) -> String {
    text.replace('\u{b6}', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn xml(text: &str) -> Result<Bible, String> {
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let document = Document::parse_with_options(text, options)
        .map_err(|e| format!("The file is damaged: {e}"))?;
    let root = document.root_element();
    let mut reader = Reader {
        bible: Bible::default(),
        chapter: 0,
        verse: None,
    };
    reader.walk(root);
    let mut bible = reader.bible;
    // What the file says about itself.
    let said = |names: &[&str]| {
        names
            .iter()
            .find_map(|n| root.attribute(*n))
            .map(str::to_string)
            .or_else(|| {
                let about = root.descendants().find(|n| {
                    matches!(
                        n.tag_name().name().to_lowercase().as_str(),
                        "information" | "work"
                    )
                })?;
                about
                    .children()
                    .find(|n| names.contains(&n.tag_name().name().to_lowercase().as_str()))
                    .and_then(|n| n.text())
                    .map(tidy)
            })
            .unwrap_or_default()
    };
    bible.name = said(&["biblename", "translation", "title", "name"]);
    bible.short = said(&["abbreviation", "identifier"]);
    if bible.short.chars().count() > 8 {
        bible.short.clear();
    }
    bible.rights = said(&["rights", "copyright", "info"]);
    for book in &mut bible.books {
        for verse in book.chapters.iter_mut().flatten() {
            *verse = tidy(verse);
        }
    }
    Ok(bible)
}

/// FreeShow keeps a translation as JSON, by itself or after its id.
fn json(text: &str) -> Result<Bible, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| format!("The file is damaged: {e}"))?;
    let root = match &value {
        Value::Array(parts) => parts.iter().find(|p| p["books"].is_array()),
        other => Some(other),
    };
    let books = root
        .and_then(|r| r["books"].as_array())
        .ok_or("Lucerna doesn't know this kind of file")?;
    let root = root.unwrap_or(&value);
    let word = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let count = |v: &Value| {
        v.as_u64()
            .map(|n| n as usize)
            .or_else(|| leading_number(v.as_str()?))
    };
    let mut reader = Reader {
        bible: Bible {
            name: word(&root["name"]),
            short: word(&root["metadata"]["abbreviation"]),
            rights: word(&root["metadata"]["copyright"]),
            ..Bible::default()
        },
        chapter: 0,
        verse: None,
    };
    for (at, book) in books.iter().enumerate() {
        let name = Some(word(&book["name"])).filter(|n| !n.is_empty());
        let known = [&book["id"], &book["abbreviation"], &book["name"]]
            .iter()
            .find_map(|v| books::known(v.as_str()?))
            .or_else(|| count(&book["number"]).and_then(|n| n.checked_sub(1)))
            .unwrap_or(at);
        if known < books::KNOWN.len() {
            reader.start_book(known, name);
        } else {
            let name = name.unwrap_or_default();
            reader.add_book(name.clone(), name);
        }
        for (at, chapter) in book["chapters"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            reader.chapter = count(&chapter["number"]).unwrap_or(at + 1).clamp(1, 200);
            for (at, verse) in chapter["verses"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                reader.verse = Some(count(&verse["number"]).unwrap_or(at + 1).clamp(1, 200));
                let text = verse["text"].as_str().or(verse["value"].as_str());
                reader.put(&tidy(text.unwrap_or_default()));
            }
        }
    }
    Ok(reader.bible)
}
