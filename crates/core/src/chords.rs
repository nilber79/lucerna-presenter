//! Chords: finding them in song charts, where they stand over the words,
//! and moving them to another key.
//!
//! A chart has its chords in square brackets among the words, such as
//! `[G]Morning [D/F#]light`, or on lines of their own above them. A song
//! keeps the words without chords, and next to them where each chord goes.

/// One chord and where it is played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    /// The letter of its line it stands over, counted from 0. After the
    /// last letter it is played once the words are over.
    pub at: usize,
    /// How it is written, such as "F#m7".
    pub name: String,
}

/// The chords of each line that has words.
pub type LineChords = Vec<Vec<Chord>>;

/// Some words and the chord played from their first letter on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sung {
    /// The chord, or nothing.
    pub chord: String,
    /// The words up to the next chord.
    pub words: String,
}

const SHARP: [char; 2] = ['#', '\u{266f}'];
const FLAT: [char; 2] = ['b', '\u{266d}'];

/// The note a word starts with, in half steps above C, and what follows.
fn root(word: &str) -> Option<(u8, &str)> {
    let mut letters = word.chars();
    let note: u8 = match letters.next()? {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        // Germans write H for B.
        'B' | 'H' => 11,
        _ => return None,
    };
    let rest = letters.as_str();
    if let Some(rest) = rest.strip_prefix(SHARP) {
        return Some(((note + 1) % 12, rest));
    }
    match rest.strip_prefix(FLAT) {
        Some(rest) => Some(((note + 11) % 12, rest)),
        None => Some((note, rest)),
    }
}

const AROUND: [char; 3] = ['(', ')', '|'];

/// Whether `word` is a chord such as "G", "F#m7", "Bb/D" or "Dsus4".
pub fn is_chord(word: &str) -> bool {
    let word = word.trim_matches(AROUND);
    if is_silence(word) {
        return true;
    }
    let mut halves = word.split('/');
    let Some((_, mut rest)) = halves.next().and_then(root) else {
        return false;
    };
    'left: while !rest.is_empty() {
        for piece in [
            "maj", "min", "sus", "dim", "aug", "add", "m", "M", "+", "-", "\u{b0}", "\u{f8}",
            "\u{394}", "(", ")", ",", "#", "b", "\u{266f}", "\u{266d}", "0", "1", "2", "3", "4",
            "5", "6", "7", "8", "9",
        ] {
            if let Some(less) = rest.strip_prefix(piece) {
                rest = less;
                continue 'left;
            }
        }
        return false;
    }
    halves.all(|bass| root(bass).is_some_and(|(_, rest)| rest.is_empty()))
}

/// Whether a word says that nobody plays.
fn is_silence(word: &str) -> bool {
    matches!(word.to_uppercase().as_str(), "N.C." | "NC")
}

/// Whether a line holds only chords.
pub fn is_chord_line(line: &str) -> bool {
    let words: Vec<&str> = line
        .split_whitespace()
        .filter(|w| !matches!(*w, "|" | "||" | "/" | "-" | "%"))
        .collect();
    // A lone "A" is more likely a word than a chord.
    !words.is_empty() && words.iter().all(|w| is_chord(w)) && line.trim() != "A"
}

/// A chart whose chords are on lines above the words, with them among the
/// words in brackets instead. Other text stays as it is.
pub fn inline(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        at += 1;
        if !is_chord_line(line) {
            out.push(line.to_string());
            continue;
        }
        let chords = columns(line);
        let words = lines.get(at).filter(|next| {
            let next = next.trim();
            !next.is_empty() && !next.contains('[') && !is_chord_line(next)
        });
        let Some(words) = words else {
            let alone: Vec<String> = chords.iter().map(|c| format!("[{}]", c.name)).collect();
            out.push(alone.join(" "));
            continue;
        };
        at += 1;
        out.push(joined(words.trim_end(), &chords));
    }
    out.join("\n")
}

/// The chords of a line that has only chords, at the letters they are above.
fn columns(line: &str) -> Vec<Chord> {
    let mut chords: Vec<Chord> = Vec::new();
    let mut before = ' ';
    for (at, letter) in line.chars().enumerate() {
        if !letter.is_whitespace() {
            match chords.last_mut() {
                Some(chord) if !before.is_whitespace() => chord.name.push(letter),
                _ => chords.push(Chord {
                    at,
                    name: letter.to_string(),
                }),
            }
        }
        before = letter;
    }
    chords.retain(|c| is_chord(&c.name));
    chords
}

/// A line with its chords in brackets among the words.
pub fn joined(words: &str, chords: &[Chord]) -> String {
    let mut out = String::new();
    for sung in sung(words, chords) {
        if !sung.chord.is_empty() {
            out += &format!("[{}]", sung.chord);
        }
        out += &sung.words;
    }
    out
}

/// A line in pieces: each chord with the words sung to it.
pub fn sung(words: &str, chords: &[Chord]) -> Vec<Sung> {
    let letters: Vec<char> = words.chars().collect();
    let place = |chord: &Chord| chord.at.min(letters.len());
    let mut out = Vec::new();
    let first = chords.first().map_or(letters.len(), place);
    if first > 0 || chords.is_empty() {
        out.push(Sung {
            chord: String::new(),
            words: letters[..first].iter().collect(),
        });
    }
    for (n, chord) in chords.iter().enumerate() {
        let from = place(chord);
        let to = chords.get(n + 1).map_or(letters.len(), place).max(from);
        out.push(Sung {
            chord: chord.name.clone(),
            words: letters[from..to].iter().collect(),
        });
    }
    out
}

/// Takes the chords in brackets out of a line.
fn taken(line: &str) -> (String, Vec<Chord>) {
    let mut words = String::new();
    let mut chords: Vec<Chord> = Vec::new();
    let mut rest = line.trim();
    while let Some((before, after)) = rest.split_once('[') {
        let Some((inside, after)) = after.split_once(']') else {
            break;
        };
        let names: Vec<&str> = inside.split_whitespace().collect();
        words.push_str(before);
        if names.is_empty() || !names.iter().all(|n| is_chord(n)) {
            words.push('[');
            words.push_str(inside);
            words.push(']');
            rest = after;
            continue;
        }
        // The spaces around a chord that stands alone would add up.
        let spaced = words.is_empty() || words.ends_with(' ');
        rest = if spaced { after.trim_start() } else { after };
        let at = words.chars().count();
        chords.extend(names.into_iter().map(|name| Chord {
            at,
            name: name.to_string(),
        }));
    }
    words.push_str(rest);
    let tidy = words.trim_end();
    let end = tidy.chars().count();
    chords.iter_mut().for_each(|c| c.at = c.at.min(end));
    (tidy.to_string(), chords)
}

/// Takes the chords in brackets out of a part's words. Chords on a line of
/// their own are played after the line before them.
pub fn split(text: &str) -> (String, LineChords) {
    let mut words: Vec<String> = Vec::new();
    let mut chords: LineChords = Vec::new();
    let mut waiting: Vec<Chord> = Vec::new();
    for line in text.lines() {
        let (line, mut found) = taken(line);
        if !line.is_empty() {
            // Chords before the first line.
            let mut all: Vec<Chord> = std::mem::take(&mut waiting);
            all.append(&mut found);
            chords.push(all);
            words.push(line);
            continue;
        }
        if found.is_empty() {
            words.push(line);
            continue;
        }
        let last = words.iter().rfind(|w| !w.is_empty());
        match (last, chords.last_mut()) {
            (Some(last), Some(there)) => {
                let end = last.chars().count();
                found.iter_mut().for_each(|c| c.at = end);
                there.append(&mut found);
            }
            _ => waiting.append(&mut found),
        }
    }
    if !waiting.is_empty() {
        // A part without words, such as an intro.
        chords.push(waiting);
    }
    while chords.last().is_some_and(Vec::is_empty) {
        chords.pop();
    }
    (words.join("\n"), chords)
}

/// Where the chords of `old` lines go once the lines are `new`: they stay
/// with the letters they stand over.
pub fn carried(old: &[&str], chords: &[Vec<Chord>], new: &[&str]) -> LineChords {
    let mut out: LineChords = vec![Vec::new(); new.len()];
    if chords.iter().all(Vec::is_empty) {
        return Vec::new();
    }
    if old.is_empty() || new.is_empty() {
        // A part without words keeps them for its first line.
        return chords.to_vec();
    }
    // Lines that are the same are found first; what is between them changed.
    let same = same_lines(old, new);
    let mut from = (0, 0);
    let ends = same.iter().copied().chain([(old.len(), new.len())]);
    for (o, n) in ends {
        between(old, chords, new, (from.0..o, from.1..n), &mut out);
        if let Some(kept) = out.get_mut(n) {
            *kept = chords.get(o).cloned().unwrap_or_default();
        }
        from = (o + 1, n + 1);
    }
    // A line that was moved or copied.
    for (at, line) in new.iter().enumerate() {
        if out[at].is_empty()
            && !same.iter().any(|(_, n)| *n == at)
            && let Some(o) = old.iter().position(|l| l == line)
        {
            out[at] = chords.get(o).cloned().unwrap_or_default();
        }
    }
    while out.last().is_some_and(Vec::is_empty) {
        out.pop();
    }
    out
}

/// The lines both have, in order: the longest row of them.
fn same_lines(old: &[&str], new: &[&str]) -> Vec<(usize, usize)> {
    let mut longest = vec![vec![0u32; new.len() + 1]; old.len() + 1];
    for o in (0..old.len()).rev() {
        for n in (0..new.len()).rev() {
            longest[o][n] = if old[o] == new[n] {
                longest[o + 1][n + 1] + 1
            } else {
                longest[o + 1][n].max(longest[o][n + 1])
            };
        }
    }
    let (mut o, mut n) = (0, 0);
    let mut out = Vec::new();
    while o < old.len() && n < new.len() {
        if old[o] == new[n] {
            out.push((o, n));
            (o, n) = (o + 1, n + 1);
        } else if longest[o + 1][n] >= longest[o][n + 1] {
            o += 1;
        } else {
            n += 1;
        }
    }
    out
}

/// Moves the chords of some changed lines onto the lines in their place.
fn between(
    old: &[&str],
    chords: &[Vec<Chord>],
    new: &[&str],
    (from, to): (std::ops::Range<usize>, std::ops::Range<usize>),
    out: &mut LineChords,
) {
    if from.is_empty() || to.is_empty() {
        return;
    }
    let was: Vec<char> = old[from.clone()].join("\n").chars().collect();
    let is: Vec<char> = new[to.clone()].join("\n").chars().collect();
    let shorter = was.len().min(is.len());
    let start = (0..shorter).take_while(|&i| was[i] == is[i]).count();
    let end = (0..shorter - start)
        .take_while(|&i| was[was.len() - 1 - i] == is[is.len() - 1 - i])
        .count();
    let mut line_start = 0;
    for line in from {
        for chord in chords.get(line).into_iter().flatten() {
            let at = line_start + chord.at;
            let before_words = was.get(at).is_some_and(|c| *c != '\n');
            let at = if at < start {
                at
            } else if at >= was.len() - end && (before_words || end > 0 && at > start) {
                at + is.len() - was.len()
            } else {
                start
            };
            // Which line that is now.
            let line = is[..at].iter().filter(|c| **c == '\n').count();
            let first = is[..at].iter().rposition(|c| *c == '\n');
            out[to.start + line].push(Chord {
                at: at - first.map_or(0, |n| n + 1),
                name: chord.name.clone(),
            });
        }
        line_start += old[line].chars().count() + 1;
    }
}

/// A key, such as G or E minor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// Its note, in half steps above C.
    pub note: u8,
    /// Whether it is a minor key.
    pub minor: bool,
}

const SHARPS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const FLATS: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
];

impl Key {
    /// Reads a key as people write it: "G", "Bb major", "F#m", "e minor".
    pub fn read(text: &str) -> Option<Key> {
        let text = text.trim();
        let mut letters = text.chars();
        let first = letters.next()?;
        // Only a note written on its own, "e minor", has a small letter.
        let text = format!("{}{}", first.to_uppercase(), letters.as_str());
        let (note, rest) = root(&text)?;
        let rest = rest.trim();
        let minor = rest == "m" || rest.to_lowercase().starts_with("min") || rest == "-";
        let major = rest.is_empty() || rest == "M" || rest.to_lowercase().starts_with("maj");
        (minor || major).then_some(Key { note, minor })
    }

    /// The key a chord is the first step of.
    fn of_chord(name: &str) -> Option<Key> {
        let (note, rest) = root(name.trim_matches(AROUND))?;
        Some(Key {
            note,
            minor: rest.starts_with('m') && !rest.starts_with("maj") || rest.starts_with("min"),
        })
    }

    /// The key some half steps higher.
    pub fn up(self, steps: i32) -> Key {
        Key {
            note: moved(self.note, steps),
            ..self
        }
    }

    /// Whether its chords are written with flats.
    pub fn flats(self) -> bool {
        // The major key with the same notes.
        let major = if self.minor {
            (self.note + 3) % 12
        } else {
            self.note
        };
        // F, Bb, Eb, Ab and Db; F# is as usual as Gb.
        matches!(major, 5 | 10 | 3 | 8 | 1)
    }

    /// How it is written.
    pub fn name(self) -> String {
        let note = note_name(self.note, self.flats());
        if self.minor {
            format!("{note}m")
        } else {
            note.to_string()
        }
    }
}

fn moved(note: u8, steps: i32) -> u8 {
    (i32::from(note) + steps).rem_euclid(12) as u8
}

fn note_name(note: u8, flats: bool) -> &'static str {
    let names = if flats { &FLATS } else { &SHARPS };
    names[usize::from(note % 12)]
}

/// The key a song seems to be in, by its first chord.
pub fn guessed<'a>(chords: impl IntoIterator<Item = &'a Chord>) -> Option<Key> {
    chords.into_iter().find_map(|c| Key::of_chord(&c.name))
}

/// A chord some half steps higher, written with flats or sharps.
pub fn transposed(name: &str, steps: i32, flats: bool) -> String {
    if steps.rem_euclid(12) == 0 || is_silence(name.trim_matches(AROUND)) {
        return name.to_string();
    }
    let halves: Vec<String> = name
        .split('/')
        .map(|half| {
            let bare = half.trim_start_matches(AROUND);
            let before = &half[..half.len() - bare.len()];
            match root(bare) {
                Some((note, rest)) => {
                    format!("{before}{}{rest}", note_name(moved(note, steps), flats))
                }
                None => half.to_string(),
            }
        })
        .collect();
    halves.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(at: usize, name: &str) -> Chord {
        Chord {
            at,
            name: name.into(),
        }
    }

    #[test]
    fn chords_are_told_from_words() {
        for yes in [
            "G",
            "F#m7",
            "Bb/D",
            "Dsus4",
            "(Em)",
            "N.C.",
            "Cmaj7",
            "A7(b9)",
            "H7",
            "B\u{266d}",
        ] {
            assert!(is_chord(yes), "{yes}");
        }
        for no in ["Go", "Amen", "", "a", "Dad", "Be", "Chorus", "Face", "G/x"] {
            assert!(!is_chord(no), "{no}");
        }
        assert!(is_chord_line("| G  /  / D | Em  C |"));
        assert!(!is_chord_line("A"));
        assert!(!is_chord_line("A new day"));
    }

    #[test]
    fn a_chart_gives_its_words_and_chords() {
        let (words, chords) = split("[G]Morning [D/F#]light\nis [Em]here[C]\n\n[G] [D]\nAgain");
        assert_eq!(words, "Morning light\nis here\n\nAgain");
        assert_eq!(chords[0], [chord(0, "G"), chord(8, "D/F#")]);
        // The line of chords comes after "is here".
        let after = [chord(3, "Em"), chord(7, "C"), chord(7, "G"), chord(7, "D")];
        assert_eq!(chords[1], after);
        assert_eq!(chords.len(), 2);
        // Spaces around a chord on its own don't add up; other brackets stay.
        let (words, chords) = split("Sing [G] now [softly]");
        assert_eq!((words.as_str(), chords[0][0].at), ("Sing now [softly]", 5));
        // An intro has no words.
        assert_eq!(split("[G] [C]\n[D]").1[0].len(), 3);
        assert_eq!(split("Plain\nwords"), ("Plain\nwords".into(), vec![]));
    }

    #[test]
    fn chords_above_the_words_go_among_them() {
        let chart = "Verse 1\nG       D/F#\nMorning light\n   Em   C\nis here\n\nG  D\n\nEnd";
        let inline = inline(chart);
        assert_eq!(
            inline,
            "Verse 1\n[G]Morning [D/F#]light\nis [Em]here[C]\n\n[G] [D]\n\nEnd"
        );
        assert_eq!(joined("is here", &split(&inline).1[2][..1]), "is [Em]here");
    }

    #[test]
    fn chords_stay_with_their_letters_when_words_change() {
        let old = ["Morning light", "is here", "to stay"];
        let chords = vec![
            vec![chord(0, "G"), chord(8, "D")],
            vec![chord(3, "Em"), chord(7, "C")],
            vec![chord(3, "G")],
        ];
        let carry = |new: &[&str]| carried(&old, &chords, new);
        assert_eq!(carry(&old), chords);
        // A word more, a line in two, a line less, a line elsewhere.
        let more = carry(&["Morning golden light", "is here", "to stay"]);
        assert_eq!(more[0], [chord(0, "G"), chord(15, "D")]);
        assert_eq!(more[1..], chords[1..]);
        let two = carry(&["Morning", "light", "is here", "to stay"]);
        assert_eq!(two[..2], [vec![chord(0, "G")], vec![chord(0, "D")]]);
        assert_eq!(carry(&["Morning light", "to stay"])[1], chords[2]);
        let moved = carry(&["to stay", "Morning light", "is here"]);
        assert_eq!(moved[0], chords[2]);
        assert_eq!(moved[1], chords[0]);
        // Typing at the end leaves the chord after the words there.
        let longer = carry(&["Morning light", "is here now", "to stay"]);
        assert_eq!(longer[1], [chord(3, "Em"), chord(7, "C")]);
        assert_eq!(carry(&["Something else"]).len(), 1);
    }

    #[test]
    fn songs_move_to_other_keys() {
        let key = |text: &str| Key::read(text).unwrap();
        assert_eq!(key("G").up(2).name(), "A");
        assert_eq!(key("Bb major").up(-2).name(), "Ab");
        assert_eq!(key("e minor").up(3).name(), "Gm");
        assert_eq!(key("F\u{266f}m").name(), "F#m");
        assert_eq!(Key::read("Moderate"), None);
        assert_eq!(Key::read(""), None);
        assert_eq!(transposed("D/F#", 1, true), "Eb/G");
        assert_eq!(transposed("F#m7", 2, false), "G#m7");
        assert_eq!(transposed("(Bbsus4)", -1, false), "(Asus4)");
        assert_eq!(transposed("N.C.", 3, true), "N.C.");
        assert_eq!(transposed("Gb", 12, false), "Gb");
        assert_eq!(
            guessed(&[chord(0, "N.C."), chord(0, "Am7")]),
            Some(key("Am"))
        );
        assert_eq!(guessed(&[chord(0, "Cmaj7")]), Some(key("C")));
    }
}
