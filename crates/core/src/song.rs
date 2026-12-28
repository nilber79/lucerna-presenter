//! Songs: words in named parts, and an arrangement that says which parts are
//! sung in which order.
//!
//! A song is a kind of content that produces ordinary slides; the engine
//! never needs to know an item is a song. Changing the words, the
//! arrangement or the lines per slide makes the item's slides again with
//! [`Song::slides`].

use crate::chords::{self, Chord, Key, LineChords};
use crate::design::{Run, RunFormat};
use crate::model::{Cue, Element, Guide, MediaRef, Rect, Slide};
use crate::template::{CREDITS, Slot, Template, WORDS, main_text};

/// One named part of a song, such as "Verse 1" or "Chorus".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongPart {
    /// Name shown to the operator.
    pub name: String,
    /// The words, one sung line per text line. A blank line between lines
    /// starts a new slide there, whatever the lines per slide.
    pub text: String,
    /// The chords of each line, as they were written. A part without words
    /// has them all on one line.
    pub chords: LineChords,
}

impl SongPart {
    /// Creates a part.
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Self {
        SongPart {
            name: name.into(),
            text: text.into(),
            chords: Vec::new(),
        }
    }

    /// Creates a part from words that may have chords among them in
    /// brackets, such as `[G]Morning`.
    pub fn from_chart(name: impl Into<String>, chart: &str) -> Self {
        let (text, chords) = chords::split(chart);
        SongPart {
            name: name.into(),
            text,
            chords,
        }
    }

    /// The words with their chords in brackets.
    pub fn chart(&self) -> String {
        let mut chords = self.chords.iter();
        let mut next = || chords.next().map_or(&[][..], Vec::as_slice);
        if self.lines().is_empty() {
            return chords::joined("", next());
        }
        let lines = self.text.lines().map(|line| match line.trim() {
            "" => String::new(),
            words => chords::joined(words, next()),
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    /// Changes the words. The chords stay with the letters they are over.
    pub fn set_words(&mut self, text: String) {
        if !self.chords.is_empty() {
            let old = self.clone();
            self.text = text;
            self.take_chords(&old);
        } else {
            self.text = text;
        }
    }

    /// Puts the chords of `old` on these words.
    fn take_chords(&mut self, old: &SongPart) {
        self.chords = chords::carried(&old.lines(), &old.chords, &self.lines());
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

/// Where a song's credits show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Credits {
    /// Nowhere.
    #[default]
    Hidden,
    /// At the bottom of the first slide.
    First,
    /// At the bottom of the last slide.
    Last,
    /// On a slide of their own after the last one.
    Own,
}

/// Who wrote a song, and what a license report needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SongDetails {
    /// Who wrote it.
    pub author: String,
    /// The copyright line.
    pub copyright: String,
    /// The CCLI song number.
    pub ccli: String,
    /// The key it is sung in.
    pub key: String,
    /// How fast it goes, in beats a minute, as it was written: "72" or
    /// "72 BPM".
    pub tempo: String,
    /// Where the credits show.
    pub credits: Credits,
    /// How many half steps higher than its chords were written it is
    /// played.
    pub steps: i8,
    /// The fret of the capo: the band sees the chords to finger, which
    /// sound this many half steps higher.
    pub capo: u8,
}

/// A chord on a slide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideChord {
    /// The line of the song's words on the slide, from 0.
    pub line: usize,
    /// The chord, in the key it is played in.
    pub chord: Chord,
}

impl SongDetails {
    /// The beats a minute, if the tempo has a number.
    pub fn beats(&self) -> Option<u32> {
        let digits: String = self
            .tempo
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().ok().filter(|beats| *beats > 0)
    }

    /// The credits as shown on a slide.
    pub fn line(&self) -> String {
        let mut parts = Vec::new();
        for text in [self.author.trim(), self.copyright.trim()] {
            if !text.is_empty() {
                parts.push(text.to_string());
            }
        }
        if !self.ccli.trim().is_empty() {
            parts.push(format!("CCLI Song #{}", self.ccli.trim()));
        }
        parts.join("  \u{00b7}  ")
    }

    /// The credits as shown on a slide of their own.
    fn lines(&self) -> String {
        self.line().replace("  \u{00b7}  ", "\n")
    }
}

/// An arrangement kept under a name, such as "Short" or "Easter".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedArrangement {
    /// Its name.
    pub name: String,
    /// The parts in order, as indexes into [`Song::parts`].
    pub order: Vec<usize>,
}

/// Notes and cues for one slide of a part. They show every time the part
/// is sung.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartExtra {
    /// The part's name.
    pub part: String,
    /// Which slide of the part, from 0.
    pub within: usize,
    /// Notes for the stage.
    pub notes: String,
    /// What happens when the slide goes on screen.
    pub cue: Cue,
    /// The slide's words where some look different from the rest, such as
    /// one in bold. Used while the words are still the same.
    pub words: Vec<Run>,
    /// The slide's own guides for the designer.
    pub guides: Vec<Guide>,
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
    /// The design of the slide with the credits, if not the same.
    pub credits_template: Option<Template>,
    /// Author, copyright and so on.
    pub details: SongDetails,
    /// Arrangements kept to switch to.
    pub arrangements: Vec<NamedArrangement>,
    /// Notes and cues on single slides.
    pub extras: Vec<PartExtra>,
    /// The lyricsfile (YAML) the song came from, as it was, or empty. It has
    /// the time each line is sung; the words may have changed since.
    pub lyricsfile: String,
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
            credits_template: None,
            details: SongDetails::default(),
            arrangements: Vec::new(),
            extras: Vec::new(),
            lyricsfile: String::new(),
        }
    }

    /// Keeps the present order under `name`, replacing one of that name.
    pub fn keep_arrangement(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let order = self.arrangement.clone();
        match self.arrangements.iter_mut().find(|a| a.name == name) {
            Some(kept) => kept.order = order,
            None => self.arrangements.push(NamedArrangement {
                name: name.to_string(),
                order,
            }),
        }
    }

    /// Whether any part has chords.
    pub fn has_chords(&self) -> bool {
        self.parts.iter().any(|p| !p.chords.is_empty())
    }

    /// The key the chords are written in: the song's, or by its first
    /// chord.
    pub fn written_key(&self) -> Option<Key> {
        let all = self.parts.iter().flat_map(|p| p.chords.iter().flatten());
        Key::read(&self.details.key).or_else(|| chords::guessed(all))
    }

    /// The key it sounds in, as it is written: transposed, if it is.
    pub fn sung_key(&self) -> String {
        match (self.details.steps, self.written_key()) {
            (0, _) | (_, None) => self.details.key.trim().to_string(),
            (steps, Some(key)) => key.up(steps.into()).name(),
        }
    }

    /// The chords of each slide of `part`, as the band sees them.
    fn part_chords(&self, part: usize) -> Vec<Vec<SlideChord>> {
        let Some(from) = self.parts.get(part).filter(|p| !p.chords.is_empty()) else {
            return Vec::new();
        };
        let steps = i32::from(self.details.steps) - i32::from(self.details.capo);
        let flats = self.written_key().is_some_and(|k| k.up(steps).flats());
        let mut lines = from.chords.iter();
        let mut slides = Vec::new();
        for text in self.part_slides(part) {
            let mut slide = Vec::new();
            for (line, _) in text.split('\n').enumerate() {
                for chord in lines.next().into_iter().flatten() {
                    slide.push(SlideChord {
                        line,
                        chord: Chord {
                            at: chord.at,
                            name: chords::transposed(&chord.name, steps, flats),
                        },
                    });
                }
            }
            slides.push(slide);
        }
        slides
    }

    /// Switches to a kept arrangement. Returns whether there is one.
    pub fn use_arrangement(&mut self, name: &str) -> bool {
        let Some(kept) = self.arrangements.iter().find(|a| a.name == name) else {
            return false;
        };
        self.arrangement = kept.order.clone();
        self.tidy();
        true
    }

    /// The name of the kept arrangement in use, if it is one.
    pub fn arrangement_name(&self) -> Option<&str> {
        self.arrangements
            .iter()
            .find(|a| a.order == self.arrangement)
            .map(|a| a.name.as_str())
    }

    /// Changes the notes and cue of the slide at `index`, on every repeat
    /// of its part.
    pub fn edit_extra(&mut self, index: usize, change: impl FnOnce(&mut PartExtra)) {
        let Some(at) = self.layout().get(index).copied() else {
            return;
        };
        let name = self.parts[at.part].name.clone();
        let found = self
            .extras
            .iter()
            .position(|e| e.part == name && e.within == at.within);
        let slot = found.unwrap_or_else(|| {
            self.extras.push(PartExtra {
                part: name,
                within: at.within,
                ..PartExtra::default()
            });
            self.extras.len() - 1
        });
        change(&mut self.extras[slot]);
        self.extras.retain(|e| {
            !e.notes.is_empty() || !e.cue.is_empty() || !e.words.is_empty() || !e.guides.is_empty()
        });
    }

    /// Moves kept arrangements onto new parts by part name.
    fn rename_kept(&mut self, old: &[SongPart]) {
        let parts = &self.parts;
        for kept in &mut self.arrangements {
            kept.order = kept
                .order
                .iter()
                .filter_map(|&i| old.get(i))
                .filter_map(|p| parts.iter().position(|n| n.name == p.name))
                .collect();
        }
        self.arrangements.retain(|a| !a.order.is_empty());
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

    /// The words as [`Self::to_text`] writes them, with their chords in
    /// brackets.
    pub fn to_chart(&self) -> String {
        self.parts
            .iter()
            .map(|part| format!("[{}]\n{}", part.name, tidy_words(&part.chart())))
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Replaces the parts with ones read from the words editor (see
    /// [`parts_from_text`]). The arrangement keeps its order by part name;
    /// entries for parts that are gone are dropped, and new parts are added
    /// at the end so they show up. Chords stay with their words. Returns
    /// `false`, changing nothing, if the text has no parts.
    pub fn set_text(&mut self, text: &str) -> bool {
        let mut parts = parts_from_text(text);
        for (at, part) in parts.iter_mut().enumerate() {
            let same = |p: &&SongPart| p.name == part.name;
            let old = self.parts.iter().find(same).or_else(|| self.parts.get(at));
            if let Some(old) = old.filter(|_| part.chords.is_empty()) {
                part.take_chords(old);
            }
        }
        self.set_parts(parts)
    }

    /// Replaces the parts as [`Self::set_text`] does, with the chords as the
    /// text has them: in brackets, or on lines above the words.
    pub fn set_chart(&mut self, text: &str) -> bool {
        let parts = parts_of_chart(text, &self.parts);
        self.set_parts(parts)
    }

    /// Replaces the parts as [`Self::set_text`] does.
    pub fn set_parts(&mut self, parts: Vec<SongPart>) -> bool {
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
            for (new, old) in parts.iter().zip(&self.parts) {
                for extra in self.extras.iter_mut().filter(|e| e.part == old.name) {
                    extra.part = new.name.clone();
                }
            }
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
        let old = std::mem::replace(&mut self.parts, parts);
        self.arrangement = arrangement;
        self.rename_kept(&old);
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

    /// The slide that shows the credits, if any does.
    pub fn credits_slide(&self) -> Option<usize> {
        if self.details.line().is_empty() {
            return None;
        }
        match self.details.credits {
            Credits::Hidden => None,
            Credits::First => Some(0),
            Credits::Last => self.layout().len().checked_sub(1),
            Credits::Own => Some(self.layout().len()),
        }
    }

    /// The design of the slide at `index`.
    fn template_at(&self, index: usize) -> Option<&Template> {
        self.credits_template
            .as_ref()
            .filter(|_| self.credits_slide() == Some(index))
            .or(self.template.as_ref())
    }

    /// The slide with only the credits.
    fn credits_page(&self, id: u64) -> Slide {
        let mut slide = Slide::text(id, self.details.lines());
        let template = self.template_at(self.layout().len());
        // Without a place for credits, they go where words go.
        if template.is_none_or(|t| t.placeholders().contains(&CREDITS)) {
            slide.elements[0].slot = Some(Slot::Placeholder(CREDITS.into()));
        }
        match template {
            Some(template) => slide = template.apply(&slide),
            None => {
                if let Some(text) = slide.elements[0].text_box_mut() {
                    text.style.size = 0.05;
                    text.style.bold = false;
                }
            }
        }
        if let Some(background) = self.behind_credits() {
            slide.background = background;
        }
        slide
    }

    /// The video or picture behind the credits: the song's, unless their own
    /// design has one, a color or a blend. `None` when the design they share
    /// with the words decides.
    fn behind_credits(&self) -> Option<Option<MediaRef>> {
        let own = self.credits_template.as_ref().map(|t| &t.slide);
        if let Some(own) = own.filter(|s| s.background.is_some() || s.fill.is_some()) {
            return Some(own.background.clone());
        }
        self.background.is_some().then(|| self.background.clone())
    }

    /// The song's slides, numbered from 1, each with the background.
    pub fn slides(&self) -> Vec<Slide> {
        let shown = self.credits_slide();
        let mut slides: Vec<Slide> = Vec::new();
        for &part in &self.arrangement {
            let mut chords = self.part_chords(part).into_iter();
            for (within, text) in self.part_slides(part).into_iter().enumerate() {
                let id = slides.len() as u64 + 1;
                let mut slide = Slide::text(id, text);
                let chords = chords.next().unwrap_or_default();
                slide.background = self.background.clone();
                if let Some(template) = self.template_at(slides.len()) {
                    slide = template.apply(&slide);
                    // The song's own background wins over the template's.
                    if shown == Some(slides.len()) {
                        if let Some(background) = self.behind_credits() {
                            slide.background = background;
                        }
                    } else if self.background.is_some() {
                        slide.background = self.background.clone();
                    }
                }
                let name = &self.parts[part].name;
                if let Some(extra) = self
                    .extras
                    .iter()
                    .find(|e| &e.part == name && e.within == within)
                {
                    slide.stage_notes = extra.notes.clone();
                    slide.cue = extra.cue.clone();
                    slide.guides.extend(&extra.guides);
                    if let Some(words) =
                        main_text(&slide).and_then(|i| slide.elements[i].text_box_mut())
                    {
                        let marked: String = extra.words.iter().map(|r| r.text.as_str()).collect();
                        if marked == words.text() && !extra.words.is_empty() {
                            words.runs = extra.words.clone();
                        }
                    }
                }
                slide.chords = chords;
                slides.push(slide);
            }
        }
        let line = self.details.line();
        for (index, slide) in slides.iter_mut().enumerate() {
            let here = shown == Some(index);
            let place = slide.elements.iter().position(is_credits);
            match (place, here) {
                (Some(at), true) => {
                    if let Some(text) = slide.elements[at].text_box_mut() {
                        text.set_text(&line);
                    }
                }
                (Some(at), false) => {
                    slide.elements.remove(at);
                }
                (None, true) => slide.elements.push(credits_line(&line)),
                (None, false) => {}
            }
        }
        if shown == Some(slides.len()) {
            slides.push(self.credits_page(slides.len() as u64 + 1));
        }
        slides
    }

    /// The background the credits' own design has after their slide `old`
    /// became `slide`: a new one is only behind the credits.
    fn credits_backdrop(&self, old: &Slide, slide: &Slide) -> Option<MediaRef> {
        if old.background != slide.background {
            return slide.background.clone();
        }
        self.credits_template
            .as_ref()
            .and_then(|t| t.slide.background.clone())
    }

    /// Takes over slide `index` as changed in the designer. Its look becomes
    /// the look of the whole song; its words, notes and cue change its part,
    /// so they change wherever the part is sung.
    pub fn set_slide(&mut self, index: usize, slide: &Slide) {
        let before = self.slides();
        let Some(old) = before.get(index) else {
            return;
        };
        let own_credits = self.credits_template.is_some() && self.credits_slide() == Some(index);
        let Some(at) = self.layout().get(index).copied() else {
            // The slide with only the credits: just its look can change.
            let mut design = credits_design(slide);
            let backdrop = own_credits && old.background != slide.background;
            if backdrop || design != credits_design(old) {
                design.background = self.credits_backdrop(old, slide);
                let name = self
                    .credits_template
                    .as_ref()
                    .map_or("", |t| t.name.as_str());
                self.credits_template = Some(Template::from_slide(name, &design));
            } else if old.background != slide.background {
                self.background = slide.background.clone();
            }
            return;
        };
        let words_of = |s: &Slide| main_text(s).and_then(|i| s.elements[i].text_box().cloned());
        let (was, now) = (words_of(old), words_of(slide));
        self.edit_extra(index, |extra| {
            extra.notes = slide.stage_notes.clone();
            extra.cue = slide.cue.clone();
            extra.guides = slide.guides.clone();
            extra.guides.retain(|g| !g.design);
            if let Some(now) = &now {
                let plain = now.runs.iter().all(|r| r.format == RunFormat::default());
                extra.words = if plain { Vec::new() } else { now.runs.clone() };
            }
        });
        let backdrop = old.background != slide.background;
        if backdrop && !own_credits {
            self.background = slide.background.clone();
        }
        let credits_backdrop = self.credits_backdrop(old, slide);
        let design = song_design(slide);
        if (backdrop && own_credits) || design != song_design(old) {
            let mut slide = design;
            let template = if own_credits {
                &mut self.credits_template
            } else {
                &mut self.template
            };
            let kept = template.as_ref().and_then(|t| {
                let had = !old.elements.iter().any(is_credits);
                had.then(|| t.slide.elements.iter().find(|e| is_credits(e)).cloned())?
            });
            slide.elements.extend(kept);
            slide.background = if own_credits {
                credits_backdrop
            } else {
                template
                    .as_ref()
                    .and_then(|t| t.slide.background.clone())
                    .filter(|_| self.background.is_none() && !backdrop)
            };
            let name = template.as_ref().map_or("", |t| t.name.as_str());
            *template = Some(Template::from_slide(name, &slide));
        }
        if let Some(now) = now
            && was.is_none_or(|w| w.text() != now.text())
        {
            self.set_slide_words(at.part, at.within, &now.text());
        }
    }

    /// Replaces the words of one slide of a part. A blank line in `text`
    /// starts another slide; no words at all take the slide away.
    fn set_slide_words(&mut self, part: usize, within: usize, text: &str) {
        let per = usize::from(self.lines_per_slide.clamp(Self::MIN_LINES, Self::MAX_LINES));
        let Some(part) = self.parts.get_mut(part) else {
            return;
        };
        let mut number = 0;
        let mut found = false;
        let mut groups: Vec<String> = Vec::new();
        for group in part.text.split("\n\n") {
            let lines: Vec<&str> = group
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect();
            let mut chunks: Vec<String> = Vec::new();
            for chunk in lines.chunks(per) {
                if number == within {
                    found = true;
                    let new = tidy_words(text);
                    if !new.is_empty() {
                        chunks.push(new);
                    }
                } else {
                    chunks.push(chunk.join("\n"));
                }
                number += 1;
            }
            if !chunks.is_empty() {
                groups.push(chunks.join("\n"));
            }
        }
        if !found {
            groups.push(tidy_words(text));
        }
        part.set_words(tidy_words(&groups.join("\n\n")));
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

/// Whether an element shows the song's credits.
fn is_credits(element: &Element) -> bool {
    element.slot == Some(Slot::Placeholder(CREDITS.into()))
}

/// The credits as a song without its own place for them shows them.
fn credits_line(words: &str) -> Element {
    let mut line = Element::text(
        words,
        Rect {
            x: 0.05,
            y: 0.92,
            width: 0.9,
            height: 0.05,
        },
    );
    if let Some(text) = line.text_box_mut() {
        text.style.size = 0.025;
        text.style.bold = false;
    }
    line.slot = Some(Slot::Placeholder(CREDITS.into()));
    line
}

/// Only what the slide with the credits looks like. The box they are in is
/// their placeholder.
fn credits_design(slide: &Slide) -> Slide {
    let mut out = slide.clone();
    if !out.elements.iter().any(is_credits)
        && let Some(words) = main_text(&out)
    {
        out.elements[words].slot = Some(Slot::Placeholder(CREDITS.into()));
    }
    for element in out.elements.iter_mut().filter(|e| is_credits(e)) {
        if let Some(text) = element.text_box_mut() {
            text.runs = vec![Run::plain("Credits")];
        }
    }
    out.stage_notes.clear();
    out.chords.clear();
    out.cue = Cue::default();
    out.template = None;
    out.background = None;
    out
}

/// Only what a slide looks like: without the words of its placeholders, its
/// notes or its cue. Its main text box is the "Words" placeholder.
fn song_design(slide: &Slide) -> Slide {
    let mut out = slide.clone();
    if let Some(words) = main_text(&out) {
        out.elements[words].slot = Some(Slot::Placeholder(WORDS.into()));
    }
    for element in &mut out.elements {
        if let Some(Slot::Placeholder(name)) = element.slot.clone()
            && element.source.is_none()
            && let Some(text) = element.text_box_mut()
        {
            text.runs = vec![Run::plain(name)];
        }
    }
    out.stage_notes.clear();
    out.chords.clear();
    out.cue = Cue::default();
    // Its own guides are only on this slide.
    out.guides.retain(|g| g.design);
    out.template = None;
    out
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
        let text = chords::inline(&text);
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
            let part = SongPart::from_chart(name, &words);
            let same = |p: &SongPart| p.name == part.name && p.text == part.text;
            match parts.iter().position(same) {
                Some(existing) => arrangement.push(existing),
                None => {
                    parts.push(part);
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
                        Some(first) => {
                            first.text = format!("{title}\n\n{}", first.text);
                            if !first.chords.is_empty() {
                                first.chords.insert(0, Vec::new());
                            }
                        }
                        None => parts.push(SongPart::new("Verse 1", title)),
                    }
                }
                parts
            })
            .unwrap_or_default();
    }
    named_parts(&text, name_line, SongPart::new)
}

/// Reads parts as [`parts_from_text`] does, with chords in brackets or on
/// lines above the words. A chord alone on its line, such as "[C]", is one,
/// unless a part in `known` has that name.
fn parts_of_chart(text: &str, known: &[SongPart]) -> Vec<SongPart> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = chords::inline(&text);
    let named = |line: &str| {
        name_line(line).filter(|n| !chords::is_chord(n) || known.iter().any(|p| &p.name == n))
    };
    if !text.lines().any(|line| named(line).is_some()) {
        return parts_from_text(&text);
    }
    named_parts(&text, named, |name, words| {
        SongPart::from_chart(name, &words)
    })
}

/// Reads parts under their names.
fn named_parts(
    text: &str,
    name_line: impl Fn(&str) -> Option<String>,
    make: impl Fn(String, String) -> SongPart,
) -> Vec<SongPart> {
    let mut parts: Vec<SongPart> = Vec::new();
    let mut name: Option<String> = None;
    let mut lines: Vec<&str> = Vec::new();
    let flush = |name: &mut Option<String>, lines: &mut Vec<&str>, parts: &mut Vec<SongPart>| {
        let words = tidy_words(&lines.join("\n"));
        match name.take() {
            Some(name) => parts.push(make(name, words)),
            None if !words.is_empty() => parts.push(make("Verse 1".into(), words)),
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
        // "[G] [C]" is no name.
        if !inner.is_empty() && !inner.contains(']') {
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

    #[test]
    fn a_tempo_is_a_number_among_words() {
        let beats = |tempo: &str| {
            SongDetails {
                tempo: tempo.into(),
                ..Default::default()
            }
            .beats()
        };
        assert_eq!(beats("72"), Some(72));
        assert_eq!(beats("Moderate, 96 BPM"), Some(96));
        assert_eq!(beats("Slowly"), None);
        assert_eq!(beats("0"), None);
    }

    #[test]
    fn chords_are_on_the_slides_in_the_key_that_is_sung() {
        let mut song = Song::new(vec![
            SongPart::from_chart("Intro", "[G] [D]"),
            SongPart::from_chart("Verse 1", "[G]One\nTwo [D/F#]two\n\n[Em]Three\nFour[C]"),
        ]);
        let names = |song: &Song, slide: usize| -> Vec<(usize, usize, String)> {
            let slides = song.slides();
            let chords = slides[slide].chords.iter();
            chords
                .map(|c| (c.line, c.chord.at, c.chord.name.clone()))
                .collect()
        };
        let there = |line, at, name: &str| (line, at, name.to_string());
        assert_eq!(names(&song, 0), [there(0, 0, "G"), there(0, 0, "D")]);
        assert_eq!(names(&song, 1), [there(0, 0, "G"), there(1, 4, "D/F#")]);
        assert_eq!(names(&song, 2), [there(0, 0, "Em"), there(1, 4, "C")]);
        // A half step up, with a capo that keeps the easy shapes.
        song.details.steps = 1;
        assert_eq!(song.sung_key(), "Ab");
        assert_eq!(names(&song, 1)[1], there(1, 4, "Eb/G"));
        song.details.capo = 1;
        assert_eq!(names(&song, 1)[1], there(1, 4, "D/F#"));
        // What the words editor shows with chords reads back the same.
        let chart = song.to_chart();
        assert!(chart.contains("Two [D/F#]two\n\n[Em]Three\nFour[C]"));
        let before = song.clone();
        assert!(song.set_chart(&chart));
        assert_eq!(song, before);
        // Without them, they stay with their words.
        assert!(!song.to_text().contains("D/F#"));
        assert!(song.set_text(&song.to_text().replace("Two two", "Twenty two")));
        assert_eq!(song.parts[1].chords[1][0].at, 7);
        assert_eq!(song.parts[0].chords, before.parts[0].chords);
        // On a slide, too.
        let mut slide = song.slides()[2].clone();
        let words = main_text(&slide).unwrap();
        let words = slide.elements[words].text_box_mut().unwrap();
        words.set_text("And Three\nFour");
        song.set_slide(2, &slide);
        assert_eq!(song.parts[1].chords[2][0].at, 4);
        assert!(song.template.is_none());
        // Chords can be taken away, but a part called "C" stays one.
        song.parts[1].name = "C".into();
        assert!(song.set_chart("[Intro]\n\n[C]\nOne\n[D]"));
        assert_eq!(
            song.parts[1].chords,
            [[Chord {
                at: 3,
                name: "D".into()
            }]]
        );
        assert!(song.parts[0].chords.is_empty());
    }

    #[test]
    fn credits_get_their_own_slide_and_design() {
        let named = |name: &str, slot: &str| {
            let mut slide = Slide::text(1, "x");
            slide.elements[0].slot = Some(Slot::Placeholder(slot.into()));
            Template::from_slide(name, &slide)
        };
        let mut song = Song::new(vec![SongPart::new("Verse 1", "One\nTwo\nThree")]);
        song.template = Some(named("Lyrics", WORDS));
        song.details.author = "Ann".into();
        song.details.ccli = "12".into();
        song.details.credits = Credits::Own;
        let slides = song.slides();
        assert_eq!(slides.len(), 3);
        assert_eq!(song.credits_slide(), Some(2));
        assert_eq!(slides[2].template.as_deref(), Some("Lyrics"));
        // Its own design, whether that has a place for credits or for words.
        for slot in [CREDITS, WORDS] {
            song.credits_template = Some(named("Small", slot));
            let slides = song.slides();
            assert_eq!(slides[0].template.as_deref(), Some("Lyrics"));
            assert_eq!(slides[2].template.as_deref(), Some("Small"));
            let words = slides[2].elements[0].words();
            assert_eq!(words.as_deref(), Some("Ann\nCCLI Song #12"), "{slot}");
        }
        // Moving things there changes only that design.
        let mut slide = song.slides()[2].clone();
        slide.elements[0].bounds.x = 0.3;
        let lyrics = song.template.clone();
        song.set_slide(2, &slide);
        assert_eq!(song.template, lyrics);
        assert_eq!(song.slides()[2].elements[0].bounds.x, 0.3);
        // So does a background there, and it stays when moving on.
        let picture = |name: &str| Some(MediaRef::looping(name));
        song.background = picture("song.png");
        let mut slide = song.slides()[2].clone();
        assert_eq!(slide.background, song.background);
        slide.background = picture("credits.png");
        song.set_slide(2, &slide);
        assert_eq!(song.background, picture("song.png"));
        assert_eq!(song.slides()[2].background, picture("credits.png"));
        song.details.credits = Credits::Last;
        assert_eq!(song.slides()[0].background, picture("song.png"));
        assert_eq!(song.slides()[1].background, picture("credits.png"));
        let mut slide = song.slides()[1].clone();
        slide.background = picture("song.png");
        song.set_slide(1, &slide);
        assert_eq!(song.slides()[1].background, picture("song.png"));
        // A blend or color there takes the place of the song's background.
        let mut slide = song.slides()[1].clone();
        slide.fill = Some(crate::design::Fill::Color(crate::design::Color::BLACK));
        slide.background = None;
        song.set_slide(1, &slide);
        assert_eq!(song.slides()[1].background, None);
        song.credits_template = Some(named("Small", WORDS));
        assert_eq!(song.slides()[1].background, picture("song.png"));
        let mut slide = song.slides()[1].clone();
        slide.fill = Some(crate::design::Fill::Color(crate::design::Color::BLACK));
        song.set_slide(1, &slide);
        assert_eq!(song.slides()[1].background, None);
        // On the last lyrics, that slide has the design.
        song.details.credits = Credits::Last;
        let slides = song.slides();
        assert_eq!(slides.len(), 2);
        assert_eq!(slides[1].template.as_deref(), Some("Small"));
        // Without any credits there is no such slide.
        song.details = SongDetails::default();
        song.details.credits = Credits::Own;
        assert_eq!(song.slides().len(), 2);
    }

    #[test]
    fn a_designed_slide_changes_its_part_and_the_whole_look() {
        let mut song = Song::new(vec![
            SongPart::new("Verse 1", "One\nTwo\nThree\nFour"),
            SongPart::new("Chorus", "Sing"),
        ])
        .with_arrangement(vec![0, 1, 1]);
        song.details.author = "Someone".into();
        song.details.credits = Credits::Last;
        let mut slide = song.slides()[1].clone();
        let words = slide.elements[0].text_box_mut().unwrap();
        words.set_text("Three\nFour!");
        words.style.size = 0.1;
        slide.stage_notes = "Softly".into();
        song.set_slide(1, &slide);
        assert_eq!(song.parts[0].text, "One\nTwo\nThree\nFour!");
        let slides = song.slides();
        assert_eq!(slides.len(), 4);
        assert_eq!(slides[1].stage_notes, "Softly");
        assert!(
            slides
                .iter()
                .all(|s| s.elements[0].text_box().unwrap().style.size == 0.1)
        );
        // Moving the credits on the last slide keeps them there only.
        assert_eq!(slides[3].elements.len(), 2);
        let mut last = slides[3].clone();
        last.elements[1].bounds.y = 0.5;
        song.set_slide(3, &last);
        let slides = song.slides();
        assert_eq!(slides[3].elements[1].bounds.y, 0.5);
        assert_eq!(slides[3].elements[1].words().as_deref(), Some("Someone"));
        assert_eq!(slides[0].elements.len(), 1);
        // A look change on another slide keeps the credits' place.
        let mut first = slides[0].clone();
        first.elements[0].bounds.x = 0.1;
        song.set_slide(0, &first);
        assert_eq!(song.slides()[3].elements[1].bounds.y, 0.5);
        // No words takes the slide away.
        let mut first = song.slides()[0].clone();
        first.elements[0].text_box_mut().unwrap().set_text("");
        song.set_slide(0, &first);
        assert_eq!(song.parts[0].text, "Three\nFour!");
    }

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
