//! Bible translations: reading the files they come in, keeping them, and
//! finding passages by reference ("jn 3 16-18") or by their words.
//!
//! Lucerna brings no translation along. The operator gets one, or adds a
//! file of their own.

use std::{
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
    sync::OnceLock,
};

use serde::{Deserialize, Serialize};

mod books;
mod read;
mod reference;

pub use read::read;
pub use reference::{Place, Reference};

/// A translation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bible {
    /// Its name, such as "World English Bible".
    pub name: String,
    /// The letters after a reference, such as "WEB".
    pub short: String,
    /// Who owns it, as its file says.
    pub rights: String,
    /// Its books, in order.
    pub books: Vec<Book>,
    /// Every verse in order as [`plain`] writes it, once it is searched.
    #[serde(skip)]
    pub(crate) plain: OnceLock<Vec<String>>,
}

/// A book of the Bible.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    /// Its code, such as "JHN".
    pub code: String,
    /// Its name in this translation.
    pub name: String,
    /// The verses of each chapter. One the translation leaves out, or that
    /// is printed with the one before, is empty.
    pub chapters: Vec<Vec<String>>,
}

/// A verse of a passage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verse {
    /// Its chapter.
    pub chapter: usize,
    /// Its number.
    pub number: usize,
    /// The number before the next verse's: a later one when verses are
    /// printed together or left out, and `None` for a chapter's last.
    pub until: Option<usize>,
    /// Its words.
    pub text: String,
}

/// Verses of one book, ready to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passage {
    /// The book's name.
    pub book: String,
    /// Its verses, in the order asked for.
    pub verses: Vec<Verse>,
}

/// Where a search found something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// Its reference, such as "John 3:16".
    pub reference: String,
    /// The verse's words.
    pub text: String,
}

impl Bible {
    /// Reads a kept translation.
    pub fn load(path: &Path) -> Result<Bible, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let (about, books) = text.split_once('\n').ok_or("not a Bible")?;
        let mut bible: Bible = serde_json::from_str(about).map_err(|e| e.to_string())?;
        bible.books = serde_json::from_str(books).map_err(|e| e.to_string())?;
        Ok(bible)
    }

    /// Reads what a kept translation is, without its books.
    pub fn about(path: &Path) -> Option<Bible> {
        let mut line = String::new();
        BufReader::new(File::open(path).ok()?)
            .take(100_000)
            .read_line(&mut line)
            .ok()?;
        serde_json::from_str(&line).ok()
    }

    /// The text a translation is kept as: a line about it, and its books.
    pub fn to_text(&self) -> String {
        let about = Bible {
            books: Vec::new(),
            ..self.clone()
        };
        let line = |r: serde_json::Result<String>| r.unwrap_or_default();
        format!(
            "{}\n{}",
            line(serde_json::to_string(&about)),
            line(serde_json::to_string(&self.books))
        )
    }

    /// The verses a reference asks for; `None` if there are none.
    pub fn passage(&self, reference: &Reference) -> Option<Passage> {
        let book = self.books.get(reference.book)?;
        let mut verses = Vec::new();
        for (from, to) in &reference.parts {
            for (c, chapter) in book.chapters.iter().enumerate() {
                for (v, text) in chapter.iter().enumerate() {
                    let at = (c + 1, v + 1);
                    if at >= *from && at <= *to && !text.is_empty() {
                        verses.push(Verse {
                            chapter: at.0,
                            number: at.1,
                            until: chapter[v + 1..]
                                .iter()
                                .position(|t| !t.is_empty())
                                .map(|gap| at.1 + gap),
                            text: text.clone(),
                        });
                    }
                }
            }
        }
        (!verses.is_empty()).then(|| Passage {
            book: book.name.clone(),
            verses,
        })
    }

    /// Every verse in order, written the way it is searched. The first call
    /// takes a moment, so make it off the UI thread.
    pub fn searchable(&self) -> &[String] {
        self.plain.get_or_init(|| {
            let chapters = self.books.iter().flat_map(|b| &b.chapters);
            chapters.flatten().map(|text| plain(text)).collect()
        })
    }

    /// The verses with these words, at most `most`. Those that have them
    /// one after the other as typed come first, then those with all of the
    /// words anywhere. Parts of words only count when nothing better is
    /// there. With quotation marks around them, only the first kind.
    pub fn find(&self, words: &str, most: usize) -> Vec<Hit> {
        let typed = words.trim();
        let quoted = typed.trim_matches(['"', '\u{201c}', '\u{201d}']).len() < typed.len();
        let phrase = plain(typed);
        let wanted: Vec<&str> = phrase.split_whitespace().collect();
        if wanted.iter().map(|w| w.len()).sum::<usize>() < 3 {
            return Vec::new();
        }
        let whole: Vec<String> = wanted.iter().map(|w| format!(" {w} ")).collect();
        let start = phrase.trim_end();
        let mut found: [Vec<Hit>; 4] = Default::default();
        let mut all = self.searchable().iter();
        for book in &self.books {
            for (c, verses) in book.chapters.iter().enumerate() {
                for (v, text) in verses.iter().enumerate() {
                    let Some(words) = all.next() else { break };
                    let rank = if words.contains(phrase.as_str()) {
                        0
                    } else if words.contains(start) {
                        1
                    } else if whole.iter().all(|w| words.contains(w.as_str())) {
                        2
                    } else if wanted.iter().all(|w| words.contains(w)) {
                        3
                    } else {
                        continue;
                    };
                    if found[rank].len() < most {
                        found[rank].push(Hit {
                            reference: format!("{} {}:{}", one(&book.name), c + 1, v + 1),
                            text: text.clone(),
                        });
                    }
                }
            }
        }
        let [exact, begun, all, parts] = found;
        let mut out = exact;
        out.extend(begun);
        if !quoted {
            out.extend(all);
            if out.is_empty() {
                out = parts;
            }
        }
        out.truncate(most);
        out
    }

    /// The verses of a chapter, by their numbers; without those the
    /// translation leaves out.
    pub fn chapter(&self, book: usize, chapter: usize) -> Vec<(usize, &str)> {
        self.books
            .get(book)
            .and_then(|b| b.chapters.get(chapter.checked_sub(1)?))
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, text)| !text.is_empty())
            .map(|(v, text)| (v + 1, text.as_str()))
            .collect()
    }
}

/// Words in small letters with one space around each and no punctuation,
/// so that searching finds them across commas.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push(' ');
    for c in text.chars() {
        match c {
            '\u{2019}' | '\'' => out.push('\''),
            c if c.is_alphanumeric() => out.extend(c.to_lowercase()),
            _ if !out.ends_with(' ') => out.push(' '),
            _ => {}
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

/// One of the Psalms is a Psalm.
fn one(book: &str) -> &str {
    if book == "Psalms" { "Psalm" } else { book }
}

/// "John 3:16–18", for these verses of `book`.
pub fn label(book: &str, verses: &[Verse]) -> String {
    let mut out = one(book).to_string();
    let mut at = 0;
    let mut chapter = 0;
    while at < verses.len() {
        let first = &verses[at];
        // Verses that follow each other, over chapters too.
        let mut end = at;
        while let Some(next) = verses.get(end + 1) {
            let last = &verses[end];
            let follows = if next.chapter == last.chapter {
                last.until
                    .is_some_and(|until| (last.number..=until + 1).contains(&next.number))
            } else {
                last.until.is_none() && next.chapter == last.chapter + 1 && next.number == 1
            };
            // Parts of one verse have the same number.
            if !follows && (next.chapter, next.number) != (last.chapter, last.number) {
                break;
            }
            end += 1;
        }
        let last = &verses[end];
        out.push_str(match chapter {
            0 => " ",
            c if c == first.chapter => ", ",
            _ => "; ",
        });
        if chapter != first.chapter {
            out.push_str(&format!("{}:", first.chapter));
        }
        out.push_str(&first.number.to_string());
        if last.chapter != first.chapter {
            out.push_str(&format!("\u{2013}{}:{}", last.chapter, last.number));
        } else if last.number != first.number {
            out.push_str(&format!("\u{2013}{}", last.number));
        }
        chapter = last.chapter;
        at = end + 1;
    }
    out
}

/// The verses, or parts of long ones, that go on one slide.
pub type SlideVerses = Vec<Verse>;

/// Shares a passage out over slides: `each` verses on a slide, or with 0
/// as many as fit in `room` letters. A verse longer than that is cut
/// where a sentence or a clause ends.
pub fn slides(verses: &[Verse], each: usize, room: usize) -> Vec<SlideVerses> {
    let mut out: Vec<SlideVerses> = Vec::new();
    let mut used = 0;
    let mut whole = 0;
    for verse in verses {
        let pieces = cut(&verse.text, room);
        let long = pieces.len() > 1;
        for text in pieces {
            let length = text.chars().count();
            let full = if long {
                true
            } else if each > 0 {
                whole >= each || used + length > room * 3 / 2
            } else {
                used + length > room
            };
            if full || out.is_empty() {
                out.push(Vec::new());
                used = 0;
                whole = 0;
            }
            if let Some(slide) = out.last_mut() {
                slide.push(Verse { text, ..*verse });
            }
            used += length;
            whole += 1;
        }
        if long {
            // Nothing joins the end of a verse that took slides of its own.
            used = room * 2;
        }
    }
    out
}

/// Cuts words that take more than `room` letters into even pieces.
fn cut(text: &str, room: usize) -> Vec<String> {
    let length = text.chars().count();
    if room == 0 || length <= room * 5 / 4 {
        return vec![text.to_string()];
    }
    let count = length.div_ceil(room);
    let want = length / count;
    let words: Vec<&str> = text.split(' ').collect();
    let mut out = Vec::new();
    let mut piece = String::new();
    // The best place to stop so far: how good, and the piece's length.
    let mut best: Option<(i64, usize)> = None;
    for (n, word) in words.iter().enumerate() {
        if !piece.is_empty() {
            piece.push(' ');
        }
        piece.push_str(word);
        let now = piece.chars().count();
        if out.len() + 1 < count && n + 1 < words.len() {
            let ends = word.trim_end_matches(['\u{201d}', '\u{2019}', '"', '\'', ')']);
            let bonus = match ends.chars().last() {
                Some('.' | '!' | '?') => 60,
                Some(';' | ':') => 45,
                Some(',') => 30,
                _ => 0,
            };
            let score = bonus - (now as i64 - want as i64).abs();
            if best.is_none_or(|(b, _)| score > b) {
                best = Some((score, piece.len()));
            }
            if now > room
                && let Some((_, at)) = best.take()
            {
                let rest = piece.split_off(at);
                out.push(std::mem::replace(&mut piece, rest.trim_start().to_string()));
            }
        }
    }
    if !piece.is_empty() {
        out.push(piece);
    }
    out
}

#[cfg(test)]
mod tests;
