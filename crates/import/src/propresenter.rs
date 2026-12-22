//! ProPresenter: XML files in versions 4 to 6, a binary format in 7.

use base64::Engine;
use lucerna_core::Item;
use roxmltree::Node;

use crate::{
    rtf,
    song::{self, Builder, part_name},
    text, wire,
    xml::child_text,
};

/// Words ProPresenter puts in boxes nobody typed in.
const UNTOUCHED: &str = "Double-click to edit";

struct Group {
    id: String,
    name: String,
    /// Words and notes of each slide.
    slides: Vec<(String, String)>,
}

fn build(
    mut song: Builder,
    groups: Vec<Group>,
    arrangements: Vec<(String, String, Vec<String>)>,
    selected: &str,
) -> Vec<Item> {
    let named = groups.iter().any(|g| !part_name(&g.name).is_empty());
    let is_song = named || !song.details.ccli.is_empty() || !song.details.author.is_empty();
    if !is_song {
        let slides: Vec<_> = groups.into_iter().flat_map(|g| g.slides).collect();
        return song::slides(&song.title, &slides).into_iter().collect();
    }
    let mut places = Vec::new();
    let mut order = Vec::new();
    for group in &groups {
        let words: Vec<String> = group
            .slides
            .iter()
            .map(|(words, _)| song::tidy(words).replace("\n\n", "\n"))
            .filter(|w| !w.is_empty())
            .collect();
        let at = song.part(&group.name, &words.join("\n\n"));
        places.push((group.id.clone(), at));
        order.push(at);
    }
    song.order_places(order);
    for (id, name, ids) in arrangements {
        let order: Vec<usize> = ids
            .iter()
            .filter_map(|id| places.iter().find(|(g, _)| g == id).map(|(_, at)| *at))
            .collect();
        if !selected.is_empty() && id == selected {
            song.order_places(order.clone());
        }
        song.keep(&name, order);
    }
    song.finish().into_iter().collect()
}

/// Versions 4 to 6.
pub(crate) fn xml(name: &str, root: Node) -> Vec<Item> {
    let get = |key: &str| root.attribute(key).unwrap_or_default().to_string();
    let mut song = Builder::new(match get("CCLISongTitle") {
        title if title.trim().is_empty() => name.to_string(),
        title => title,
    });
    song.details.author = match get("CCLIAuthor") {
        author if author.is_empty() => get("author"),
        author => author,
    };
    song.details.ccli = match get("CCLISongNumber") {
        number if number.is_empty() => get("CCLILicenseNumber"),
        number => number,
    };
    let publisher = match get("CCLIPublisher") {
        publisher if publisher.is_empty() => get("CCLICopyrightInfo"),
        publisher => publisher,
    };
    song.details.copyright = copyright(&get("CCLICopyrightYear"), &publisher);
    if let Some(tag) = Some(get("category")).filter(|c| !c.is_empty() && c != "Presentation") {
        song.tags.push(tag);
    }
    let named = |node: &Node, name: &str| node.has_tag_name(name);
    let slides_in = |node: Node| -> Vec<(String, String)> {
        node.descendants()
            .filter(|n| named(n, "RVDisplaySlide"))
            .filter(|n| {
                n.attribute("enabled") != Some("false") && n.attribute("enabled") != Some("0")
            })
            .map(|slide| {
                let words: Vec<String> = slide
                    .descendants()
                    .filter(|n| named(n, "RVTextElement"))
                    .map(words_of)
                    .filter(|w| !w.trim().is_empty())
                    .collect();
                let notes = slide.attribute("notes").unwrap_or_default().to_string();
                (words.join("\n"), notes)
            })
            .collect()
    };
    let mut groups: Vec<Group> = root
        .descendants()
        .filter(|n| named(n, "RVSlideGrouping"))
        .map(|group| Group {
            id: group.attribute("uuid").unwrap_or_default().to_string(),
            name: group.attribute("name").unwrap_or_default().to_string(),
            slides: slides_in(group),
        })
        .collect();
    if groups.is_empty() {
        // Version 4 has no groups; a slide's label says what it is.
        groups = root
            .descendants()
            .filter(|n| named(n, "RVDisplaySlide"))
            .map(|slide| Group {
                id: String::new(),
                name: slide.attribute("label").unwrap_or_default().to_string(),
                slides: slides_in(slide),
            })
            .collect();
    }
    let arrangements = root
        .descendants()
        .filter(|n| named(n, "RVSongArrangement"))
        .map(|a| {
            let ids = a
                .descendants()
                .filter(|n| named(n, "NSString"))
                .filter_map(|n| n.text())
                .map(|t| t.trim().to_string())
                .collect();
            (
                a.attribute("uuid").unwrap_or_default().to_string(),
                a.attribute("name").unwrap_or_default().to_string(),
                ids,
            )
        })
        .collect();
    let selected = get("selectedArrangementID");
    build(song, groups, arrangements, &selected)
}

fn copyright(year: &str, publisher: &str) -> String {
    let year = if year == "0" { "" } else { year.trim() };
    match (year, publisher.trim()) {
        ("", "") => String::new(),
        ("", p) => p.to_string(),
        (y, "") => format!("\u{00a9} {y}"),
        (y, p) => format!("\u{00a9} {y} {p}"),
    }
}

fn words_of(element: Node) -> String {
    let decode = |data: &str| {
        let clean: String = data.chars().filter(|c| !c.is_whitespace()).collect();
        base64::engine::general_purpose::STANDARD
            .decode(clean)
            .map(|bytes| text::decode(&bytes))
            .unwrap_or_default()
    };
    let stored = |kind: &str| {
        element
            .children()
            .find(|n| n.has_tag_name("NSString") && n.attribute("rvXMLIvarName") == Some(kind))
            .and_then(|n| n.text())
    };
    let words = if let Some(rtf) = stored("RTFData").or(element.attribute("RTFData")) {
        rtf::to_text(&decode(rtf))
    } else {
        stored("PlainText").map(decode).unwrap_or_default()
    };
    if words.trim() == UNTOUCHED {
        String::new()
    } else {
        words
    }
}

/// Version 7 and later. The field numbers come from the community's
/// description of the format.
pub(crate) fn seven(name: &str, file: &[u8]) -> Result<Vec<Item>, String> {
    // Every file starts with the program's own details in field 1.
    if file.first() != Some(&0x0a) {
        return Err("not a ProPresenter 7 file".into());
    }
    let ccli = wire::at(file, &[14]);
    let stored = wire::text(file, &[3]);
    let title = [wire::text(ccli, &[3]), stored]
        .into_iter()
        .find(|t| !t.trim().is_empty() && t != "Untitled")
        .unwrap_or_else(|| name.to_string());
    let mut song = Builder::new(title);
    song.details.author = match wire::text(ccli, &[1]) {
        author if author.is_empty() => wire::text(ccli, &[2]),
        author => author,
    };
    song.details.copyright = copyright(&wire::number(ccli, 5).to_string(), &wire::text(ccli, &[4]));
    song.details.ccli = match wire::number(ccli, 6) {
        0 => String::new(),
        number => number.to_string(),
    };
    song.details.key = wire::text(file, &[22]);
    if let Some(tag) = Some(wire::text(file, &[6])).filter(|c| !c.is_empty() && c != "Presentation")
    {
        song.tags.push(tag);
    }
    let cues: Vec<(String, Vec<(String, String)>)> = wire::all(file, 13)
        .map(|cue| {
            let slides = wire::all(cue, 10)
                .map(|action| wire::at(action, &[23, 2]))
                .filter(|slide| !slide.is_empty())
                .map(|slide| {
                    let words: Vec<String> = wire::all(wire::at(slide, &[1]), 1)
                        .map(|element| wire::at(element, &[1]))
                        .filter(|graphic| wire::number(graphic, 16) == 0)
                        .map(|graphic| rtf::to_text(&text::decode(wire::at(graphic, &[13, 5]))))
                        .filter(|w| !w.trim().is_empty() && w.trim() != UNTOUCHED)
                        .collect();
                    let notes = rtf::to_text(&text::decode(wire::at(slide, &[2, 1])));
                    (words.join("\n"), notes)
                })
                .collect();
            (wire::text(cue, &[1, 1]), slides)
        })
        .collect();
    let mut groups: Vec<Group> = wire::all(file, 12)
        .map(|group| Group {
            id: wire::text(group, &[1, 1, 1]),
            name: wire::text(group, &[1, 2]),
            slides: wire::all(group, 2)
                .map(|id| wire::text(id, &[1]))
                .filter_map(|id| cues.iter().find(|(cue, _)| *cue == id))
                .flat_map(|(_, slides)| slides.clone())
                .collect(),
        })
        .collect();
    if groups.is_empty() {
        groups = vec![Group {
            id: String::new(),
            name: String::new(),
            slides: cues.into_iter().flat_map(|(_, s)| s).collect(),
        }];
    }
    let arrangements = wire::all(file, 11)
        .map(|a| {
            (
                wire::text(a, &[1, 1]),
                wire::text(a, &[2]),
                wire::all(a, 3).map(|id| wire::text(id, &[1])).collect(),
            )
        })
        .collect();
    let selected = wire::text(file, &[10, 1]);
    Ok(build(song, groups, arrangements, &selected))
}

/// Whether an XML file is ProPresenter's.
pub(crate) fn is_xml(root: Node) -> bool {
    root.has_tag_name("RVPresentationDocument") && child_text(root, "song").is_empty()
}
