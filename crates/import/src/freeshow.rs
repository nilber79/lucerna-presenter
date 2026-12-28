//! FreeShow: `.show` files hold one show; project files hold several.

use lucerna_core::{
    Item,
    chords::{Chord, is_chord, joined},
};
use serde_json::Value;

use crate::song::{self, Builder, part_name};

pub(crate) fn read(name: &str, text: &str) -> Result<Vec<Item>, String> {
    let unknown = || "Lucerna doesn't know this kind of file".to_string();
    let value: Value = serde_json::from_str(text).map_err(|_| unknown())?;
    let is_show = |v: &Value| v.get("slides").is_some_and(Value::is_object);
    // A show file is a pair: its id, then the show.
    let shows: Vec<&Value> = match &value {
        Value::Array(pair) => pair.iter().filter(|v| is_show(v)).collect(),
        v if is_show(v) => vec![v],
        v => v
            .get("shows")
            .and_then(Value::as_object)
            .map(|shows| shows.values().filter(|v| is_show(v)).collect())
            .unwrap_or_default(),
    };
    if shows.is_empty() {
        return Err(unknown());
    }
    Ok(shows
        .into_iter()
        .filter_map(|stored| show(name, stored))
        .collect())
}

fn show(name: &str, stored: &Value) -> Option<Item> {
    let text = |v: &Value, key: &str| match v.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    };
    let meta = stored.get("meta").unwrap_or(&Value::Null);
    let title = [text(stored, "name"), text(meta, "title")]
        .into_iter()
        .find(|t| !t.is_empty())
        .unwrap_or_else(|| name.to_string());
    let mut song = Builder::new(title);
    song.details.author = [text(meta, "author"), text(meta, "artist")]
        .into_iter()
        .find(|t| !t.is_empty())
        .unwrap_or_default();
    song.details.copyright = text(meta, "copyright");
    song.details.ccli = text(meta, "CCLI");
    song.details.key = text(meta, "key");
    let slides = stored.get("slides")?.as_object()?;
    let words_of = |id: &str| -> Option<(String, String)> {
        let slide = slides.get(id)?;
        let words: Vec<String> = slide
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| item.get("lines")?.as_array())
            .map(|lines| {
                lines
                    .iter()
                    .map(|line| {
                        let words = line
                            .get("text")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .map(|run| text(run, "value"))
                            .collect::<String>();
                        with_chords(&words, line).replace("<br>", "\n")
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .filter(|w| !w.trim().is_empty())
            .collect();
        Some((words.join("\n"), text(slide, "notes")))
    };
    let children = |id: &str| -> Vec<String> {
        slides
            .get(id)
            .and_then(|s| s.get("children"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|c| c.as_str().map(str::to_string))
            .collect()
    };
    let group = |id: &str| -> String {
        let Some(slide) = slides.get(id) else {
            return String::new();
        };
        let label = text(slide, "group");
        // Built-in groups are stored as "$:verse:$" in older files.
        let label = match label.trim_matches(['$', ':', '.']) {
            "" => text(slide, "globalGroup").replace('_', "-"),
            label => label.to_string(),
        };
        part_name(&label)
    };
    let layouts = stored.get("layouts").and_then(Value::as_object);
    let active = stored
        .get("settings")
        .map(|s| text(s, "activeLayout"))
        .unwrap_or_default();
    let order_of = |layout: &Value| -> Vec<String> {
        layout
            .get("slides")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|s| s.get("disabled") != Some(&Value::Bool(true)))
            .filter_map(|s| s.get("id")?.as_str().map(str::to_string))
            .filter(|id| slides.contains_key(id))
            .collect()
    };
    let main: Vec<String> = layouts
        .and_then(|l| l.get(&active).or_else(|| l.values().next()))
        .map(order_of)
        .unwrap_or_default();
    let is_song = main.iter().any(|id| !group(id).is_empty())
        || !song.details.author.is_empty()
        || !song.details.ccli.is_empty();
    if !is_song {
        let words: Vec<_> = main
            .iter()
            .flat_map(|id| std::iter::once(id.clone()).chain(children(id)))
            .filter_map(|id| words_of(&id))
            .collect();
        return song::slides(&song.title, &words);
    }
    let mut places: Vec<(String, usize)> = Vec::new();
    let mut order_places = |song: &mut Builder, ids: &[String]| -> Vec<usize> {
        ids.iter()
            .map(|id| {
                if let Some((_, at)) = places.iter().find(|(known, _)| known == id) {
                    return *at;
                }
                let words: Vec<String> = std::iter::once(id.clone())
                    .chain(children(id))
                    .filter_map(|id| words_of(&id))
                    .map(|(w, _)| song::tidy(&w).replace("\n\n", "\n"))
                    .filter(|w| !w.is_empty())
                    .collect();
                let at = song.part(&group(id), &words.join("\n\n"));
                places.push((id.clone(), at));
                at
            })
            .collect()
    };
    let order = order_places(&mut song, &main);
    song.order_places(order);
    if let Some(layouts) = layouts.filter(|l| l.len() > 1) {
        for layout in layouts.values() {
            let order = order_places(&mut song, &order_of(layout));
            song.keep(&text(layout, "name"), order);
        }
    }
    song.finish()
}

/// A line's words with its chords in brackets. FreeShow keeps the letter
/// each one is over.
fn with_chords(words: &str, line: &Value) -> String {
    let stored = line.get("chords").and_then(Value::as_array);
    let mut chords: Vec<Chord> = stored
        .into_iter()
        .flatten()
        .filter_map(|c| {
            Some(Chord {
                at: c.get("pos")?.as_u64()? as usize,
                name: c.get("key")?.as_str()?.trim().to_string(),
            })
        })
        .filter(|c| is_chord(&c.name))
        .collect();
    chords.sort_by_key(|c| c.at);
    match chords.as_slice() {
        [] => words.to_string(),
        chords => joined(words, chords),
    }
}
