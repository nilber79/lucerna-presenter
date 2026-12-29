//! The language of the interface. Texts are written in English in the code
//! and looked up in the files under `languages/`; one that isn't there stays
//! English. What people type or import is never looked up.

use std::{
    collections::HashMap,
    fmt::Display,
    sync::{OnceLock, RwLock},
};

use jiff::civil::DateTime;

/// The texts of one language: English to the other.
type Texts = HashMap<String, String>;

/// A language of the interface.
pub struct Language {
    /// As in the settings and in what the computer says of itself.
    pub code: &'static str,
    /// What it calls itself.
    pub name: &'static str,
    file: &'static str,
}

/// Every language but English.
pub const LANGUAGES: [Language; 1] = [Language {
    code: "es",
    name: "Espa\u{f1}ol",
    file: include_str!("../languages/es.json"),
}];

static NOW: RwLock<Option<&'static Texts>> = RwLock::new(None);

/// Marks a text in a constant. [`t`] looks it up where it is shown.
macro_rules! tr {
    ($text:literal) => {
        $text
    };
}
pub(crate) use tr;

/// The texts of language `at` in [`LANGUAGES`]. They stay in memory once
/// used, so that [`t`] can hand them out.
fn texts(at: usize) -> &'static Texts {
    static ALL: [OnceLock<Texts>; LANGUAGES.len()] = [const { OnceLock::new() }; LANGUAGES.len()];
    ALL[at].get_or_init(|| serde_json::from_str(LANGUAGES[at].file).unwrap_or_default())
}

/// The first two letters of the computer's language, such as "en".
pub fn of_computer() -> Option<String> {
    let system = sys_locale::get_locale()?;
    Some(system.split(['-', '_']).next()?.to_lowercase())
}

/// Shows the interface in the language with this code, or without one in
/// the computer's, where Lucerna has it.
pub fn choose(code: Option<&str>) {
    let system = sys_locale::get_locale();
    let code = code.or(system.as_deref()).unwrap_or("en");
    let short = code.split(['-', '_']).next().unwrap_or(code);
    let at = LANGUAGES.iter().position(|l| l.code == short);
    if let Ok(mut now) = NOW.write() {
        *now = at.map(texts);
    }
}

/// `english` in the language of the interface. A word with two meanings that
/// other languages tell apart says which one after `##`: "Cut##transition".
pub fn t(english: &'static str) -> &'static str {
    let now = NOW.read().ok().and_then(|n| *n);
    now.and_then(|n| n.get(english))
        .map_or_else(|| english.split("##").next().unwrap_or(english), |s| s)
}

/// As [`t`], for a text with places such as `{name}` or `{}` to fill with
/// `values`, in the order of the English text. A translation can have the
/// places in another order: by their names, or `{0}` and `{1}` for those
/// without one.
pub fn tf(english: &'static str, values: &[&dyn Display]) -> String {
    fill(&places(english), t(english), values)
}

/// `text` with `values` in its places. They have `names`.
fn fill(names: &[&str], text: &str, values: &[&dyn Display]) -> String {
    let mut out = String::new();
    let mut unnamed = 0;
    let mut rest = text;
    while let Some(at) = rest.find(['{', '}']) {
        out.push_str(&rest[..at]);
        let brace = &rest[at..=at];
        rest = &rest[at + 1..];
        if rest.starts_with(brace) {
            out.push_str(brace);
            rest = &rest[1..];
            continue;
        }
        let Some(end) = rest.find('}') else { continue };
        let name = &rest[..end];
        rest = &rest[end + 1..];
        let place = if name.is_empty() {
            unnamed += 1;
            names
                .iter()
                .enumerate()
                .filter(|(_, n)| n.is_empty())
                .nth(unnamed - 1)
                .map(|(i, _)| i)
        } else {
            let by_number = || name.parse().ok();
            names.iter().position(|n| *n == name).or_else(by_number)
        };
        if let Some(value) = place.and_then(|p| values.get(p)) {
            out.push_str(&value.to_string());
        }
    }
    out.push_str(rest);
    out
}

/// `english` for a text that isn't known before Lucerna runs, such as the
/// name of something that came with it.
pub fn look_up(english: &str) -> String {
    let now = NOW.read().ok().and_then(|n| *n);
    let found = now.and_then(|n| n.get(english));
    found.map_or(english, |s| s).to_string()
}

/// A date (and time) after `pattern`, as [`t`] has it, with the names of the
/// months and days in the language of the interface.
pub fn date(at: impl Into<DateTime>, pattern: &'static str) -> String {
    let at: DateTime = at.into();
    let month = usize::from(at.month().unsigned_abs()) - 1;
    let day = usize::from(at.weekday().to_monday_zero_offset().unsigned_abs());
    let named = t(pattern)
        .replace("%B", t(MONTHS[month]))
        .replace("%b", t(SHORT_MONTHS[month]))
        .replace("%A", t(DAYS[day]))
        .replace("%a", t(crate::actions_screen::DAYS[day]))
        .replace("%p", if at.hour() < 12 { t("AM") } else { t("PM") });
    at.strftime(&named).to_string()
}

/// The month a word starts with ("dic", "diciembre"), counted from 0, in the
/// language of the interface.
pub fn month(word: &str) -> Option<usize> {
    let word = word.to_lowercase();
    SHORT_MONTHS
        .iter()
        .position(|m| word.starts_with(&t(m).to_lowercase()))
}

/// Whether the language of the interface writes the day before the month.
pub fn day_first() -> bool {
    t("%b %-d").starts_with("%-d")
}

const MONTHS: [&str; 12] = [
    tr!("January"),
    tr!("February"),
    tr!("March"),
    tr!("April"),
    tr!("May"),
    tr!("June"),
    tr!("July"),
    tr!("August"),
    tr!("September"),
    tr!("October"),
    tr!("November"),
    tr!("December"),
];

const SHORT_MONTHS: [&str; 12] = [
    tr!("Jan"),
    tr!("Feb"),
    tr!("Mar"),
    tr!("Apr"),
    tr!("May"),
    tr!("Jun"),
    tr!("Jul"),
    tr!("Aug"),
    tr!("Sep"),
    tr!("Oct"),
    tr!("Nov"),
    tr!("Dec"),
];

const DAYS: [&str; 7] = [
    tr!("Monday"),
    tr!("Tuesday"),
    tr!("Wednesday"),
    tr!("Thursday"),
    tr!("Friday"),
    tr!("Saturday"),
    tr!("Sunday"),
];

/// Texts that come from other parts of Lucerna and are looked up with
/// [`look_up`], or with [`t`] from a name.
#[cfg(test)]
const ELSEWHERE: [&str; 19] = [
    tr!("Song"),
    tr!("Presentation"),
    tr!("Heading"),
    tr!("Action"),
    tr!("Playlist"),
    tr!("Video"),
    tr!("Music"),
    tr!("Web pages"),
    tr!("Metronome"),
    tr!("Install it, or the words look different."),
    tr!("An action uses it."),
    tr!("It plays only while online."),
    tr!("An action plays what is in this folder."),
    tr!("An action opens it. Export that one too."),
    tr!("Give an output this name in Outputs. Actions, messages or layouts use it."),
    tr!("Actions control it. Set it up in Setup, TVs and projectors."),
    tr!("Type its password or header again. Those are never exported."),
    tr!("Copy it over."),
    tr!("One that was deleted"),
];

/// The names of the places in a text, in order; empty for `{}`.
fn places(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix('{') {
            rest = after;
        } else if let Some(end) = rest.find('}') {
            found.push(&rest[..end]);
            rest = &rest[end + 1..];
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The string that starts at the quote `at` in Rust code.
    fn literal(code: &str) -> Option<String> {
        let mut out = String::new();
        let mut rest = code.strip_prefix('"')?.chars();
        while let Some(c) = rest.next() {
            match c {
                '"' => return Some(out),
                '\\' => match rest.next()? {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'u' => {
                        let code: String = rest.by_ref().take_while(|c| *c != '}').collect();
                        let code = u32::from_str_radix(code.trim_start_matches('{'), 16);
                        out.push(char::from_u32(code.ok()?)?);
                    }
                    '\n' => rest = rest.as_str().trim_start().chars(),
                    other => out.push(other),
                },
                c => out.push(c),
            }
        }
        None
    }

    /// Every text in the code that can be translated.
    fn used() -> BTreeSet<String> {
        let mut found: BTreeSet<String> = ELSEWHERE.iter().map(|t| t.to_string()).collect();
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        for file in std::fs::read_dir(folder).unwrap() {
            let code = std::fs::read_to_string(file.unwrap().path()).unwrap();
            // Windows may have its own line ends.
            let code = code.replace("\r\n", "\n");
            let code = code.split("#[cfg(test)]\nmod tests").next().unwrap();
            for call in ["t(", "tf(", "tr!("] {
                for (at, _) in code.match_indices(call) {
                    let before = code[..at].chars().next_back();
                    if before.is_some_and(|c| c.is_alphanumeric() || "_.".contains(c)) {
                        continue;
                    }
                    let text = literal(code[at + call.len()..].trim_start());
                    found.extend(text.filter(|t| t.chars().any(char::is_alphabetic)));
                }
            }
        }
        found
    }

    #[test]
    fn every_language_has_every_text() {
        let used = used();
        assert!(used.len() > 1500, "{}", used.len());
        for (at, language) in LANGUAGES.iter().enumerate() {
            let _: Texts = serde_json::from_str(language.file).unwrap();
            let texts = texts(at);
            let missing: Vec<_> = used.iter().filter(|t| !texts.contains_key(*t)).collect();
            let missing = serde_json::to_string_pretty(&missing).unwrap();
            assert_eq!(missing, "[]", "not in {}", language.name);
            let old: Vec<_> = texts.keys().filter(|t| !used.contains(*t)).collect();
            assert!(
                old.is_empty(),
                "no longer used, {}: {old:#?}",
                language.name
            );
            for (english, other) in texts {
                let mut wanted = places(english);
                let mut got = places(other);
                wanted.sort_unstable();
                got.sort_unstable();
                let numbered = got.iter().any(|n| n.parse::<usize>().is_ok());
                if numbered {
                    assert_eq!(wanted.len(), got.len(), "{english}");
                } else {
                    assert_eq!(wanted, got, "{english}");
                }
            }
        }
    }

    #[test]
    fn places_are_filled_by_name_or_in_order() {
        let shown = |text| tf(text, &[&"one", &2]);
        assert_eq!(shown("Show {name}, slide {}"), "Show one, slide 2");
        assert_eq!(shown("{} and {}"), "one and 2");
        let turned = fill(&["", ""], "{1} of {0}", &[&"one", &2]);
        assert_eq!(turned, "2 of one");
        assert_eq!(shown("Type {{{name}}} {}"), "Type {one} 2");
        assert_eq!(places("a {b} {{c}} {}"), ["b", ""]);
    }

    #[test]
    fn dates_have_the_names_of_days_and_months() {
        let day = jiff::civil::date(2026, 12, 27);
        assert_eq!(date(day, "%a, %b %-d"), "Sun, Dec 27");
        let evening = day.at(19, 5, 0, 0);
        assert_eq!(date(evening, "%A %-I:%M %p"), "Sunday 7:05 PM");
    }
}
