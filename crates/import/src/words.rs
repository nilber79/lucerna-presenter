//! Songs found by a word or two: hymns that come with Lucerna, all in the
//! public domain, and what LRCLIB answers on the internet.
//!
//! The hymns are from the Open Hymnal Project. `scripts/collect-hymns.py`
//! makes `data/hymns.json` from it.

use std::sync::OnceLock;

use lucerna_core::{Item, Song, SongPart};
use serde::Deserialize;
use serde_json::Value;

/// Where a song was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The hymns that come with Lucerna.
    Hymns,
    /// lrclib.net.
    Lrclib,
}

/// A song that was found.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// Its title.
    pub title: String,
    /// Who wrote it (a hymn) or who sings it.
    pub by: String,
    /// Where it is from.
    pub source: Source,
    /// Its words, in parts.
    pub song: Song,
    /// Nobody said which part is a verse or the chorus: Lucerna worked it
    /// out.
    pub guessed: bool,
}

impl Found {
    /// The song as something to put in the library.
    pub fn item(&self) -> Item {
        let mut song = self.song.clone();
        if self.source == Source::Hymns {
            song.details.author = self.by.clone();
            song.details.copyright = "Public domain".into();
        }
        Item::song(1, self.title.clone(), song)
    }
}

/// A hymn, and its title and words as they are looked through.
struct Hymn {
    found: Found,
    title: String,
    words: String,
}

/// Lower case without accents and punctuation.
fn bare(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            '\u{e0}'..='\u{e5}' => out.push('a'),
            '\u{e8}'..='\u{eb}' => out.push('e'),
            '\u{ec}'..='\u{ef}' => out.push('i'),
            '\u{f2}'..='\u{f6}' => out.push('o'),
            '\u{f9}'..='\u{fc}' => out.push('u'),
            c if c.is_alphanumeric() => out.push(c),
            '\'' | '\u{2019}' => {}
            _ if !out.ends_with(' ') => out.push(' '),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn all() -> &'static [Hymn] {
    static ALL: OnceLock<Vec<Hymn>> = OnceLock::new();
    ALL.get_or_init(|| {
        let read: Value = serde_json::from_str(include_str!("../data/hymns.json"))
            .expect("the hymns are checked by a test");
        let hymns = read.as_array().into_iter().flatten();
        hymns
            .map(|h| {
                let text = |key: &str| h[key].as_str().unwrap_or_default().to_string();
                let verses = h["verses"].as_array().into_iter().flatten();
                let mut parts: Vec<SongPart> = verses
                    .enumerate()
                    .map(|(n, v)| {
                        SongPart::new(format!("Verse {}", n + 1), v.as_str().unwrap_or_default())
                    })
                    .collect();
                let mut order: Vec<usize> = (0..parts.len()).collect();
                let chorus = text("chorus");
                if !chorus.is_empty() {
                    let at = parts.len();
                    parts.push(SongPart::new("Chorus", chorus));
                    order = order.into_iter().flat_map(|verse| [verse, at]).collect();
                }
                let title = text("title");
                let all: Vec<&str> = parts.iter().map(|p| p.text.as_str()).collect();
                Hymn {
                    title: bare(&title),
                    words: bare(&all.join(" ")),
                    found: Found {
                        title,
                        by: text("words"),
                        source: Source::Hymns,
                        guessed: false,
                        song: Song::new(parts).with_arrangement(order),
                    },
                }
            })
            .collect()
    })
}

/// The hymns with all of these words: in the title first, then together in
/// their verses, then anywhere in them. Every hymn if nothing was typed.
pub fn hymns(typed: &str) -> Vec<&'static Found> {
    let typed = bare(typed);
    let words: Vec<&str> = typed.split(' ').collect();
    let has = |text: &str| words.iter().all(|w| text.contains(w));
    let mut found: Vec<(u8, &Hymn)> = all()
        .iter()
        .filter_map(|h| {
            let rank = if h.title.starts_with(&typed) {
                0
            } else if has(&h.title) {
                1
            } else if h.words.contains(&typed) {
                2
            } else if has(&h.words) {
                3
            } else {
                return None;
            };
            Some((rank, h))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, h)| &h.found).collect()
}

/// What Lucerna reads of a lyricsfile, LRCLIB's format: a YAML document with
/// the words as plain text, and each line with the time it is sung.
/// <https://github.com/tranxuanthang/lyricsfile>
#[derive(Default, Deserialize)]
struct Lyricsfile {
    version: String,
    plain: Option<String>,
    lines: Option<Vec<TimedLine>>,
}

#[derive(Default, Deserialize)]
struct TimedLine {
    #[serde(default)]
    text: String,
    start_ms: i64,
}

impl Lyricsfile {
    fn read(text: &str) -> Option<Lyricsfile> {
        serde_saphyr::from_str::<Lyricsfile>(text)
            .ok()
            .filter(|f| f.version == "1.0")
    }
}

/// How much longer than usual the wait before a line is when a part starts
/// with it.
const PAUSE: f64 = 1.75;

/// The lines of a lyricsfile and when each is sung, in milliseconds.
pub fn line_times(lyricsfile: &str) -> Vec<(u32, String)> {
    let lines = Lyricsfile::read(lyricsfile).and_then(|f| f.lines);
    lines
        .unwrap_or_default()
        .into_iter()
        .filter_map(|l| Some((u32::try_from(l.start_ms).ok()?, l.text)))
        .collect()
}

/// Words without a blank line between them, split where the singing pauses.
/// The words stay as they are when they are split already or the lines with
/// times are others.
fn split_at_pauses(words: &str, timed: &[TimedLine]) -> String {
    let lines: Vec<&str> = words.trim().lines().map(str::trim).collect();
    let sung: Vec<(i64, &TimedLine)> = timed
        .iter()
        .scan(None, |before: &mut Option<i64>, line| {
            let waited = before.map_or(0, |b| line.start_ms - b);
            // A line without words is a pause that was marked.
            if line.text.trim().is_empty() {
                *before = Some(i64::MIN / 2);
            } else {
                *before = Some(line.start_ms);
            }
            Some((waited, line))
        })
        .filter(|(_, line)| !line.text.trim().is_empty())
        .collect();
    let same = lines.len() == sung.len()
        && lines
            .iter()
            .zip(&sung)
            .all(|(line, (_, timed))| bare(line) == bare(&timed.text));
    if !same || lines.len() < 6 {
        return words.to_string();
    }
    let mut waits: Vec<i64> = sung.iter().skip(1).map(|(waited, _)| *waited).collect();
    waits.sort_unstable();
    let usual = waits[waits.len() / 2].max(1) as f64;
    let mut out = String::new();
    for (line, (waited, _)) in lines.iter().zip(&sung) {
        if !out.is_empty() {
            out.push('\n');
            if *waited as f64 >= usual * PAUSE {
                out.push('\n');
            }
        }
        out.push_str(line);
    }
    out
}

/// Where to ask LRCLIB for songs with these words in their title, artist or
/// album. It is open to every program and needs no account.
pub const LRCLIB: &str = "https://lrclib.net/api/search";

/// The songs in LRCLIB's answer. The same words come only once, however
/// many recordings there are.
pub fn from_lrclib(answer: &str) -> Option<Vec<Found>> {
    let read: Value = serde_json::from_str(answer).ok()?;
    let mut seen = std::collections::HashSet::new();
    let mut found = Vec::new();
    for one in read.as_array()? {
        let text = |key: &str| one[key].as_str().unwrap_or_default().trim().to_string();
        let kept = text("lyricsfile");
        let file = Lyricsfile::read(&kept);
        let mut words = text("plainLyrics");
        if let Some(file) = &file {
            if let Some(plain) = file.plain.as_deref().map(str::trim)
                && !plain.is_empty()
            {
                words = plain.to_string();
            }
            words = split_at_pauses(&words, file.lines.as_deref().unwrap_or_default());
        }
        let title = text("trackName");
        if title.is_empty() || words.is_empty() || !seen.insert(bare(&words)) {
            continue;
        }
        let Some((mut song, guessed)) = in_parts(&words) else {
            continue;
        };
        if file.is_some() {
            song.lyricsfile = kept;
        }
        found.push(Found {
            title,
            by: text("artistName"),
            source: Source::Lrclib,
            song,
            guessed,
        });
    }
    Some(found)
}

/// Whether two parts are the same but for a few words, such as a chorus that
/// ends differently the last time: three of four words are the same, in the
/// same order.
fn nearly(a: &str, b: &str) -> bool {
    let (a, b) = (bare(a), bare(b));
    let a: Vec<&str> = a.split_whitespace().collect();
    let b: Vec<&str> = b.split_whitespace().collect();
    // The longest run of words both have, with others between them.
    let mut row = vec![0; b.len() + 1];
    for word in &a {
        let mut before = 0;
        for (at, other) in b.iter().enumerate() {
            let above = row[at + 1];
            row[at + 1] = if word == other {
                before + 1
            } else {
                above.max(row[at])
            };
            before = above;
        }
    }
    row[b.len()] * 4 >= a.len().max(b.len()) * 3
}

/// Copied words as a song: what comes again is the chorus. One that comes
/// again with a few other words keeps them, as a chorus of its own. Also says
/// whether the names of the parts are guessed.
fn in_parts(words: &str) -> Option<(Song, bool)> {
    let words = words.replace("\r\n", "\n").replace('\u{266a}', "");
    let blocks: Vec<String> = words
        .split("\n\n")
        .map(|b| {
            let lines = b.lines().map(str::trim).filter(|l| !l.is_empty());
            lines.collect::<Vec<_>>().join("\n")
        })
        .filter(|b| !b.is_empty())
        .collect();
    // Some have the names of the parts already.
    if blocks.iter().any(|b| b.starts_with('[')) {
        return Song::from_text(&words).map(|parsed| (parsed.song, false));
    }
    let mut parts: Vec<SongPart> = Vec::new();
    let mut order = Vec::new();
    let (mut verses, mut choruses) = (0, 0);
    for block in &blocks {
        let same = |text: &str| bare(text) == bare(block);
        if let Some(at) = parts.iter().position(|p| same(&p.text)) {
            order.push(at);
            continue;
        }
        let name = if blocks.iter().filter(|b| nearly(b, block)).count() > 1 {
            choruses += 1;
            match choruses {
                1 => "Chorus".to_string(),
                n => format!("Chorus {n}"),
            }
        } else {
            verses += 1;
            format!("Verse {verses}")
        };
        order.push(parts.len());
        parts.push(SongPart::new(name, block.clone()));
    }
    (!parts.is_empty()).then(|| (Song::new(parts).with_arrangement(order), true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hymn_has_words_and_a_writer() {
        assert_eq!(hymns("").len(), all().len());
        assert!(all().len() > 250);
        for hymn in all() {
            let Found {
                title, by, song, ..
            } = &hymn.found;
            assert!(!title.is_empty() && !by.is_empty(), "{title}");
            assert!(!song.parts.is_empty(), "{title}");
            assert!(song.parts.iter().all(|p| !p.text.is_empty()), "{title}");
        }
    }

    #[test]
    fn hymns_are_found_by_title_and_by_words() {
        assert_eq!(
            hymns("mighty fortress")[0].title,
            "A Mighty Fortress Is Our God"
        );
        assert_eq!(hymns("AMAZING, grace")[0].title, "Amazing Grace");
        assert!(
            hymns("saved a wretch")
                .iter()
                .any(|h| h.title == "Amazing Grace")
        );
        assert!(hymns("no hymn says xyzzy").is_empty());
        let item = hymns("Blessed Assurance")[0].item();
        let song = item.song.unwrap();
        assert_eq!(song.details.copyright, "Public domain");
        // The chorus after every verse.
        assert_eq!(song.arrangement, [0, 3, 1, 3, 2, 3]);
    }

    #[test]
    fn lrclibs_answer_becomes_songs() {
        let words = "One line\nAnd another\n\nThis comes again\n\nSecond verse\n\nThis comes again";
        let answer = serde_json::json!([
            {"trackName": "Made Up", "artistName": "Nobody", "plainLyrics": words},
            {"trackName": "Made Up (Live)", "artistName": "Nobody", "plainLyrics": words},
            {"trackName": "Only Music", "artistName": "Nobody", "plainLyrics": null},
        ]);
        let found = from_lrclib(&answer.to_string()).unwrap();
        assert_eq!(found.len(), 1);
        let names: Vec<&str> = found[0]
            .song
            .parts
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, ["Verse 1", "Chorus", "Verse 2"]);
        assert_eq!(found[0].song.arrangement, [0, 1, 2, 1]);
        assert!(from_lrclib("<html>").is_none());
    }

    #[test]
    fn a_lyricsfile_splits_the_words_and_stays_with_the_song() {
        let file = |plain: &str| {
            let times = [0, 3000, 6000, 9000, 20000, 23000, 26000, 29000];
            let words = [
                "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight",
            ];
            let lines: String = words
                .iter()
                .zip(times)
                .map(|(w, t)| format!("  - text: '{w}'\n    start_ms: {t}\n"))
                .collect();
            format!(
                "version: '1.0'\nmetadata:\n  title: Made Up\n  artist: Nobody\n\
                 lines:\n{lines}plain: |\n{plain}"
            )
        };
        let ask = |file: &str| {
            let answer = serde_json::json!([{
                "trackName": "Made Up", "artistName": "Nobody",
                "plainLyrics": "One", "lyricsfile": file,
            }]);
            from_lrclib(&answer.to_string()).unwrap().remove(0)
        };
        let plain = "  One\n  Two\n  Three\n  Four\n  Five\n  Six\n  Seven\n  Eight\n";
        let found = ask(&file(plain));
        assert!(found.guessed);
        assert_eq!(found.song.parts.len(), 2);
        assert_eq!(found.song.parts[1].text, "Five\nSix\nSeven\nEight");
        assert!(found.song.lyricsfile.contains("start_ms: 20000"));
        // Names that somebody typed are used as they are.
        let named = ask(&file("  [Verse 1]\n  One\n\n  [Bridge]\n  Two\n"));
        assert!(!named.guessed);
        assert_eq!(named.song.parts[1].name, "Bridge");
        // A file that can't be read leaves the plain words.
        let broken = ask("version: '9'\nlines: 3");
        assert_eq!(broken.song.parts[0].text, "One");
        assert_eq!(broken.song.lyricsfile, "");
    }

    #[test]
    fn a_chorus_with_other_words_at_the_end_is_a_chorus_too() {
        let (song, _) = in_parts(
            "The first verse of it\n\nWe made this up to try it here today\n\n\
             Another verse that is new\n\nWe made this up to try it here again",
        )
        .unwrap();
        let names: Vec<&str> = song.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Verse 1", "Chorus", "Verse 2", "Chorus 2"]);
        assert!(song.parts[3].text.ends_with("again"));
        assert_eq!(song.arrangement, [0, 1, 2, 3]);
    }
}
