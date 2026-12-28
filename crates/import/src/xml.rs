//! Song files in XML: OpenLyrics (OpenLP's export), OpenSong, Quelea,
//! MediaShout, and ProPresenter 4 to 6.

use lucerna_core::Item;
use roxmltree::{Document, Node, ParsingOptions};

use crate::{propresenter, song::Builder, text};

/// The words of `node`'s child element `name`, whatever its namespace.
pub(crate) fn child_text(node: Node, name: &str) -> String {
    child(node, name)
        .map(|n| all_text(n).trim().to_string())
        .unwrap_or_default()
}

fn child<'a>(node: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    node.children()
        .find(|n| n.tag_name().name().eq_ignore_ascii_case(name))
}

fn all_text(node: Node) -> String {
    node.descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect()
}

pub(crate) fn read(name: &str, xml: &str) -> Result<Vec<Item>, String> {
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let document = Document::parse_with_options(xml, options)
        .map_err(|e| format!("the file is damaged: {e}"))?;
    let root = document.root_element();
    if propresenter::is_xml(root) {
        return Ok(propresenter::xml(name, root));
    }
    let kind = root.tag_name().name().to_lowercase();
    if kind == "song" {
        let item = if child(root, "properties").is_some() {
            openlyrics(name, root)
        } else if root.descendants().any(|n| n.has_tag_name("section")) {
            quelea(name, root)
        } else {
            opensong(name, root)
        };
        return Ok(item.into_iter().collect());
    }
    if kind.starts_with("mediashout") {
        return Ok(mediashout(name, root));
    }
    Err("Lucerna doesn't know this kind of file".into())
}

fn openlyrics(name: &str, root: Node) -> Option<Item> {
    let properties = child(root, "properties")?;
    let title = child(properties, "titles")
        .and_then(|t| child(t, "title"))
        .map(all_text)
        .unwrap_or_else(|| name.to_string());
    let mut song = Builder::new(title);
    song.details.author = list(properties, "authors", "author").join(", ");
    song.details.copyright = child_text(properties, "copyright");
    song.details.ccli = child_text(properties, "ccliNo");
    song.details.key = child_text(properties, "key");
    song.details.tempo = child_text(properties, "tempo");
    song.tags = list(properties, "themes", "theme");
    let lyrics = child(root, "lyrics")?;
    let mut done: Vec<String> = Vec::new();
    for verse in lyrics.children().filter(|n| n.tag_name().name() == "verse") {
        let label = verse.attribute("name").unwrap_or_default().to_string();
        // The same verse in another language: the first one is used.
        if done.contains(&label) && verse.attribute("lang").is_some() {
            continue;
        }
        done.push(label.clone());
        let slides: Vec<String> = verse
            .children()
            .filter(|n| n.tag_name().name() == "lines")
            .map(|lines| {
                let mut words = String::new();
                line_words(lines, &mut words);
                words
            })
            .collect();
        song.sing(&openlyrics_name(&label), &slides.join("\n\n"));
    }
    let order = child_text(properties, "verseOrder");
    let order: Vec<String> = order.split_whitespace().map(openlyrics_name).collect();
    song.order(order.iter().map(String::as_str));
    song.finish()
}

/// "v1a" is the first half of verse 1; the letter stays, spelled out.
fn openlyrics_name(label: &str) -> String {
    let split = label.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    if split.ends_with(|c: char| c.is_ascii_digit()) && split.len() < label.len() {
        let half = &label[split.len()..];
        return format!("{}{half}", crate::song::part_name(split));
    }
    crate::song::part_name(label)
}

fn list(node: Node, group: &str, name: &str) -> Vec<String> {
    node.children()
        .filter(|n| n.tag_name().name() == group)
        .flat_map(|g| g.children())
        .filter(|n| n.tag_name().name() == name)
        .map(|n| all_text(n).trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

fn line_words(node: Node, out: &mut String) {
    for inside in node.children() {
        match inside.tag_name().name() {
            _ if inside.is_text() => {
                // Line ends in the file are only layout.
                let text = inside.text().unwrap_or_default();
                for (index, line) in text.split('\n').enumerate() {
                    if index > 0 && !out.ends_with([' ', '\n']) {
                        out.push(' ');
                    }
                    out.push_str(if index > 0 { line.trim_start() } else { line });
                }
            }
            "br" => out.push('\n'),
            "chord" => {
                let chord = openlyrics_chord(inside);
                if lucerna_core::chords::is_chord(&chord) {
                    *out += &format!("[{chord}]");
                }
                line_words(inside, out);
            }
            "line" => {
                line_words(inside, out);
                out.push('\n');
            }
            "comment" => {}
            _ => line_words(inside, out),
        }
    }
}

/// A chord as OpenLyrics has it: its name, or since version 0.9 its root,
/// structure and bass.
fn openlyrics_chord(node: Node) -> String {
    let part = |name| node.attribute(name).unwrap_or_default();
    if !part("name").is_empty() {
        return part("name").trim().to_string();
    }
    let structure = part("structure").replace("min", "m");
    let mut chord = format!("{}{structure}", part("root"));
    if !part("bass").is_empty() {
        chord += &format!("/{}", part("bass"));
    }
    chord
}

fn opensong(name: &str, root: Node) -> Option<Item> {
    let title = child_text(root, "title");
    let mut song = Builder::new(if title.is_empty() { name } else { &title });
    song.details.author = child_text(root, "author");
    song.details.copyright = child_text(root, "copyright");
    song.details.ccli = child_text(root, "ccli");
    song.details.key = child_text(root, "key");
    song.details.tempo = child_text(root, "tempo");
    song.tags = child_text(root, "theme")
        .split(';')
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    let mut parts: Vec<(String, String)> = Vec::new();
    // Under one "[V]", lines may start with a verse number: "1Amazing".
    let mut heading = String::new();
    // The line of chords above the words, for each verse under it.
    let mut chords = "";
    for line in child_text_raw(root, "lyrics").lines() {
        if let Some(label) = line.trim().strip_prefix('[') {
            heading = label.split(']').next().unwrap_or_default().to_string();
            chords = "";
            parts.push((heading.clone(), String::new()));
            continue;
        }
        let first = line.chars().next();
        let (at, words) = match first {
            Some('.') => {
                chords = &line[1..];
                continue;
            }
            // Comments.
            Some(';') => continue,
            Some(digit @ '1'..='9') => {
                let label = format!("{}{digit}", heading.trim_end());
                let at = match parts.iter().position(|(n, _)| *n == label) {
                    Some(at) => at,
                    None => {
                        parts.push((label, String::new()));
                        parts.len() - 1
                    }
                };
                (at, &line[1..])
            }
            _ => {
                if parts.is_empty() {
                    parts.push((String::new(), String::new()));
                }
                (parts.len() - 1, line.strip_prefix(' ').unwrap_or(line))
            }
        };
        let words = if chords.is_empty() || words.trim().is_empty() {
            words.to_string()
        } else {
            lucerna_core::chords::inline(&format!("{chords}\n{words}"))
        };
        if first.is_none_or(|c| !c.is_ascii_digit()) {
            chords = "";
        }
        let words = words
            .replace("||", "\n\n")
            .replace('|', "\n")
            .replace('_', "");
        let words: Vec<String> = words
            .split('\n')
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        if words.iter().all(String::is_empty) && !line.contains("||") {
            // Blank lines between parts are only layout, but inside a part
            // people leave them for a new slide.
            parts[at].1.push('\n');
            continue;
        }
        parts[at].1.push_str(&words.join("\n"));
        parts[at].1.push('\n');
    }
    for (label, words) in &parts {
        if !words.trim().is_empty() {
            song.sing(label, words);
        }
    }
    let order = child_text(root, "presentation");
    song.order(order.split_whitespace());
    song.finish()
}

fn child_text_raw(node: Node, name: &str) -> String {
    child(node, name).map(all_text).unwrap_or_default()
}

fn quelea(name: &str, root: Node) -> Option<Item> {
    let title = child_text(root, "title");
    let mut song = Builder::new(if title.is_empty() { name } else { &title });
    song.details.author = child_text(root, "author");
    song.details.ccli = child_text(root, "ccli");
    song.details.key = child_text(root, "key");
    song.details.tempo = child_text(root, "tempo");
    let line: Vec<String> = ["copyright", "year", "publisher"]
        .iter()
        .map(|key| child_text(root, key))
        .filter(|t| !t.is_empty())
        .collect();
    song.details.copyright = line.join(" ");
    for section in root
        .descendants()
        .filter(|n| n.tag_name().name() == "section")
    {
        let words = child_text_raw(section, "lyrics");
        song.sing(section.attribute("title").unwrap_or_default(), &words);
    }
    let order = child_text(root, "sequence");
    song.order(order.split_whitespace());
    song.finish()
}

fn mediashout(name: &str, root: Node) -> Vec<Item> {
    root.descendants()
        .filter(|n| child(*n, "Content").is_some() && child(*n, "SongTitle").is_some())
        .filter_map(|cue| {
            let title = [child_text(cue, "SongTitle"), child_text(cue, "Title")]
                .into_iter()
                .find(|t| !t.is_empty())
                .unwrap_or_else(|| name.to_string());
            let mut song = Builder::new(title);
            song.details.author = child_text(cue, "Author");
            song.details.copyright = child_text(cue, "Copyright");
            song.details.ccli = child_text(cue, "CCLI");
            for element in child(cue, "Content")?.children().filter(Node::is_element) {
                let words = crate::rtf::to_text(&child_text_raw(element, "Text"));
                let (label, words) = text::label_above(&words);
                if !words.trim().is_empty() {
                    song.sing(&label, &words);
                }
            }
            song.finish()
        })
        .collect()
}
