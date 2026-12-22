//! Rich text (RTF), as ProPresenter, EasyWorship and MediaShout store
//! words, turned into plain lines. Looks are left behind on purpose: the
//! song gets its look from a Lucerna template.

use encoding_rs::Encoding;

/// Groups whose contents are never words.
const NOT_WORDS: [&str; 14] = [
    "fonttbl",
    "colortbl",
    "stylesheet",
    "info",
    "pict",
    "object",
    "header",
    "footer",
    "listtable",
    "listoverridetable",
    "generator",
    "themedata",
    "fldinst",
    "expandedcolortbl",
];

#[derive(Clone, Copy)]
struct State {
    skip: bool,
    /// How many characters after `\u` stand in for old readers.
    stand_in: usize,
}

/// The plain words of `rtf`, one line per paragraph. Text that isn't RTF
/// comes back unchanged.
pub fn to_text(rtf: &str) -> String {
    if !rtf.trim_start().starts_with("{\\rtf") {
        return rtf.to_string();
    }
    let bytes = rtf.as_bytes();
    let mut out = String::new();
    let mut encoding = encoding_rs::WINDOWS_1252;
    let mut pending: Vec<u8> = Vec::new();
    let mut stack: Vec<State> = Vec::new();
    let mut state = State {
        skip: false,
        stand_in: 1,
    };
    let mut to_skip = 0usize;
    let mut half: Option<u16> = None;
    let mut at = 0;
    let flush = |pending: &mut Vec<u8>, out: &mut String, encoding: &'static Encoding| {
        if !pending.is_empty() {
            out.push_str(&encoding.decode_without_bom_handling(pending).0);
            pending.clear();
        }
    };
    while at < bytes.len() {
        match bytes[at] {
            b'{' => {
                flush(&mut pending, &mut out, encoding);
                stack.push(state);
                to_skip = 0;
                at += 1;
            }
            b'}' => {
                flush(&mut pending, &mut out, encoding);
                state = stack.pop().unwrap_or(state);
                to_skip = 0;
                at += 1;
            }
            b'\\' => {
                at += 1;
                let Some(&next) = bytes.get(at) else { break };
                if next.is_ascii_alphabetic() {
                    let start = at;
                    while bytes.get(at).is_some_and(u8::is_ascii_alphabetic) {
                        at += 1;
                    }
                    let word = &rtf[start..at];
                    let digits = at;
                    if bytes.get(at) == Some(&b'-') {
                        at += 1;
                    }
                    while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                        at += 1;
                    }
                    let number: Option<i32> = rtf[digits..at].parse().ok();
                    if bytes.get(at) == Some(&b' ') {
                        at += 1;
                    }
                    if word != "u" {
                        flush(&mut pending, &mut out, encoding);
                    }
                    match word {
                        "par" | "line" | "sect" | "page" if !state.skip => out.push('\n'),
                        // EasyWorship and ProPresenter mark a new slide.
                        "sdslidemarker" if !state.skip => out.push_str("\n\n"),
                        "tab" if !state.skip => out.push(' '),
                        "emdash" if !state.skip => out.push('\u{2014}'),
                        "endash" if !state.skip => out.push('\u{2013}'),
                        "lquote" if !state.skip => out.push('\u{2018}'),
                        "rquote" if !state.skip => out.push('\u{2019}'),
                        "ldblquote" if !state.skip => out.push('\u{201c}'),
                        "rdblquote" if !state.skip => out.push('\u{201d}'),
                        "bullet" if !state.skip => out.push('\u{2022}'),
                        "uc" => state.stand_in = number.unwrap_or(1).max(0) as usize,
                        "ansicpg" => {
                            if let Some(e) = number.and_then(code_page) {
                                encoding = e;
                            }
                        }
                        "u" => {
                            flush(&mut pending, &mut out, encoding);
                            let unit = number.unwrap_or(63) as i16 as u16;
                            if !state.skip {
                                match (half.take(), unit) {
                                    (Some(high), 0xDC00..=0xDFFF) => {
                                        if let Some(Ok(c)) = char::decode_utf16([high, unit]).next()
                                        {
                                            out.push(c);
                                        }
                                    }
                                    (_, 0xD800..=0xDBFF) => half = Some(unit),
                                    _ => {
                                        if let Some(c) = char::from_u32(u32::from(unit)) {
                                            // Private characters are symbol
                                            // fonts' own.
                                            out.push(c);
                                        }
                                    }
                                }
                            }
                            to_skip = state.stand_in;
                        }
                        word if NOT_WORDS.contains(&word) => state.skip = true,
                        _ => {}
                    }
                } else if next == b'\'' {
                    let hex = bytes
                        .get(at + 1..at + 3)
                        .and_then(|h| std::str::from_utf8(h).ok())
                        .and_then(|h| u8::from_str_radix(h, 16).ok());
                    at = (at + 3).min(bytes.len());
                    if to_skip > 0 {
                        to_skip -= 1;
                    } else if let Some(byte) = hex
                        && !state.skip
                    {
                        pending.push(byte);
                    }
                } else {
                    flush(&mut pending, &mut out, encoding);
                    at += 1;
                    match next {
                        // An unknown group that readers may leave out.
                        b'*' => state.skip = true,
                        _ if state.skip => {}
                        b'~' => out.push(' '),
                        b'_' => out.push('-'),
                        b'\n' | b'\r' => {
                            out.push('\n');
                            if next == b'\r' && bytes.get(at) == Some(&b'\n') {
                                at += 1;
                            }
                        }
                        b'{' | b'}' | b'\\' => out.push(next as char),
                        _ => {}
                    }
                }
            }
            b'\r' | b'\n' => at += 1,
            _ => {
                let c = rtf[at..].chars().next().unwrap_or(' ');
                at += c.len_utf8();
                if to_skip > 0 {
                    to_skip -= 1;
                } else if !state.skip {
                    flush(&mut pending, &mut out, encoding);
                    out.push(c);
                }
            }
        }
    }
    flush(&mut pending, &mut out, encoding);
    out.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
}

fn code_page(number: i32) -> Option<&'static Encoding> {
    let label = match number {
        932 => "shift_jis".to_string(),
        936 => "gbk".to_string(),
        949 => "euc-kr".to_string(),
        950 => "big5".to_string(),
        10000 => "macintosh".to_string(),
        65001 => "utf-8".to_string(),
        n => format!("windows-{n}"),
    };
    Encoding::for_label(label.as_bytes())
}
