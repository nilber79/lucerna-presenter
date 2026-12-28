//! Puts a song together from the parts another program stored.

use lucerna_core::{
    Item, NamedArrangement, Slide, Song, SongDetails, SongPart,
    chords::{self, LineChords},
};

/// One stored part: its name as the other program had it, and its words,
/// with a blank line where a new slide starts.
struct Part {
    name: String,
    text: String,
    chords: LineChords,
}

/// A song being read.
#[derive(Default)]
pub(crate) struct Builder {
    pub title: String,
    pub details: SongDetails,
    pub tags: Vec<String>,
    parts: Vec<Part>,
    order: Vec<usize>,
    kept: Vec<(String, Vec<usize>)>,
}

/// The names other programs shorten parts to.
const SHORT: [(&str, &str); 12] = [
    ("v", "Verse"),
    ("c", "Chorus"),
    ("b", "Bridge"),
    ("p", "Pre-chorus"),
    ("pc", "Pre-chorus"),
    ("t", "Tag"),
    ("i", "Intro"),
    ("e", "Ending"),
    ("o", "Other"),
    ("r", "Refrain"),
    ("prechorus", "Pre-chorus"),
    ("pre chorus", "Pre-chorus"),
];

/// A part name written out: "v1" is "Verse 1", "CHORUS" is "Chorus". Names
/// that aren't short forms stay as they are. Programs that name parts by
/// place ("Group", "Slide") give no name.
pub(crate) fn part_name(name: &str) -> String {
    let name = name
        .trim()
        .trim_matches(|c| matches!(c, '[' | ']' | ':' | '(' | ')'))
        .trim();
    let lower = name.to_lowercase();
    if matches!(lower.as_str(), "group" | "slide" | "none" | "default") {
        return String::new();
    }
    let letters = lower
        .trim_end_matches(|c: char| c.is_ascii_digit() || c.is_whitespace())
        .to_string();
    let number = lower[letters.len()..].trim();
    if let Some((_, long)) = SHORT.iter().find(|(short, _)| *short == letters) {
        return if number.is_empty() {
            long.to_string()
        } else {
            format!("{long} {number}")
        };
    }
    let shouting = name.chars().any(char::is_alphabetic) && !name.chars().any(char::is_lowercase);
    let quiet = !name.chars().any(char::is_uppercase);
    if shouting || quiet {
        let mut chars = lower.chars();
        return match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        };
    }
    name.to_string()
}

/// Words with tidy lines: no spaces at the ends, no more than one blank
/// line together, none at the start or end.
pub(crate) fn tidy(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let text = text
        .replace("\r\n", "\n")
        .replace(['\r', '\u{2028}', '\u{b}'], "\n");
    for line in text.lines().map(str::trim) {
        if line.is_empty() && out.last().is_none_or(|l| l.is_empty()) {
            continue;
        }
        out.push(line);
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

impl Builder {
    pub fn new(title: impl Into<String>) -> Self {
        Builder {
            title: title.into(),
            ..Builder::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.parts.iter().all(|p| p.text.is_empty())
    }

    /// Adds a part and returns its place, without singing it. The same
    /// words under the same name are stored once. Chords are among the words
    /// in brackets, or on lines above them.
    pub fn part(&mut self, name: &str, words: &str) -> usize {
        let name = part_name(name);
        let (text, chords) = chords::split(&tidy(&chords::inline(words)));
        // The chords of a line without words have no slide of their own.
        let chords = if text.is_empty() { Vec::new() } else { chords };
        match self
            .parts
            .iter()
            .position(|p| p.name == name && p.text == text)
        {
            Some(at) => {
                // Some charts have the chords only the first time, or later.
                if self.parts[at].chords.is_empty() {
                    self.parts[at].chords = chords;
                }
                at
            }
            None => {
                self.parts.push(Part { name, text, chords });
                self.parts.len() - 1
            }
        }
    }

    /// Adds a part and sings it next.
    pub fn sing(&mut self, name: &str, words: &str) {
        let at = self.part(name, words);
        self.order.push(at);
    }

    /// Sings a part again by name. Returns whether there is one.
    pub fn again(&mut self, name: &str) -> bool {
        let found = self.find(name);
        self.order.extend(found);
        found.is_some()
    }

    fn find(&self, name: &str) -> Option<usize> {
        let name = part_name(name);
        let named = |wanted: &str| self.parts.iter().position(|p| p.name == wanted);
        // "C" may mean "Chorus 1", and "C1" plain "Chorus".
        named(&name)
            .or_else(|| named(&format!("{name} 1")))
            .or_else(|| name.strip_suffix(" 1").and_then(named))
    }

    /// Sets the order from part names, if any of them is a part.
    pub fn order<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) {
        let order: Vec<usize> = names.into_iter().filter_map(|n| self.find(n)).collect();
        if !order.is_empty() {
            self.order = order;
        }
    }

    /// Sets the order from places given by [`Builder::part`].
    pub fn order_places(&mut self, order: Vec<usize>) {
        if !order.is_empty() {
            self.order = order;
        }
    }

    /// Keeps an arrangement under a name.
    pub fn keep(&mut self, name: &str, order: Vec<usize>) {
        if !order.is_empty() && !name.trim().is_empty() {
            self.kept.push((name.trim().to_string(), order));
        }
    }

    /// The finished song, or nothing if it has no words.
    pub fn finish(self) -> Option<Item> {
        if self.is_empty() {
            return None;
        }
        // Parts with no words (a "Blank" group) would be empty slides;
        // the clear buttons do that job.
        let mut place = Vec::new();
        let mut parts: Vec<Part> = Vec::new();
        for part in self.parts {
            if part.text.is_empty() {
                place.push(None);
            } else {
                place.push(Some(parts.len()));
                parts.push(part);
            }
        }
        name_apart(&mut parts);
        let moved = |order: &[usize]| -> Vec<usize> {
            order
                .iter()
                .filter_map(|&i| place.get(i).copied().flatten())
                .collect()
        };
        // Slides that came ready-made keep their lines; Song allows four
        // at most, so the fullest slide decides.
        let has_slides = parts.iter().any(|p| p.text.contains("\n\n"));
        let most = parts
            .iter()
            .flat_map(|p| p.text.split("\n\n"))
            .map(|s| s.lines().count())
            .max()
            .unwrap_or(2);
        let mut song = Song::new(
            parts
                .into_iter()
                .map(|p| SongPart {
                    name: p.name,
                    text: p.text,
                    chords: p.chords,
                })
                .collect(),
        );
        let order = moved(&self.order);
        if !order.is_empty() {
            song = song.with_arrangement(order);
        }
        if has_slides {
            song.set_lines_per_slide(most.min(4) as u8);
        }
        song.arrangements = self
            .kept
            .iter()
            .map(|(name, order)| NamedArrangement {
                name: name.clone(),
                order: moved(order),
            })
            .filter(|a| !a.order.is_empty())
            .collect();
        song.details = SongDetails {
            author: self.details.author.trim().to_string(),
            copyright: self.details.copyright.trim().to_string(),
            ccli: self.details.ccli.trim().to_string(),
            key: self.details.key.trim().to_string(),
            ..self.details
        };
        let title = match self.title.trim() {
            "" => "Untitled",
            title => title,
        };
        let mut item = Item::song(1, title, song);
        item.tags = self.tags;
        Some(item)
    }
}

/// Gives every part its own name: no name becomes "Verse", and names used
/// more than once are numbered.
fn name_apart(parts: &mut [Part]) {
    for part in parts.iter_mut() {
        if part.name.is_empty() {
            part.name = "Verse".into();
        }
    }
    let names: Vec<String> = parts.iter().map(|p| p.name.clone()).collect();
    let mut taken: Vec<String> = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let alone = names.iter().filter(|n| *n == name).count() == 1;
        if alone {
            taken.push(name.clone());
            continue;
        }
        let digits = name.ends_with(|c: char| c.is_ascii_digit());
        // A second "Verse 1" with other words is "Verse 1 (2)".
        let mut new = name.clone();
        let mut n = 1;
        loop {
            let candidate = match (digits, n) {
                (true, 1) => name.clone(),
                (true, n) => format!("{name} ({n})"),
                (false, n) => format!("{name} {n}"),
            };
            let elsewhere = candidate != *name && names.contains(&candidate);
            if !taken.contains(&candidate) && !elsewhere {
                new = candidate;
                break;
            }
            n += 1;
            if n > 9999 {
                break;
            }
        }
        taken.push(new.clone());
        parts[index].name = new;
    }
}

/// A presentation of plain text slides, or nothing if none has words.
pub(crate) fn slides(title: &str, words: &[(String, String)]) -> Option<Item> {
    if words.iter().all(|(w, _)| w.trim().is_empty()) {
        return None;
    }
    let slides = words
        .iter()
        .enumerate()
        .map(|(i, (words, notes))| {
            let mut slide = Slide::text(i as u64 + 1, tidy(words));
            slide.stage_notes = notes.trim().to_string();
            slide
        })
        .collect();
    let title = if title.trim().is_empty() {
        "Untitled"
    } else {
        title.trim()
    };
    Some(Item::new(1, title, slides))
}
