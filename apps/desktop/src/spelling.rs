//! The spell checker: American English comes with Lucerna. Words from the
//! installed Bibles are right too, and so are the operator's own words and
//! what is in other dictionaries in the folder `Dictionaries` of their files.

use crate::language::{t, tf};
use std::{
    collections::HashSet,
    ops::Range,
    path::PathBuf,
    sync::{
        RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use gpui::{Context, Entity};
use spellbook::Dictionary;
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    folders,
    operator::OperatorWindow,
    text_edit::{EditorEvent, TextEditor},
    ui::context_row,
};

/// How many words the menu offers instead.
const OFFERED: usize = 6;
/// Names of song parts and the like that the dictionary doesn't have.
const KNOWN: [&str; 6] = [
    "prechorus",
    "ccli",
    "lucerna",
    "lrclib",
    "songselect",
    "outro",
];

static CHECKER: RwLock<Option<Checker>> = RwLock::new(None);
static ON: AtomicBool = AtomicBool::new(true);
/// Goes up when words may be right or wrong that weren't before.
static CHANGES: AtomicU64 = AtomicU64::new(0);

struct Checker {
    dictionaries: Vec<Dictionary>,
    /// In lower case.
    known: HashSet<String>,
}

/// Which state of the dictionaries this is.
pub(crate) fn changes() -> u64 {
    CHANGES.load(Ordering::Relaxed)
}

/// Turns checking on or off.
pub(crate) fn turn(on: bool) {
    if ON.swap(on, Ordering::Relaxed) != on {
        CHANGES.fetch_add(1, Ordering::Relaxed);
    }
}

/// The operator's own dictionaries and words.
fn folder() -> PathBuf {
    folders::presentations().join("Dictionaries")
}

fn own_words() -> PathBuf {
    folder().join("My words.txt")
}

/// The dictionary that comes with Lucerna.
fn english() -> Option<Dictionary> {
    Dictionary::new(
        include_str!("../assets/dictionaries/en_US.aff"),
        include_str!("../assets/dictionaries/en_US.dic"),
    )
    .inspect_err(|error| eprintln!("Could not read the dictionary: {error}"))
    .ok()
}

/// Reads all dictionaries. Takes a moment, so not where the window is drawn.
pub(crate) fn load(bibles: Vec<PathBuf>) {
    let mut dictionaries: Vec<Dictionary> = english().into_iter().collect();
    let mut known: HashSet<String> = KNOWN.map(String::from).into();
    let files = std::fs::read_dir(folder()).into_iter().flatten().flatten();
    for path in files.map(|f| f.path()) {
        if path.extension().is_some_and(|e| e == "aff")
            && let (Ok(rules), Ok(words)) = (
                std::fs::read_to_string(&path),
                std::fs::read_to_string(path.with_extension("dic")),
            )
        {
            match Dictionary::new(&rules, &words) {
                Ok(dictionary) => dictionaries.push(dictionary),
                Err(error) => eprintln!("Could not read {}: {error}", path.display()),
            }
        }
    }
    let own = std::fs::read_to_string(own_words()).unwrap_or_default();
    known.extend(own.lines().map(|w| plain(w.trim())));
    for bible in bibles
        .iter()
        .filter_map(|p| lucerna_bible::Bible::load(p).ok())
    {
        for verse in bible.books.iter().flat_map(|b| b.chapters.iter().flatten()) {
            known.extend(verse.unicode_words().map(plain));
        }
    }
    known.remove("");
    if let Ok(mut checker) = CHECKER.write() {
        *checker = Some(Checker {
            dictionaries,
            known,
        });
    }
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

/// A word as it is looked up: lower case, with straight apostrophes.
fn plain(word: &str) -> String {
    word.replace('\u{2019}', "'").to_lowercase()
}

impl Checker {
    fn right(&self, word: &str) -> bool {
        let straight = word.replace('\u{2019}', "'");
        let low = plain(word);
        let own = low.strip_suffix("'s").unwrap_or(&low);
        self.known.contains(&low)
            || self.known.contains(own)
            || self.dictionaries.iter().any(|d| d.check(&straight))
    }
}

/// The words of `text` to look up. Variables, names of parts in brackets,
/// addresses, and what has a digit in it are left out.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut inside: Option<char> = None;
    let mut start = 0;
    for piece in text.split_inclusive(char::is_whitespace) {
        let at = start;
        start += piece.len();
        let address = piece.contains("://")
            || piece.contains('@')
            || piece.contains('_')
            || piece
                .trim_end()
                .trim_end_matches(|c: char| !c.is_alphanumeric())
                .split('.')
                .filter(|p| p.chars().filter(|c| c.is_alphabetic()).count() > 1)
                .count()
                > 1;
        for (offset, word) in piece.split_word_bound_indices() {
            match (inside, word) {
                (None, "{") => inside = Some('}'),
                (None, "[") => inside = Some(']'),
                (Some(end), _) if word.starts_with(end) => inside = None,
                _ => {}
            }
            let letters = word.chars().any(char::is_alphabetic);
            let digits = word.chars().any(char::is_numeric);
            if inside.is_none() && !address && letters && !digits && word.chars().count() > 1 {
                out.push(at + offset..at + offset + word.len());
            }
        }
        // A bracket that is never closed ends with its line.
        if piece.ends_with('\n') {
            inside = None;
        }
    }
    out
}

/// The words of `text` that are spelled wrong. None while the dictionaries
/// are read, or with checking off.
pub(crate) fn wrong(text: &str) -> Vec<Range<usize>> {
    if !ON.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let Ok(checker) = CHECKER.read() else {
        return Vec::new();
    };
    let Some(checker) = checker.as_ref() else {
        return Vec::new();
    };
    let mut out = words(text);
    out.retain(|r| !checker.right(&text[r.clone()]));
    out
}

/// What `word` could have meant to be.
fn instead(word: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Ok(checker) = CHECKER.read()
        && let Some(checker) = checker.as_ref()
    {
        let straight = word.replace('\u{2019}', "'");
        for dictionary in &checker.dictionaries {
            let mut more = Vec::new();
            dictionary.suggest(&straight, &mut more);
            more.truncate(OFFERED);
            out.extend(
                more.into_iter()
                    .filter(|w| !out.contains(w))
                    .collect::<Vec<_>>(),
            );
        }
    }
    out.truncate(OFFERED);
    if word.contains('\u{2019}') {
        for word in &mut out {
            *word = word.replace('\'', "\u{2019}");
        }
    }
    out
}

/// Keeps `word` as a right one, now and later.
fn learn(word: &str) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(folder())?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(own_words())?;
    writeln!(file, "{word}")?;
    if let Ok(mut checker) = CHECKER.write()
        && let Some(checker) = checker.as_mut()
    {
        checker.known.insert(plain(word));
    }
    CHANGES.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

impl OperatorWindow {
    /// Opens the menu for a word that was right-clicked in `editor`.
    pub(crate) fn spelling_event(
        &mut self,
        editor: &Entity<TextEditor>,
        event: EditorEvent,
        cx: &mut Context<Self>,
    ) {
        if event != EditorEvent::Misspelled {
            return;
        }
        let Some((at, range)) = editor.read(cx).asked_about.clone() else {
            return;
        };
        let Some(word) = editor
            .read(cx)
            .text()
            .get(range.clone())
            .map(str::to_string)
        else {
            return;
        };
        let mut rows: Vec<_> = instead(&word)
            .into_iter()
            .map(|better| {
                let (editor, range, was) = (editor.clone(), range.clone(), word.clone());
                context_row("pencil", better.clone(), move |_, window, cx| {
                    editor.update(cx, |e, cx| {
                        if e.text().get(range.clone()) == Some(was.as_str()) {
                            e.type_over(range.clone(), &better, cx);
                        }
                    });
                    let handle = gpui::Focusable::focus_handle(editor.read(cx), cx);
                    window.focus(&handle, cx);
                })
            })
            .collect();
        let added = word.clone();
        rows.push(context_row(
            "plus",
            t("Add to dictionary"),
            move |this, _, cx| {
                let told = match learn(&added) {
                    Ok(()) => tf("\u{201c}{added}\u{201d} is in your dictionary", &[&added]),
                    Err(why) => tf("Could not write to your dictionary: {why}", &[&why]),
                };
                this.document.update(cx, |d, cx| d.tell(told, cx));
                cx.notify();
            },
        ));
        rows.push(context_row(
            "x",
            t("Turn off spell check"),
            |this, _, cx| this.turn_spelling(false, cx),
        ));
        self.open_context(at, format!("\u{201c}{word}\u{201d}"), rows, cx);
    }

    pub(crate) fn turn_spelling(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings
            .update(cx, |s, cx| s.update(|s| s.no_spell_check = !on, cx));
        turn(on);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_words_are_looked_up() {
        let text =
            "Don\u{2019}t miss {Musik title}\n[Chrous]\nsee www.exampel.org at 7pm, a@b.co ok";
        let found: Vec<&str> = words(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(found, ["Don\u{2019}t", "miss", "see", "at", "ok"]);
    }

    #[test]
    fn english_words_are_right_and_typos_are_not() {
        let checker = Checker {
            dictionaries: vec![english().unwrap()],
            known: ["nehemiah".to_string()].into(),
        };
        for word in [
            "Welcome",
            "WELCOME",
            "isn\u{2019}t",
            "Nehemiah\u{2019}s",
            "church",
            "color",
        ] {
            assert!(checker.right(word), "{word}");
        }
        for word in ["Wellcome", "chruch", "teh"] {
            assert!(!checker.right(word), "{word}");
        }
        let mut better = Vec::new();
        checker.dictionaries[0].suggest("chruch", &mut better);
        assert!(better.contains(&"church".to_string()), "{better:?}");
    }
}
