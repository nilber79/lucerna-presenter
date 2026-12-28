//! What Planning Center Services answers (JSON:API), and plans as rows of a
//! run of show.

use lucerna_core::{Item, ItemKind, Planned};
use serde_json::Value;

use crate::{song, text};

/// A kind of service, such as "Sunday morning".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceType {
    /// Its id there.
    pub id: String,
    /// Its name.
    pub name: String,
    /// The folder it is in, such as a campus; empty without one.
    pub folder: String,
}

/// A plan in the list of a service type.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// Its id there.
    pub id: String,
    /// Its title; many have none.
    pub title: String,
    /// The series it is part of; empty without one.
    pub series: String,
    /// Its days as Planning Center writes them: "27 December 2026".
    pub dates: String,
    /// Its first day, as "2026-12-27", if it has one.
    pub day: Option<String>,
}

/// An entry of a plan.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entry {
    /// Its id there.
    pub id: String,
    /// Its name; the song's title for a song.
    pub name: String,
    /// What it is.
    pub kind: Kind,
}

/// What an entry of a plan is.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Kind {
    /// A heading over what follows.
    Heading,
    /// A song.
    Song(Box<PlanSong>),
    /// A video or picture; its file is asked for separately.
    Media,
    /// Anything else: a welcome, a sermon.
    #[default]
    Other,
}

/// A song in a plan.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanSong {
    /// Its id there.
    pub id: String,
    /// The CCLI song number; empty without one.
    pub ccli: String,
    /// The names of its parts in the order they are sung in this plan.
    pub order: Vec<String>,
    /// The song with its words, if Planning Center has them.
    pub item: Option<Item>,
}

/// A file that belongs to an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    /// Its address in Planning Center, where the file can be asked for.
    pub address: String,
    /// The file's name.
    pub file_name: String,
}

fn list(answer: &Value) -> impl Iterator<Item = &Value> {
    answer["data"].as_array().into_iter().flatten()
}

/// An attribute as text; numbers too, and empty if it is missing.
fn attribute(of: &Value, name: &str) -> String {
    match &of["attributes"][name] {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

fn id(of: &Value) -> String {
    match &of["id"] {
        Value::String(id) => id.clone(),
        Value::Number(id) => id.to_string(),
        _ => String::new(),
    }
}

fn related(of: &Value, name: &str) -> String {
    id(&of["relationships"][name]["data"])
}

/// Where the next page starts, if there is one.
pub fn next_page(answer: &str) -> Option<u64> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    answer["meta"]["next"]["offset"].as_u64()
}

/// The service types in `answer`, with the names of their folders from
/// `folders`.
pub fn service_types(answer: &str, folders: &str) -> Option<Vec<ServiceType>> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    let folders: Value = serde_json::from_str(folders).unwrap_or_default();
    answer["data"].as_array()?;
    let gone = |t: &Value| {
        ["archived_at", "deleted_at"]
            .iter()
            .any(|a| !attribute(t, a).is_empty())
    };
    let folder = |t: &Value| {
        let parent = related(t, "parent");
        let found = list(&folders).find(|f| !parent.is_empty() && id(f) == parent);
        found.map(|f| attribute(f, "name")).unwrap_or_default()
    };
    Some(
        list(&answer)
            .filter(|t| !gone(t))
            .map(|t| ServiceType {
                id: id(t),
                name: attribute(t, "name"),
                folder: folder(t),
            })
            .collect(),
    )
}

/// The plans in `answer`.
pub fn plans(answer: &str) -> Option<Vec<Plan>> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    answer["data"].as_array()?;
    Some(list(&answer).map(plan).collect())
}

/// The plan in `answer`, asked for by its id.
pub fn one_plan(answer: &str) -> Option<Plan> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    answer["data"].is_object().then(|| plan(&answer["data"]))
}

fn plan(of: &Value) -> Plan {
    let day = attribute(of, "sort_date");
    let dates = attribute(of, "dates");
    Plan {
        id: id(of),
        title: attribute(of, "title"),
        series: attribute(of, "series_title"),
        // Without a day, the date to sort by is just now.
        day: day
            .get(..10)
            .filter(|_| dates.contains(|c: char| c.is_ascii_digit()))
            .map(str::to_string),
        dates,
    }
}

/// The names in a list of parts.
fn names(of: &Value, name: &str) -> Vec<String> {
    let all = of["attributes"][name].as_array().into_iter().flatten();
    all.filter_map(|n| n.as_str())
        .map(song::part_name)
        .filter(|n| !n.is_empty())
        .collect()
}

/// The entries in `answer`, one page of a plan's items asked for with their
/// songs, arrangements and keys.
pub fn entries(answer: &str) -> Option<Vec<Entry>> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    answer["data"].as_array()?;
    let nothing = Value::Null;
    let found = |kind: &str, wanted: &str| {
        let all = answer["included"].as_array().into_iter().flatten();
        all.filter(|i| i["type"] == kind)
            .find(|i| !wanted.is_empty() && id(i) == wanted)
            .unwrap_or(&nothing)
    };
    let mut rows: Vec<(u64, Entry)> = list(&answer)
        .map(|i| {
            let song_id = related(i, "song");
            let kind = match attribute(i, "item_type").as_str() {
                "header" => Kind::Heading,
                "media" => Kind::Media,
                "song" => Kind::Song(Box::new(plan_song(
                    i,
                    found("Song", &song_id),
                    found("Arrangement", &related(i, "arrangement")),
                ))),
                _ => Kind::Other,
            };
            let entry = Entry {
                id: id(i),
                name: attribute(i, "title"),
                kind,
            };
            (i["attributes"]["sequence"].as_u64().unwrap_or(0), entry)
        })
        .collect();
    rows.sort_by_key(|(sequence, _)| *sequence);
    Some(rows.into_iter().map(|(_, entry)| entry).collect())
}

fn plan_song(item: &Value, song: &Value, arrangement: &Value) -> PlanSong {
    let mut order = names(item, "custom_arrangement_sequence");
    if order.is_empty() {
        order = names(arrangement, "sequence");
    }
    let title = match attribute(song, "title") {
        title if title.is_empty() => attribute(item, "title"),
        title => title,
    };
    let ccli = attribute(song, "ccli_number");
    let ccli = if ccli == "0" { String::new() } else { ccli };
    let words = ["chord_chart", "lyrics"].iter().find_map(|from| {
        let chart = tidy_chart(&attribute(arrangement, from));
        text::chordpro(&title, &chart).into_iter().next()
    });
    let item = words.map(|mut words| {
        words.name = title;
        if let Some(own) = words.song.as_mut() {
            let details = &mut own.details;
            details.author = attribute(song, "author");
            details.copyright = attribute(song, "copyright");
            details.ccli = ccli.clone();
            details.key = attribute(item, "key_name");
            details.tempo = attribute(arrangement, "bpm")
                .trim_end_matches(".0")
                .to_string();
        }
        sing(&mut words, &order);
        words
    });
    PlanSong {
        id: id(song),
        ccli,
        order,
        item,
    }
}

/// A chord chart without what is only for its printed page.
fn tidy_chart(chart: &str) -> String {
    let chart = chart.replace("\r\n", "\n").replace('\r', "\n");
    let page = |line: &str| {
        let line = line.trim();
        [
            "COLUMN_BREAK",
            "PAGE_BREAK",
            "TRANSPOSE KEY",
            "REDEFINE KEY",
        ]
        .iter()
        .any(|p| line.starts_with(p))
    };
    let mut out = String::with_capacity(chart.len());
    for line in chart.lines().filter(|l| !page(l)) {
        // Bold and italic words are written as in HTML.
        let mut line = line.to_string();
        for tag in ["<b>", "</b>", "<i>", "</i>", "<u>", "</u>"] {
            line = line.replace(tag, "");
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Puts the parts of the song in `item` in the order of these names. A name
/// that is no part, such as an instrumental, has no words to show and is
/// passed over. If none is a part, the order stays.
pub fn sing(item: &mut Item, order: &[String]) {
    let Some(own) = item.song.as_mut() else {
        return;
    };
    let find = |name: &String| {
        let named = |wanted: &str| own.parts.iter().position(|p| p.name == wanted);
        // "Chorus" may be "Chorus 1" here, and the other way around.
        named(name)
            .or_else(|| named(&format!("{name} 1")))
            .or_else(|| name.strip_suffix(" 1").and_then(named))
    };
    let order: Vec<usize> = order.iter().filter_map(find).collect();
    if order.is_empty() || own.arrangement == order {
        return;
    }
    own.arrangement = order;
    item.rebuild();
}

/// The files in `answer` that can be shown: videos and pictures.
pub fn attachments(answer: &str) -> Vec<Attachment> {
    const SHOWN: [&str; 14] = [
        "mp4", "mov", "m4v", "mkv", "avi", "wmv", "webm", "mpg", "mpeg", "jpg", "jpeg", "png",
        "gif", "webp",
    ];
    let answer: Value = serde_json::from_str(answer).unwrap_or_default();
    list(&answer)
        .map(|a| Attachment {
            address: a["links"]["self"].as_str().unwrap_or_default().to_string(),
            file_name: attribute(a, "filename"),
        })
        .filter(|a| {
            let kind = a.file_name.rsplit_once('.').map(|(_, k)| k.to_lowercase());
            !a.address.is_empty() && kind.is_some_and(|k| SHOWN.contains(&k.as_str()))
        })
        .collect()
}

/// Where an attachment's file is, from the answer to opening it.
pub fn file_address(answer: &str) -> Option<String> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    let address = attribute(&answer["data"], "attachment_url");
    address.starts_with("https://").then_some(address)
}

/// The rows of a run of show for `entries`. `known` finds what the library
/// has for an entry.
pub fn rows(entries: &[Entry], known: impl Fn(&Entry) -> Option<Item>) -> Vec<Item> {
    let mut rows = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let number = index as u64 + 1;
        let mut planned = Planned {
            id: entry.id.clone(),
            name: entry.name.clone(),
            ..Planned::default()
        };
        let mut row = match &entry.kind {
            Kind::Heading => Item::row(number, entry.name.clone(), ItemKind::Header),
            Kind::Song(song) => {
                planned.song = song.id.clone();
                planned.order = song.order.clone();
                let mut row = known(entry)
                    .or_else(|| song.item.clone())
                    .unwrap_or_else(|| Item::new(number, entry.name.clone(), Vec::new()));
                sing(&mut row, &song.order);
                row
            }
            Kind::Media | Kind::Other => {
                known(entry).unwrap_or_else(|| Item::new(number, entry.name.clone(), Vec::new()))
            }
        };
        row.id.0 = number;
        row.planned = Some(planned);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const TYPES: &str = r#"{"data":[
        {"type":"ServiceType","id":"1","attributes":{"name":"Sunday","archived_at":null,"deleted_at":null},
         "relationships":{"parent":{"data":{"type":"Folder","id":"9"}}}},
        {"type":"ServiceType","id":"2","attributes":{"name":"Youth"},"relationships":{"parent":{"data":null}}},
        {"type":"ServiceType","id":"3","attributes":{"name":"Old","archived_at":"2020-01-01T00:00:00Z"}}]}"#;

    const PLANS: &str = r#"{"data":[
        {"type":"Plan","id":"70","attributes":{"title":null,"series_title":"Advent","dates":"27 December 2026",
         "sort_date":"2026-12-27T09:00:00Z"}},
        {"type":"Plan","id":"71","attributes":{"title":"Ideas","dates":"No dates","sort_date":"2026-12-28T10:00:00Z"}}],
        "meta":{"next":{"offset":25}}}"#;

    const ITEMS: &str = r#"{"data":[
        {"type":"Item","id":"12","attributes":{"title":"Our song","item_type":"song","sequence":2,"key_name":"G",
          "custom_arrangement_sequence":["Verse 1","Chorus 1","Instrumental","Chorus 1"]},
         "relationships":{"song":{"data":{"type":"Song","id":"5"}},"arrangement":{"data":{"type":"Arrangement","id":"6"}}}},
        {"type":"Item","id":"11","attributes":{"title":"Worship","item_type":"header","sequence":1}},
        {"type":"Item","id":"13","attributes":{"title":"No words","item_type":"song","sequence":3},
         "relationships":{"song":{"data":{"type":"Song","id":"8"}},"arrangement":{"data":null}}},
        {"type":"Item","id":"14","attributes":{"title":"Sermon","item_type":"item","sequence":4}},
        {"type":"Item","id":"15","attributes":{"title":"Bumper","item_type":"media","sequence":5}}],
        "included":[
        {"type":"Song","id":"5","attributes":{"title":"Our Song","author":"Somebody","copyright":"2026 Us","ccli_number":123}},
        {"type":"Song","id":"8","attributes":{"title":"No words","ccli_number":0}},
        {"type":"Arrangement","id":"6","attributes":{"bpm":72.0,"sequence":["Verse 1"],
          "chord_chart":"VERSE 1\nG      D\nFirst line of ours\nand the [Em]second\n\nCOLUMN_BREAK\nCHORUS\n<b>Sing</b> it out\n\nVERSE 2\nLast line\n"}}]}"#;

    #[test]
    fn service_types_and_plans_are_read() {
        let folders =
            r#"{"data":[{"type":"Folder","id":"9","attributes":{"name":"East campus"}}]}"#;
        let types = service_types(TYPES, folders).unwrap();
        assert_eq!(types.len(), 2);
        assert_eq!(
            (&*types[0].name, &*types[0].folder),
            ("Sunday", "East campus")
        );
        assert_eq!(types[1].folder, "");
        let plans = plans(PLANS).unwrap();
        assert_eq!(plans[0].day.as_deref(), Some("2026-12-27"));
        assert_eq!((&*plans[0].title, &*plans[0].series), ("", "Advent"));
        assert_eq!(plans[1].day, None);
        assert_eq!(next_page(PLANS), Some(25));
        assert_eq!(next_page(TYPES), None);
        assert!(super::plans("no").is_none());
    }

    #[test]
    fn a_plan_becomes_rows() {
        let entries = entries(ITEMS).unwrap();
        let rows = rows(&entries, |_| None);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            ["Worship", "Our Song", "No words", "Sermon", "Bumper"]
        );
        assert_eq!(rows[0].kind, ItemKind::Header);
        let song = rows[1].song.as_ref().unwrap();
        let parts: Vec<(&str, &str)> = (song.parts.iter())
            .map(|p| (p.name.as_str(), p.text.as_str()))
            .collect();
        assert_eq!(
            parts,
            [
                ("Verse 1", "First line of ours\nand the second"),
                ("Chorus", "Sing it out"),
                ("Verse 2", "Last line"),
            ]
        );
        assert_eq!(song.arrangement, [0, 1, 1]);
        assert_eq!(rows[1].slides.len(), 3);
        assert_eq!(song.details.ccli, "123");
        assert_eq!(song.details.tempo, "72");
        assert_eq!(song.details.key, "G");
        assert!(rows[2].song.is_none() && rows[2].slides.is_empty());
        assert_eq!(rows[1].planned.as_ref().unwrap().song, "5");
    }

    #[test]
    fn what_the_library_has_is_used() {
        let entries = entries(ITEMS).unwrap();
        let own = text::plain("Ours", "Verse 1\nOwn words\n\nChorus 1\nOwn chorus");
        let known = |entry: &Entry| match &entry.kind {
            Kind::Song(song) if song.ccli == "123" => own.first().cloned(),
            _ => None,
        };
        let rows = rows(&entries, known);
        assert_eq!(rows[1].name, "Ours");
        assert_eq!(rows[1].song.as_ref().unwrap().arrangement, [0, 1, 1]);
    }

    #[test]
    fn only_videos_and_pictures_are_files_to_show() {
        let answer = r#"{"data":[
            {"id":"1","attributes":{"filename":"Bumper.MP4"},"links":{"self":"https://api.planningcenteronline.com/services/v2/attachments/1"}},
            {"id":"2","attributes":{"filename":"chart.pdf"},"links":{"self":"https://x/2"}}]}"#;
        let found = attachments(answer);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file_name, "Bumper.MP4");
        let opened = r#"{"data":{"type":"AttachmentActivity","attributes":{"attachment_url":"https://files/x.mp4"}}}"#;
        assert_eq!(file_address(opened).as_deref(), Some("https://files/x.mp4"));
        assert_eq!(
            file_address(r#"{"data":{"attributes":{"attachment_url":"file:///etc"}}}"#),
            None
        );
    }
}
