//! Places in a list, as texts that sort in the list's order. There is
//! always room for another between two of them, so putting a slide in or
//! moving it changes that slide alone, never the ones around it.
//!
//! A place is a few letters for where it is, four for the computer that
//! chose it, two that count up, and an end. Two computers that add slides at
//! the same spot get different places, and each one's slides stay together.

const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const END: char = 'V';
/// The letters after the first part: computer, count and end.
const TAIL: usize = 4 + 2 + 1;

fn digit(c: u8) -> usize {
    DIGITS.iter().position(|d| *d == c).unwrap_or(0)
}

/// A text between `a` and `b` that stays there whatever is put after it.
fn middle(a: &str, b: Option<&str>) -> String {
    let (a, mut b) = (a.as_bytes(), b.map(str::as_bytes));
    let mut out = String::new();
    for i in 0.. {
        let low = a.get(i).map_or(0, |c| digit(*c));
        let high = match b {
            Some(b) => b.get(i).map_or(0, |c| digit(*c)),
            None => DIGITS.len(),
        };
        if high > low + 1 {
            out.push(DIGITS[(low + high) / 2] as char);
            break;
        }
        out.push(DIGITS[low] as char);
        // From here on anything after `a` is below `b`.
        if high != low {
            b = None;
        }
    }
    out
}

/// The four letters of a computer.
fn short(computer: &str) -> String {
    let mut out: String = computer
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(4)
        .collect();
    while out.len() < 4 {
        out.push('x');
    }
    out
}

/// The place after `place` when `computer` chose that one too.
fn following(place: &str, computer: &str) -> Option<String> {
    let start = place.len().checked_sub(TAIL)?;
    let (first, tail) = (place.get(..start)?, place.get(start..)?);
    let count = tail.strip_prefix(computer)?.strip_suffix(END)?.as_bytes();
    let next = digit(count[0]) * DIGITS.len() + digit(count[1]) + 1;
    let high = DIGITS.get(next / DIGITS.len())?;
    let low = DIGITS[next % DIGITS.len()];
    Some(format!(
        "{first}{computer}{}{}{END}",
        *high as char, low as char
    ))
}

/// A place for `computer` between two others, where `None` is the start or
/// the end of the list.
pub(crate) fn between(a: Option<&str>, b: Option<&str>, computer: &str) -> String {
    let computer = short(computer);
    // Two that are the wrong way around have nothing between them.
    let b = b.filter(|b| a.is_none_or(|a| a < *b));
    if let Some(next) = a.and_then(|a| following(a, &computer))
        && b.is_none_or(|b| next.as_str() < b && !b.starts_with(&next))
    {
        return next;
    }
    format!("{}{computer}00{END}", middle(a.unwrap_or_default(), b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_always_room() {
        for first in [true, false] {
            let mut list = vec![between(None, None, "Booth")];
            let mut n = 7_usize;
            for round in 0..3000 {
                n = n.wrapping_mul(1_103_515_245).wrapping_add(12345) & 0x7fff_ffff;
                let at = if first {
                    0
                } else {
                    (n >> 8) % (list.len() + 1)
                };
                let computer = ["Booth", "Office", "1"][round % 3];
                let before = at.checked_sub(1).map(|i| list[i].as_str());
                let new = between(before, list.get(at).map(String::as_str), computer);
                list.insert(at, new);
            }
            assert!(list.windows(2).all(|w| w[0] < w[1]));
            let longest = list.iter().map(String::len).max().unwrap_or(0);
            assert!(longest < 700, "{longest}");
        }
    }

    #[test]
    fn a_run_stays_short_and_together() {
        let (left, right) = (between(None, None, "AAAA"), None);
        let right: Option<String> = right.or_else(|| Some(between(Some(&left), None, "BBBB")));
        let run = |computer| {
            let mut all: Vec<String> = Vec::new();
            for _ in 0..100 {
                let last = all.last().unwrap_or(&left).clone();
                all.push(between(Some(&last), right.as_deref(), computer));
            }
            all
        };
        let (one, two) = (run("CCCC"), run("DDDD"));
        assert!(one.iter().chain(&two).all(|p| p.len() < 30));
        assert!(one.iter().all(|p| *p > left && Some(p) < right.as_ref()));
        assert!(one.last() < two.first() || two.last() < one.first());
    }
}
