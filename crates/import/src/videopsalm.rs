//! VideoPsalm songbooks. They look like JSON, but names have no quotes and
//! text runs over lines, so they get a forgiving reader of their own.

use lucerna_core::Item;
use serde_json::{Map, Value};

use crate::song::Builder;

pub(crate) fn read(text: &str) -> Result<Vec<Item>, String> {
    let mut reader = Reader {
        chars: text.chars().collect(),
        at: 0,
    };
    let book = reader
        .value(0)
        .ok_or("the file is damaged or not a songbook")?;
    let Some(songs) = book.get("Songs").and_then(Value::as_array) else {
        return Err("Lucerna doesn't know this kind of file".into());
    };
    let of = |song: &Value, key: &str| match song.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    };
    Ok(songs
        .iter()
        .filter_map(|stored| {
            let mut song = Builder::new(plain(&of(stored, "Text")).replace('\n', " "));
            song.details.author = [of(stored, "Author"), of(stored, "Composer")]
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            song.details.copyright = of(stored, "Copyright");
            song.details.ccli = of(stored, "CCLI");
            song.tags
                .extend(Some(of(stored, "Theme")).filter(|t| !t.is_empty()));
            for verse in stored.get("Verses")?.as_array()? {
                song.sing("", &plain(&of(verse, "Text")));
            }
            song.finish()
        })
        .collect())
}

/// Leaves out marks such as `<b>`. Chords such as `[G]` stay.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut until: Option<char> = None;
    for c in text.chars() {
        match (until, c) {
            (Some(end), c) if c == end => until = None,
            (Some(_), _) => {}
            (None, '<') => until = Some('>'),
            (None, c) => out.push(c),
        }
    }
    let lines: Vec<String> = out.lines().map(crate::text::only_chords).collect();
    lines.join("\n")
}

struct Reader {
    chars: Vec<char>,
    at: usize,
}

impl Reader {
    fn space(&mut self) {
        while self
            .chars
            .get(self.at)
            .is_some_and(|c| c.is_whitespace() || *c == '\u{feff}')
        {
            self.at += 1;
        }
    }

    fn eat(&mut self, wanted: char) -> bool {
        self.space();
        let there = self.chars.get(self.at) == Some(&wanted);
        self.at += usize::from(there);
        there
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > 64 {
            return None;
        }
        self.space();
        match self.chars.get(self.at)? {
            '{' => {
                self.at += 1;
                let mut map = Map::new();
                loop {
                    if self.eat('}') {
                        break;
                    }
                    self.space();
                    let key = if self.chars.get(self.at) == Some(&'"') {
                        self.text()?
                    } else {
                        self.word()
                    };
                    if key.is_empty() || !self.eat(':') {
                        return None;
                    }
                    let value = self.value(depth + 1)?;
                    map.insert(key, value);
                    self.eat(',');
                }
                Some(Value::Object(map))
            }
            '[' => {
                self.at += 1;
                let mut list = Vec::new();
                while !self.eat(']') {
                    list.push(self.value(depth + 1)?);
                    self.eat(',');
                }
                Some(Value::Array(list))
            }
            '"' => self.text().map(Value::String),
            _ => {
                let word = self.word();
                if word.is_empty() {
                    return None;
                }
                Some(serde_json::from_str(&word).unwrap_or(Value::String(word)))
            }
        }
    }

    fn word(&mut self) -> String {
        let start = self.at;
        while self
            .chars
            .get(self.at)
            .is_some_and(|c| !matches!(c, ':' | ',' | '}' | ']' | '{' | '[') && !c.is_whitespace())
        {
            self.at += 1;
        }
        self.chars[start..self.at].iter().collect()
    }

    fn text(&mut self) -> Option<String> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let c = *self.chars.get(self.at)?;
            self.at += 1;
            match c {
                '"' => return Some(out),
                '\\' => {
                    let next = *self.chars.get(self.at)?;
                    self.at += 1;
                    match next {
                        'n' => out.push('\n'),
                        'r' => {}
                        't' => out.push(' '),
                        'u' => {
                            let hex: String =
                                self.chars.get(self.at..self.at + 4)?.iter().collect();
                            self.at += 4;
                            out.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                        }
                        other => out.push(other),
                    }
                }
                c => out.push(c),
            }
        }
    }
}
