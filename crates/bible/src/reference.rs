//! Reading references the way people type them: "john 3 16", "1cor 13:4-7",
//! "Ps 23", "Matt 5:3-5,9".

use crate::{Bible, books};

/// A chapter and a verse; verse 0 is before the first.
pub type Place = (usize, usize);

/// A book's passages, as asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    /// The book's place in the Bible it was looked up in.
    pub book: usize,
    /// First and last verse of each stretch. A whole chapter runs to
    /// `usize::MAX`.
    pub parts: Vec<(Place, Place)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    Number(usize),
    Colon,
    Dash,
    Comma,
}

/// Cuts "1 cor 13:4-7" into "1 cor" and "13:4-7".
fn split(text: &str) -> (&str, &str) {
    let first_letter = text.find(|c: char| c.is_alphabetic());
    let Some(first) = first_letter else {
        return (text, "");
    };
    match text[first..].find(|c: char| c.is_ascii_digit()) {
        Some(at) => text.split_at(first + at),
        None => (text, ""),
    }
}

fn tokens(text: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '0'..='9' => {
                let mut n = c.to_digit(10)? as usize;
                while let Some(d) = chars.peek().and_then(|c| c.to_digit(10)) {
                    n = n.checked_mul(10)?.checked_add(d as usize)?;
                    chars.next();
                }
                if n > 999 {
                    return None;
                }
                out.push(Token::Number(n));
            }
            ':' | '.' => out.push(Token::Colon),
            '-' | '\u{2010}'..='\u{2015}' => out.push(Token::Dash),
            ',' | ';' | '+' | '&' => out.push(Token::Comma),
            ' ' | '\t' | '\u{a0}' => {}
            _ => return None,
        }
    }
    // What was only half typed.
    while matches!(out.last(), Some(Token::Colon | Token::Dash | Token::Comma)) {
        out.pop();
    }
    Some(out)
}

const END: usize = usize::MAX;

fn parts(tokens: &[Token], one_chapter: bool) -> Option<Vec<(Place, Place)>> {
    let mut out: Vec<(Place, Place)> = Vec::new();
    // The chapter that verses after a comma belong to.
    let mut chapter = one_chapter.then_some(1);
    for (n, group) in tokens.split(|t| *t == Token::Comma).enumerate() {
        let mut sides = group.split(|t| *t == Token::Dash);
        let numbers = |side: &[Token]| -> (Vec<usize>, bool) {
            (
                side.iter()
                    .filter_map(|t| match t {
                        Token::Number(n) => Some(*n),
                        _ => None,
                    })
                    .collect(),
                side.contains(&Token::Colon),
            )
        };
        let (from, colon) = numbers(sides.next()?);
        let to = sides.next().map(numbers);
        if sides.next().is_some() {
            return None;
        }
        // "3 16 18" is 3:16-18.
        let (from, to) = match from.as_slice() {
            [c, v, w] if to.is_none() => (vec![*c, *v], Some((vec![*w], false))),
            _ => (from, to),
        };
        let (start, whole) = match (from.as_slice(), chapter) {
            ([c, v], _) => ((*c, *v), false),
            // After a comma a number is a verse, unless whole chapters
            // were asked for.
            ([v], Some(c)) if !colon && (n > 0 || one_chapter) => ((c, *v), false),
            ([c], _) => ((*c, 0), true),
            _ => return None,
        };
        let end = match to {
            None if whole => (start.0, END),
            None => start,
            Some((to, _)) => match to.as_slice() {
                [c, v] => (*c, *v),
                [c] if whole => (*c, END),
                [v] => (start.0, *v),
                _ => return None,
            },
        };
        // "16-12" is half typed: the second number is still coming.
        let end = if end < start { start } else { end };
        chapter = (!whole).then_some(end.0).or(one_chapter.then_some(1));
        out.push((start, end));
    }
    Some(out)
}

/// The books that `text` can stand for, best first.
fn fitting(text: &str, bible: &Bible) -> Vec<usize> {
    let mut name = books::plain(text);
    for (roman, digit) in [("iii", "3"), ("ii", "2"), ("i", "1")] {
        // "II Peter", but not "Isaiah".
        if text
            .trim_start()
            .to_lowercase()
            .strip_prefix(roman)
            .is_some_and(|rest| rest.starts_with(' '))
        {
            name = format!("{digit}{}", &name[roman.len()..]);
            break;
        }
    }
    for (ending, digit) in [("1st", "1"), ("2nd", "2"), ("3rd", "3")] {
        if let Some(rest) = name.strip_prefix(ending) {
            name = format!("{digit}{rest}");
        }
    }
    if name.is_empty() {
        return Vec::new();
    }
    let rank = |index: &usize| -> Option<u8> {
        let book = &bible.books[*index];
        let own = books::plain(&book.name);
        let known = books::KNOWN.iter().find(|k| k.code == book.code);
        let same = |n: &&str| books::plain(n) == name;
        if own == name || known.is_some_and(|k| [k.code, k.osis, k.name].iter().any(&same)) {
            Some(0)
        } else if known.is_some_and(|k| k.short.iter().any(same)) {
            Some(1)
        } else if own.starts_with(&name)
            || known.is_some_and(|k| books::plain(k.name).starts_with(&name))
        {
            Some(2)
        } else {
            None
        }
    };
    let mut found: Vec<(u8, usize)> = (0..bible.books.len())
        .filter_map(|i| Some((rank(&i)?, i)))
        .collect();
    found.sort();
    found.into_iter().map(|(_, i)| i).collect()
}

impl Bible {
    /// The books whose names start with what is typed so far, best first;
    /// none once a chapter follows.
    pub fn books_like(&self, text: &str) -> Vec<usize> {
        let (name, rest) = split(text.trim());
        if rest.is_empty() {
            fitting(name, self)
        } else {
            Vec::new()
        }
    }

    /// Reads a reference with at least a chapter, such as "jn 3 16".
    pub fn reference(&self, text: &str) -> Option<Reference> {
        let (name, rest) = split(text.trim());
        let book = *fitting(name, self).first()?;
        let tokens = tokens(rest)?;
        if tokens.is_empty() {
            return None;
        }
        let one_chapter = self.books[book].chapters.len() == 1
            && !tokens.contains(&Token::Colon)
            && tokens != [Token::Number(1)];
        Some(Reference {
            book,
            parts: parts(&tokens, one_chapter)?,
        })
    }
}
