//! Songs: words in named parts, and an arrangement that says which parts are
//! sung in which order.
//!
//! A song is a kind of content that produces ordinary slides; the engine
//! never needs to know an item is a song. Changing the words, the
//! arrangement or the lines per slide makes the item's slides again with
//! [`Song::slides`].

use crate::model::{MediaRef, Slide};

/// One named part of a song, such as "Verse 1" or "Chorus".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongPart {
    /// Name shown to the operator.
    pub name: String,
    /// The words, one sung line per text line. A blank line between lines
    /// starts a new slide there, whatever the lines per slide.
    pub text: String,
}

impl SongPart {
    /// Creates a part.
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Self {
        SongPart {
            name: name.into(),
            text: text.into(),
        }
    }

    /// The part's lines, without blank ones.
    pub fn lines(&self) -> Vec<&str> {
        self.text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect()
    }

    /// A short name for tight spaces: "Verse 1" becomes "V1", "Chorus" "C",
    /// "Pre-chorus" "PC". Names it doesn't know keep their first letters.
    pub fn short_name(&self) -> String {
        let mut words = self.name.split_whitespace();
        let Some(first) = words.next() else {
            return "?".into();
        };
        let lower = first.to_lowercase();
        let letters = match lower.as_str() {
            "pre-chorus" | "prechorus" => "PC".to_string(),
            "tag" => "Tg".to_string(),
            "outro" => "O".to_string(),
            "intro" => "In".to_string(),
            _ => first
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default(),
        };
        let number: String = words.collect::<Vec<_>>().join("");
        format!("{letters}{number}")
    }
}

/// One slide's place in a song: which arrangement entry it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SongSlide {
    /// Index into [`Song::arrangement`].
    pub entry: usize,
    /// Index into [`Song::parts`].
    pub part: usize,
    /// Which slide of that part, from 0.
    pub within: usize,
}

/// A song's words and arrangement.
#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    /// The parts, each written once.
    pub parts: Vec<SongPart>,
    /// The order parts are sung in, as indexes into `parts`. A part can
    /// appear more than once, for example a chorus after every verse.
    pub arrangement: Vec<usize>,
    /// How many lines go on each slide, 1 to 4.
    pub lines_per_slide: u8,
    /// Video behind every slide of the song, if any.
    pub background: Option<MediaRef>,
    /// The design every slide of the song is made in, if any: the words
    /// go into its "Words" placeholder (or its first text placeholder).
    pub template: Option<crate::template::Template>,
}

impl Song {
    /// The fewest lines on a slide.
    pub const MIN_LINES: u8 = 1;
    /// The most lines on a slide.
    pub const MAX_LINES: u8 = 4;

    /// A song sung in the order its parts are written, two lines a slide.
    pub fn new(parts: Vec<SongPart>) -> Self {
        let arrangement = (0..parts.len()).collect();
        Song {
            parts,
            arrangement,
            lines_per_slide: 2,
            background: None,
            template: None,
        }
    }

    /// Returns the song with this arrangement. Entries that name no part are
    /// dropped.
    pub fn with_arrangement(mut self, arrangement: Vec<usize>) -> Self {
        self.arrangement = arrangement;
        self.tidy();
        self
    }

    /// Returns the song with a background behind every slide.
    pub fn with_background(mut self, media: MediaRef) -> Self {
        self.background = Some(media);
        self
    }

    /// Sets how many lines go on a slide, kept within 1 to 4.
    pub fn set_lines_per_slide(&mut self, lines: u8) {
        self.lines_per_slide = lines.clamp(Self::MIN_LINES, Self::MAX_LINES);
    }

    /// The text of each slide of `part`, lines joined with `\n`.
    pub fn part_slides(&self, part: usize) -> Vec<String> {
        let Some(part) = self.parts.get(part) else {
            return Vec::new();
        };
        let per = usize::from(self.lines_per_slide.clamp(Self::MIN_LINES, Self::MAX_LINES));
        let mut slides = Vec::new();
        for group in part.text.split("\n\n") {
            let lines: Vec<&str> = group
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect();
            slides.extend(lines.chunks(per).map(|chunk| chunk.join("\n")));
        }
        if slides.is_empty() {
            // An empty part still gets a slide, so it can be shown blank.
            slides.push(String::new());
        }
        slides
    }

    /// The words as the words editor shows them: each part under its name
    /// in brackets, such as "[Chorus]", with a blank line between parts.
    pub fn to_text(&self) -> String {
        self.parts
            .iter()
            .map(|part| format!("[{}]\n{}", part.name, tidy_words(&part.text)))
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Replaces the parts with ones read from the words editor (see
    /// [`parts_from_text`]). The arrangement keeps its order by part name;
    /// entries for parts that are gone are dropped, and new parts are added
    /// at the end so they show up. Returns `false`, changing nothing, if the
    /// text has no parts.
    pub fn set_text(&mut self, text: &str) -> bool {
        let parts = parts_from_text(text);
        if parts.is_empty() {
            return false;
        }
        // Same parts in the same places, at most one renamed: an edit of
        // words or a name, so the arrangement stays as it is.
        let renamed = parts
            .iter()
            .zip(&self.parts)
            .filter(|(new, old)| new.name != old.name)
            .count();
        if parts.len() == self.parts.len() && renamed <= 1 {
            self.parts = parts;
            return true;
        }
        let old_names: Vec<String> = self
            .arrangement
            .iter()
            .filter_map(|&i| self.parts.get(i).map(|p| p.name.clone()))
            .collect();
        let mut arrangement: Vec<usize> = old_names
            .iter()
            .filter_map(|name| parts.iter().position(|p| &p.name == name))
            .collect();
        for (index, part) in parts.iter().enumerate() {
            let known = self.parts.iter().any(|p| p.name == part.name);
            if !known && !arrangement.contains(&index) {
                arrangement.push(index);
            }
        }
        self.parts = parts;
        self.arrangement = arrangement;
        self.tidy();
        true
    }

    /// Where each slide comes from, in slide order.
    pub fn layout(&self) -> Vec<SongSlide> {
        let mut out = Vec::new();
        for (entry, &part) in self.arrangement.iter().enumerate() {
            for within in 0..self.part_slides(part).len() {
                out.push(SongSlide {
                    entry,
                    part,
                    within,
                });
            }
        }
        out
    }

    /// The index of the first slide of arrangement entry `entry`, or the
    /// slide count when `entry` is past the end.
    pub fn entry_start(&self, entry: usize) -> usize {
        self.arrangement
            .iter()
            .take(entry)
            .map(|&part| self.part_slides(part).len())
            .sum()
    }

    /// The song's slides, numbered from 1, each with the background.
    pub fn slides(&self) -> Vec<Slide> {
        let mut slides = Vec::new();
        for &part in &self.arrangement {
            for text in self.part_slides(part) {
                let id = slides.len() as u64 + 1;
                let mut slide = Slide::text(id, text);
                slide.background = self.background.clone();
                if let Some(template) = &self.template {
                    slide = template.apply(&slide);
                    // The song's own background wins over the template's.
                    if self.background.is_some() {
                        slide.background = self.background.clone();
                    }
                }
                slides.push(slide);
            }
        }
        slides
    }

    /// Puts `part` into the arrangement at position `at` (clamped to the
    /// end). Returns where it went.
    pub fn insert_entry(&mut self, at: usize, part: usize) -> Option<usize> {
        if part >= self.parts.len() {
            return None;
        }
        let at = at.min(self.arrangement.len());
        self.arrangement.insert(at, part);
        Some(at)
    }

    /// Takes entry `at` out of the arrangement. The last entry stays, so a
    /// song always has at least one part to show.
    pub fn remove_entry(&mut self, at: usize) -> bool {
        if self.arrangement.len() <= 1 || at >= self.arrangement.len() {
            return false;
        }
        self.arrangement.remove(at);
        true
    }

    /// Moves entry `from` to position `to`.
    pub fn move_entry(&mut self, from: usize, to: usize) -> bool {
        if from >= self.arrangement.len() || to >= self.arrangement.len() || from == to {
            return false;
        }
        let part = self.arrangement.remove(from);
        self.arrangement.insert(to, part);
        true
    }

    /// Drops arrangement entries that name no part, and gives an empty
    /// arrangement the written order back.
    fn tidy(&mut self) {
        let count = self.parts.len();
        self.arrangement.retain(|&part| part < count);
        if self.arrangement.is_empty() {
            self.arrangement = (0..count).collect();
        }
    }
}

/// A song read from plain text, such as words copied from a web page or a
/// document: the title, if the text starts with one, and the song.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedSong {
    /// The first line, when it stands alone above the words.
    pub title: Option<String>,
    /// The parts, in the order written, and the arrangement the text gives.
    pub song: Song,
}

impl Song {
    /// Reads a song from plain text. Parts are separated by blank lines. A
    /// line such as "Verse 2", "Chorus:" or "[Bridge]" names the part below
    /// it; unnamed parts become "Verse 1", "Verse 2" and so on. A named part
    /// that comes again with no words, or the same words, is sung again
    /// rather than stored twice. Returns `None` if there are no words.
    pub fn from_text(text: &str) -> Option<ParsedSong> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let blocks: Vec<Vec<&str>> = text
            .split("\n\n")
            .map(|b| b.lines().map(str::trim).filter(|l| !l.is_empty()).collect())
            .filter(|b: &Vec<&str>| !b.is_empty())
            .collect();
        let mut title = None;
        let mut start = 0;
        if blocks.len() > 1 && blocks[0].len() == 1 && part_label(blocks[0][0]).is_none() {
            title = Some(blocks[0][0].to_string());
            start = 1;
        }
        let mut parts: Vec<SongPart> = Vec::new();
        let mut arrangement = Vec::new();
        let mut pending: Option<String> = None;
        let mut verses = 0;
        for block in &blocks[start..] {
            let (name, lines) = match part_label(block[0]) {
                Some(label) => (Some(label), &block[1..]),
                None => (pending.take(), &block[..]),
            };
            if lines.is_empty() {
                // A label alone: a repeat if the part exists, else it names
                // the next block.
                let name = name.expect("a block is never empty");
                match parts.iter().position(|p| p.name == name) {
                    Some(existing) => arrangement.push(existing),
                    None => pending = Some(name),
                }
                continue;
            }
            let words = lines.join("\n");
            let name = name.unwrap_or_else(|| {
                verses += 1;
                format!("Verse {verses}")
            });
            if name.starts_with("Verse") {
                verses = verses.max(
                    name.trim_start_matches("Verse")
                        .trim()
                        .parse()
                        .unwrap_or(verses),
                );
            }
            match parts.iter().position(|p| p.name == name && p.text == words) {
                Some(existing) => arrangement.push(existing),
                None => {
                    parts.push(SongPart::new(name, words));
                    arrangement.push(parts.len() - 1);
                }
            }
        }
        if parts.is_empty() {
            return None;
        }
        Some(ParsedSong {
            title,
            song: Song::new(parts).with_arrangement(arrangement),
        })
    }
}

/// Reads parts from the words editor. A line in square brackets, such as
/// "[Verse 1]" or "[Ending]", or a plain label such as "Chorus:", starts a
/// part with that name. Inside a part, one blank line starts a new slide;
/// blank lines before the next name are dropped. Words above the first name
/// become "Verse 1". Text with no names at all is read as copied words (see
/// [`Song::from_text`]), where blank lines separate verses.
pub fn parts_from_text(text: &str) -> Vec<SongPart> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let has_names = text.lines().any(|line| name_line(line).is_some());
    if !has_names {
        return Song::from_text(&text)
            .map(|parsed| {
                let mut parts = parsed.song.parts;
                // A lone first line is a title for copied words, but here
                // it's words.
                if let Some(title) = parsed.title {
                    match parts.first_mut() {
                        Some(first) => first.text = format!("{title}\n\n{}", first.text),
                        None => parts.push(SongPart::new("Verse 1", title)),
                    }
                }
                parts
            })
            .unwrap_or_default();
    }
    let mut parts: Vec<SongPart> = Vec::new();
    let mut name: Option<String> = None;
    let mut lines: Vec<&str> = Vec::new();
    let flush = |name: &mut Option<String>, lines: &mut Vec<&str>, parts: &mut Vec<SongPart>| {
        let words = tidy_words(&lines.join("\n"));
        match name.take() {
            Some(name) => parts.push(SongPart::new(name, words)),
            None if !words.is_empty() => parts.push(SongPart::new("Verse 1", words)),
            None => {}
        }
        lines.clear();
    };
    for line in text.lines() {
        if let Some(next) = name_line(line) {
            flush(&mut name, &mut lines, &mut parts);
            name = Some(next);
        } else {
            lines.push(line.trim());
        }
    }
    flush(&mut name, &mut lines, &mut parts);
    parts
}

/// Trims words: no blank lines at the start or end, and runs of blank
/// lines inside become one (one slide break).
fn tidy_words(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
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

/// The part name a line in the words editor gives: anything in square
/// brackets, or a plain label (see [`part_label`]).
fn name_line(line: &str) -> Option<String> {
    let line = line.trim();
    if let Some(inner) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
        let inner = inner.trim();
        if !inner.is_empty() {
            return Some(inner.to_string());
        }
    }
    part_label(line)
}

/// The part name a label line gives, such as "Chorus" for "CHORUS:" or
/// "Verse 2" for "[verse 2]", or `None` if the line is words.
fn part_label(line: &str) -> Option<String> {
    const KINDS: [(&str, &str); 13] = [
        ("verse", "Verse"),
        ("chorus", "Chorus"),
        ("refrain", "Refrain"),
        ("bridge", "Bridge"),
        ("pre-chorus", "Pre-chorus"),
        ("prechorus", "Pre-chorus"),
        ("tag", "Tag"),
        ("intro", "Intro"),
        ("outro", "Outro"),
        ("ending", "Ending"),
        ("interlude", "Interlude"),
        ("coda", "Coda"),
        ("vamp", "Vamp"),
    ];
    let cleaned = line
        .trim()
        .trim_matches(|c| matches!(c, '[' | ']' | '(' | ')' | ':'))
        .trim();
    let mut words = cleaned.split_whitespace();
    let first = words.next()?.to_lowercase();
    let rest: Vec<&str> = words.collect();
    let (_, name) = KINDS.iter().find(|(kind, _)| *kind == first)?;
    if rest.len() > 1 || rest.iter().any(|w| w.len() > 3) {
        return None;
    }
    Some(match rest.first() {
        Some(number) => format!("{name} {number}"),
        None => name.to_string(),
    })
}

/// Where entry `index` ends up after moving entry `from` to `to`.
pub fn moved_index(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < index && to >= index {
        index - 1
    } else if from > index && to <= index {
        index + 1
    } else {
        index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> Song {
        Song::new(vec![
            SongPart::new("Verse 1", "a\nb\nc\nd"),
            SongPart::new("Chorus", "x\ny"),
            SongPart::new("Verse 2", "e\nf\ng"),
        ])
    }

    #[test]
    fn slides_follow_the_arrangement_and_lines_per_slide() {
        let mut s = song().with_arrangement(vec![0, 1, 2, 1]);
        let texts: Vec<_> = s.slides().iter().map(text).collect();
        assert_eq!(texts, ["a\nb", "c\nd", "x\ny", "e\nf", "g", "x\ny"]);
        s.set_lines_per_slide(1);
        assert_eq!(s.slides().len(), 4 + 2 + 3 + 2);
        s.set_lines_per_slide(9);
        assert_eq!(s.lines_per_slide, 4);
        assert_eq!(s.slides().len(), 4);
    }

    #[test]
    fn layout_and_entry_start_agree() {
        let s = song().with_arrangement(vec![0, 1, 2, 1]);
        let layout = s.layout();
        assert_eq!(layout.len(), s.slides().len());
        for entry in 0..4 {
            let start = s.entry_start(entry);
            assert_eq!(layout[start].entry, entry);
            assert_eq!(layout[start].within, 0);
        }
        assert_eq!(s.entry_start(4), layout.len());
    }

    #[test]
    fn editing_the_arrangement() {
        let mut s = song();
        assert_eq!(s.insert_entry(1, 1), Some(1));
        assert_eq!(s.arrangement, [0, 1, 1, 2]);
        assert!(s.move_entry(3, 0));
        assert_eq!(s.arrangement, [2, 0, 1, 1]);
        assert!(s.remove_entry(2));
        assert_eq!(s.arrangement, [2, 0, 1]);
        assert_eq!(s.insert_entry(0, 9), None);
        let mut one = Song::new(vec![SongPart::new("Verse", "a")]);
        assert!(!one.remove_entry(0));
    }

    #[test]
    fn bad_arrangements_are_tidied() {
        assert_eq!(song().with_arrangement(vec![5, 1]).arrangement, [1]);
        assert_eq!(song().with_arrangement(vec![]).arrangement, [0, 1, 2]);
    }

    #[test]
    fn empty_parts_still_show_a_slide() {
        let s = Song::new(vec![SongPart::new("Verse 1", "\n  \n")]);
        assert_eq!(s.slides().len(), 1);
    }

    #[test]
    fn short_names() {
        let short = |n: &str| SongPart::new(n, "").short_name();
        assert_eq!(short("Verse 1"), "V1");
        assert_eq!(short("Chorus"), "C");
        assert_eq!(short("Pre-chorus 2"), "PC2");
        assert_eq!(short("Bridge"), "B");
        assert_eq!(short(""), "?");
    }

    #[test]
    fn moved_index_tracks_entries() {
        // Moving entry 0 to 2 in [A, B, C] gives [B, C, A].
        assert_eq!(moved_index(0, 0, 2), 2);
        assert_eq!(moved_index(1, 0, 2), 0);
        assert_eq!(moved_index(2, 0, 2), 1);
        assert_eq!(moved_index(1, 2, 0), 2);
        assert_eq!(moved_index(3, 0, 2), 3);
    }

    #[test]
    fn songs_from_copied_text() {
        let text = "Blessed Assurance\r\n\r\nVerse 1\nBlessed assurance\nJesus is mine\n\n\
                    Chorus:\nThis is my story\nThis is my song\n\n\
                    Perfect submission\nAll is at rest\n\n[Chorus]\n";
        let parsed = Song::from_text(text).unwrap();
        assert_eq!(parsed.title.as_deref(), Some("Blessed Assurance"));
        let names: Vec<_> = parsed.song.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Verse 1", "Chorus", "Verse 2"]);
        assert_eq!(parsed.song.arrangement, [0, 1, 2, 1]);
    }

    #[test]
    fn unlabelled_text_becomes_verses() {
        let parsed = Song::from_text("one\ntwo\n\nthree\nfour").unwrap();
        assert_eq!(parsed.title, None);
        assert_eq!(parsed.song.parts[1].name, "Verse 2");
        assert!(Song::from_text("  \n\n ").is_none());
    }

    #[test]
    fn label_lines_are_told_from_words() {
        assert_eq!(part_label("CHORUS:"), Some("Chorus".into()));
        assert_eq!(part_label("(Verse 3)"), Some("Verse 3".into()));
        assert_eq!(part_label("Verse of the day is here"), None);
        assert_eq!(part_label("Amazing grace"), None);
    }

    #[test]
    fn background_goes_on_every_slide() {
        let s = song().with_background(MediaRef::looping("loop.mp4"));
        assert!(s.slides().iter().all(|slide| slide.background.is_some()));
    }

    #[test]
    fn blank_lines_force_slide_breaks() {
        let mut song = Song::new(vec![SongPart::new("Verse 1", "a\nb\nc\n\nd")]);
        song.set_lines_per_slide(2);
        assert_eq!(song.part_slides(0), ["a\nb", "c", "d"]);
        song.set_lines_per_slide(4);
        assert_eq!(song.part_slides(0), ["a\nb\nc", "d"]);
    }

    #[test]
    fn words_editor_round_trip() {
        let song = song();
        let text = song.to_text();
        assert!(text.starts_with("[Verse 1]\n"));
        let mut again = song.clone();
        assert!(again.set_text(&text));
        assert_eq!(again, song);
    }

    #[test]
    fn editing_words_keeps_the_arrangement_by_name() {
        let mut song = Song::new(vec![
            SongPart::new("Verse 1", "a"),
            SongPart::new("Chorus", "c"),
            SongPart::new("Verse 2", "b"),
        ])
        .with_arrangement(vec![0, 1, 2, 1]);
        // Renaming one part keeps the arrangement, repeats and all.
        let mut renamed = song.clone();
        assert!(renamed.set_text("[Verse 1]\na\n[Refrain]\nc\n[Verse 2]\nb"));
        assert_eq!(renamed.arrangement, [0, 1, 2, 1]);
        assert_eq!(renamed.parts[1].name, "Refrain");
        // Chorus renamed to Refrain, a Bridge added, Verse 2 moved first.
        assert!(song.set_text("[Verse 2]\nb\n\n[Verse 1]\na\n[Refrain]\nc\n[Bridge]\nd"));
        let names: Vec<&str> = song
            .arrangement
            .iter()
            .map(|&i| song.parts[i].name.as_str())
            .collect();
        assert_eq!(names, ["Verse 1", "Verse 2", "Refrain", "Bridge"]);
        assert!(!song.set_text("  \n "));
    }

    #[test]
    fn any_bracketed_name_starts_a_part() {
        let parts = parts_from_text("intro words\n[Ending 2]\nx\n\n\n\ny\n\n");
        assert_eq!(parts[0], SongPart::new("Verse 1", "intro words"));
        assert_eq!(parts[1], SongPart::new("Ending 2", "x\n\ny"));
    }

    fn text(slide: &Slide) -> String {
        slide.elements[0].words().unwrap()
    }
}
