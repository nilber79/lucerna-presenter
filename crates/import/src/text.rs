//! Song files that are plain text: ChordPro, SongBeamer, CSV and simple
//! text files.

use lucerna_core::{Item, Song, chords::is_chord, parts_from_text};

use crate::song::{self, Builder};

/// Reads text in whichever encoding it is in. Old Windows programs write
/// their own code page, new ones UTF-8.
pub(crate) fn decode(bytes: &[u8]) -> String {
    if let Some((encoding, length)) = encoding_rs::Encoding::for_bom(bytes) {
        return encoding
            .decode_without_bom_handling(&bytes[length..])
            .0
            .into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    }
}

/// The part name a line gives, if it is one: "Verse 1", "[Chorus]",
/// "Strophe 2:".
fn label(line: &str) -> Option<String> {
    let line = line.trim();
    let bracketed = line
        .strip_prefix('[')
        .and_then(|l| l.strip_suffix(']'))
        .filter(|l| !l.contains([']', '[']));
    if let Some(inside) = bracketed
        && !is_chord(inside)
    {
        return Some(song::part_name(inside));
    }
    // Other languages SongBeamer and others write.
    const OTHERS: [&str; 10] = [
        "strophe",
        "vers",
        "refrain",
        "zwischenspiel",
        "teil",
        "misc",
        "couplet",
        "coro",
        "estrofa",
        "puente",
    ];
    let plain = line.trim_end_matches(':').trim();
    let mut words = plain.split_whitespace();
    let first = words.next()?.to_lowercase();
    let rest: Vec<&str> = words.collect();
    let short = rest.len() <= 1 && rest.iter().all(|w| w.len() <= 3);
    if OTHERS.contains(&first.as_str()) && short {
        return Some(song::part_name(plain));
    }
    // The editor's own labels.
    let parts = parts_from_text(&format!("{plain}\n\u{1}"));
    match parts.as_slice() {
        [part] if part.text == "\u{1}" && short => Some(part.name.clone()),
        _ => None,
    }
}

/// Splits a name from the words under it.
pub(crate) fn label_above(words: &str) -> (String, String) {
    let words = song::tidy(words);
    if let Some((first, rest)) = words.split_once('\n')
        && let Some(name) = label(first)
    {
        return (name, rest.to_string());
    }
    (String::new(), words)
}

/// A line without what is in brackets among its words, but with the chords.
pub(crate) fn only_chords(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, after)) = rest.split_once('[') {
        let Some((inside, after)) = after.split_once(']') else {
            break;
        };
        out.push_str(before);
        if inside.split_whitespace().all(is_chord) && !inside.trim().is_empty() {
            out += &format!("[{inside}]");
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Fills in a detail from "Author: Someone" lines. Returns whether the
/// line was one.
fn detail(song: &mut Builder, line: &str) -> bool {
    let Some((key, value)) = line.split_once(':') else {
        return false;
    };
    let value = value.trim().to_string();
    match key.trim().to_lowercase().as_str() {
        "title" => song.title = value,
        "author" | "authors" | "artist" | "words" | "written by" => song.details.author = value,
        "copyright" => song.details.copyright = value,
        "ccli" | "ccli song" | "ccli number" | "ccli song number" => song.details.ccli = value,
        "key" => song.details.key = value,
        "tempo" | "bpm" => song.details.tempo = value,
        "tags" => song.tags = tags(&value),
        _ => return false,
    }
    true
}

fn tags(value: &str) -> Vec<String> {
    value
        .split([',', ';'])
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// A text file: an optional title and details above the words.
pub(crate) fn plain(name: &str, text: &str) -> Vec<Item> {
    let mut song = Builder::new(name);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut words: Vec<&str> = Vec::new();
    for line in text.lines() {
        let heading = words.iter().filter(|w| !w.trim().is_empty()).count() <= 1;
        if !(heading && detail(&mut song, line)) {
            words.push(line);
        }
    }
    // CCLI's own text ends with the writers, "CCLI Song # 123" and the
    // copyright line, set apart from the words.
    if let Some(at) = words
        .iter()
        .position(|l| l.trim().to_lowercase().starts_with("ccli song"))
    {
        let number: String = words[at].chars().filter(char::is_ascii_digit).collect();
        song.details.ccli = number;
        if let Some(line) = words[at..]
            .iter()
            .find(|l| l.trim().starts_with(['\u{00a9}']) || l.trim().starts_with("(c)"))
        {
            song.details.copyright = line.trim().to_string();
        }
        words.truncate(at);
        while words.last().is_some_and(|l| l.trim().is_empty()) {
            words.pop();
        }
        if let Some(blank) = words.iter().rposition(|l| l.trim().is_empty())
            && words.len() - blank == 2
        {
            song.details.author = words[blank + 1].trim().replace(" | ", ", ");
            words.truncate(blank);
        }
    }
    let text = words.join("\n");
    let Some(parsed) = Song::from_text(&text) else {
        return Vec::new();
    };
    if let Some(title) = parsed.title
        && song.title == name
    {
        song.title = title;
    }
    let read = parsed.song;
    let places: Vec<usize> = read
        .parts
        .iter()
        .map(|p| song.part(&p.name, &p.chart()))
        .collect();
    song.order_places(read.arrangement.iter().map(|&i| places[i]).collect());
    song.finish().into_iter().collect()
}

/// ChordPro: words with `{directives}` and `[chords]`.
pub(crate) fn chordpro(name: &str, text: &str) -> Vec<Item> {
    let mut out = Vec::new();
    let mut song = Builder::new(name);
    let mut label_now = String::new();
    let mut lines: Vec<String> = Vec::new();
    // Inside {start_of_…}, a blank line is a new slide; outside, a new part.
    let mut inside = false;
    let mut skipping = false;
    fn flush(song: &mut Builder, label: &mut String, lines: &mut Vec<String>) {
        if lines.iter().any(|l| !l.is_empty()) {
            song.sing(label, &lines.join("\n"));
            label.clear();
        }
        lines.clear();
    }
    for whole in text.lines() {
        let line = whole.trim();
        if line.starts_with('#') {
            continue;
        }
        let directive = line.strip_prefix('{').and_then(|l| l.strip_suffix('}'));
        if let Some(directive) = directive {
            let (key, value) = directive.split_once(':').unwrap_or((directive, ""));
            let (key, value) = (key.trim().to_lowercase(), value.trim());
            let value = value
                .strip_prefix("label=")
                .unwrap_or(value)
                .trim_matches('"');
            let start = |usual: &str| {
                if value.is_empty() {
                    usual.to_string()
                } else {
                    value.to_string()
                }
            };
            match key.as_str() {
                "title" | "t" => song.title = value.to_string(),
                "artist" | "composer" | "lyricist" | "author" => {
                    if song.details.author.is_empty() {
                        song.details.author = value.to_string();
                    } else if !song.details.author.contains(value) {
                        song.details.author += &format!(", {value}");
                    }
                }
                "copyright" => song.details.copyright = value.to_string(),
                "ccli" | "ccli_license" => song.details.ccli = value.to_string(),
                "key" => song.details.key = value.to_string(),
                "meta" => {
                    let (what, value) = value.split_once(' ').unwrap_or((value, ""));
                    detail(&mut song, &format!("{what}:{value}"));
                }
                "new_song" | "ns" => {
                    flush(&mut song, &mut label_now, &mut lines);
                    out.extend(std::mem::replace(&mut song, Builder::new(name)).finish());
                }
                "chorus" => {
                    flush(&mut song, &mut label_now, &mut lines);
                    song.again(if value.is_empty() { "Chorus" } else { value });
                }
                "start_of_tab" | "sot" | "start_of_grid" | "sog" => skipping = true,
                "end_of_tab" | "eot" | "end_of_grid" | "eog" => skipping = false,
                "comment" | "c" | "ci" | "comment_italic" | "cb" | "comment_box" => {
                    if let Some(name) = label(value) {
                        flush(&mut song, &mut label_now, &mut lines);
                        label_now = name;
                    }
                }
                _ => {
                    let usual = match key.as_str() {
                        "sov" => Some("Verse".to_string()),
                        "soc" => Some("Chorus".to_string()),
                        "sob" => Some("Bridge".to_string()),
                        key => key
                            .strip_prefix("start_of_")
                            .map(|part| part.replace('_', " ")),
                    };
                    if let Some(usual) = usual {
                        flush(&mut song, &mut label_now, &mut lines);
                        label_now = start(&usual);
                        inside = true;
                    } else if key.starts_with("end_of_")
                        || matches!(key.as_str(), "eov" | "eoc" | "eob")
                    {
                        flush(&mut song, &mut label_now, &mut lines);
                        label_now.clear();
                        inside = false;
                    }
                }
            }
            continue;
        }
        if skipping {
            continue;
        }
        if !inside && let Some(name) = label(line) {
            flush(&mut song, &mut label_now, &mut lines);
            label_now = name;
            continue;
        }
        if line.is_empty() && !inside {
            flush(&mut song, &mut label_now, &mut lines);
            continue;
        }
        // The columns of a line of chords count from where the lines start.
        let words = only_chords(whole.trim_end());
        if words.trim().is_empty() && !line.is_empty() {
            continue;
        }
        lines.push(words);
    }
    flush(&mut song, &mut label_now, &mut lines);
    out.extend(song.finish());
    out
}

/// SongBeamer: `#Key=value` lines, then pages split by `---`.
pub(crate) fn songbeamer(name: &str, text: &str) -> Vec<Item> {
    let mut song = Builder::new(name);
    let mut order = String::new();
    let mut languages = 1usize;
    let mut pages: Vec<Vec<&str>> = vec![Vec::new()];
    for line in text.lines() {
        if let Some((key, value)) = line.strip_prefix('#').and_then(|l| l.split_once('='))
            && pages.len() == 1
            && pages[0].is_empty()
        {
            let value = value.trim();
            match key.to_lowercase().as_str() {
                "title" => song.title = value.to_string(),
                "author" => song.details.author = value.to_string(),
                "melody" if song.details.author.is_empty() => {
                    song.details.author = value.to_string();
                }
                "(c)" => song.details.copyright = value.to_string(),
                "ccli" => song.details.ccli = value.to_string(),
                "key" => song.details.key = value.to_string(),
                "categories" => song.tags = tags(value),
                "verseorder" => order = value.to_string(),
                "langcount" => languages = value.parse().unwrap_or(1).clamp(1, 4),
                _ => {}
            }
            continue;
        }
        match line.trim() {
            "---" | "--" | "--A" => pages.push(Vec::new()),
            _ => {
                if let Some(page) = pages.last_mut() {
                    page.push(line);
                }
            }
        }
    }
    // Pages under one name are slides of one part.
    let mut parts: Vec<(String, Vec<String>)> = Vec::new();
    for page in pages {
        let mut page = page.as_slice();
        while page.first().is_some_and(|l| l.trim().is_empty()) {
            page = &page[1..];
        }
        let Some(first) = page.first() else { continue };
        let named = first
            .strip_prefix("$$M=")
            .map(str::to_string)
            .or_else(|| label(first));
        let lines = if named.is_some() { &page[1..] } else { page };
        // With several languages the lines take turns; the first is used.
        let words: Vec<&str> = lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .enumerate()
            .filter_map(|(i, l)| match l.strip_prefix("##") {
                Some(rest) => rest.strip_prefix('1'),
                None => (i % languages == 0).then_some(*l),
            })
            .collect();
        let words = words.join("\n");
        match (named, parts.last_mut()) {
            (Some(name), _) => parts.push((name, vec![words])),
            (None, Some((_, slides))) => slides.push(words),
            (None, None) => parts.push((String::new(), vec![words])),
        }
    }
    // No names at all: each page is a verse of its own.
    if parts.len() == 1 && parts[0].0.is_empty() {
        for words in &parts[0].1 {
            song.sing("", words);
        }
    } else {
        for (name, slides) in &parts {
            song.sing(name, &slides.join("\n\n"));
        }
    }
    song.order(order.split(','));
    song.finish().into_iter().collect()
}

/// A spreadsheet saved as CSV: one song per row, under a row of headings.
pub(crate) fn csv(text: &str) -> Result<Vec<Item>, String> {
    let rows = csv_rows(text);
    let Some((head, rows)) = rows.split_first() else {
        return Ok(Vec::new());
    };
    let heads: Vec<String> = head.iter().map(|h| h.trim().to_lowercase()).collect();
    let is_words = |h: &str| matches!(h, "words" | "lyrics" | "text");
    let has_title = heads.iter().any(|h| matches!(h.as_str(), "title" | "name"));
    let has_words = heads.iter().any(|h| is_words(h) || label(h).is_some());
    if !(has_title && has_words) {
        return Err(
            "the first row must name the columns: Title, Words, and if you like Author, \
                    Copyright, CCLI, Key, Tags"
                .into(),
        );
    }
    let mut out = Vec::new();
    for row in rows {
        let mut song = Builder::new("");
        for (head, value) in heads.iter().zip(row) {
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            if is_words(head) {
                for part in parts_from_text(value) {
                    song.sing(&part.name, &part.text);
                }
            } else if head == "name" {
                song.title = value.to_string();
            } else if !detail(&mut song, &format!("{head}:{value}"))
                && let Some(name) = label(head)
            {
                song.sing(&name, value);
            }
        }
        out.extend(song.finish());
    }
    Ok(out)
}

fn csv_rows(text: &str) -> Vec<Vec<String>> {
    // Excel uses semicolons where the comma is the decimal sign.
    let first = text.lines().next().unwrap_or_default();
    let count = |c| first.matches(c).count();
    let between = [';', '\t']
        .into_iter()
        .find(|&c| count(c) > count(','))
        .unwrap_or(',');
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            c if quoted => cell.push(c),
            c if c == between => row.push(std::mem::take(&mut cell)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|r: &Vec<String>| r.iter().any(|c| !c.trim().is_empty()));
    rows
}
