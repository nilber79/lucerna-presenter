//! The usage log: which presentations were on the screens, and when. A
//! church reports the songs it sang from it.
//!
//! The file has one JSON line per use and is only ever added to, so a crash
//! can cost no more than the last line.

use std::{fs::OpenOptions, io::Write, path::Path};

use serde::{Deserialize, Serialize};

use crate::StorageError;

/// One time a presentation was shown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Use {
    /// The day, such as "2026-12-20".
    pub date: String,
    /// The time of day, such as "10:32".
    pub time: String,
    /// The run of show it was in.
    pub show: String,
    /// The presentation's name.
    pub name: String,
    /// Whether it is a song.
    pub song: bool,
    /// Who wrote it.
    pub author: String,
    /// Its copyright line.
    pub copyright: String,
    /// Its CCLI song number.
    pub ccli: String,
}

/// Adds a use to the log at `path`.
pub fn add(path: &Path, used: &Use) -> Result<(), StorageError> {
    let mut line = serde_json::to_string(used).map_err(StorageError::encode)?;
    line.push('\n');
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|e| StorageError::io(e, folder))?;
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(line.as_bytes()))
        .map_err(|e| StorageError::io(e, path))
}

/// Every use in the log at `path`, oldest first. Damaged lines are left
/// out.
pub fn read(path: &Path) -> Vec<Use> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// How often one presentation was used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Total {
    /// Its last use, with its details.
    pub last: Use,
    /// How many times it was shown.
    pub times: usize,
}

/// The uses from `from` (a day, or empty for all) on, counted per
/// presentation: the most used first.
pub fn totals(uses: &[Use], from: &str, songs_only: bool) -> Vec<Total> {
    let mut out: Vec<Total> = Vec::new();
    for used in uses {
        if used.date.as_str() < from || (songs_only && !used.song) {
            continue;
        }
        // The CCLI number tells songs of one name apart, but may have been
        // filled in later.
        let same = |t: &&mut Total| {
            t.last.name.eq_ignore_ascii_case(&used.name)
                && (t.last.ccli == used.ccli || t.last.ccli.is_empty() || used.ccli.is_empty())
        };
        match out.iter_mut().find(same) {
            Some(total) => {
                total.times += 1;
                total.last = used.clone();
            }
            None => out.push(Total {
                last: used.clone(),
                times: 1,
            }),
        }
    }
    out.sort_by(|a, b| {
        b.times
            .cmp(&a.times)
            .then_with(|| a.last.name.to_lowercase().cmp(&b.last.name.to_lowercase()))
    });
    out
}

/// `totals` as a spreadsheet (CSV) with a row of headings.
pub fn to_csv(totals: &[Total]) -> String {
    let cell = |text: &str| {
        // A spreadsheet would run a cell that starts like a formula.
        let text = if text.starts_with(['=', '+', '-', '@']) {
            format!("'{text}")
        } else {
            text.to_string()
        };
        if text.contains([',', '"', '\n']) {
            format!("\"{}\"", text.replace('"', "\"\""))
        } else {
            text
        }
    };
    let mut out = String::from("Title,CCLI number,Author,Copyright,Times shown,Last shown\r\n");
    for total in totals {
        let last = &total.last;
        out += &[
            cell(&last.name),
            cell(&last.ccli),
            cell(&last.author),
            cell(&last.copyright),
            total.times.to_string(),
            last.date.clone(),
        ]
        .join(",");
        out += "\r\n";
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used(date: &str, name: &str, ccli: &str) -> Use {
        Use {
            date: date.into(),
            name: name.into(),
            ccli: ccli.into(),
            song: true,
            ..Use::default()
        }
    }

    #[test]
    fn uses_are_kept_counted_and_written_out() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("deep/usage.jsonl");
        for u in [
            used("2026-01-04", "Old, one", "1"),
            used("2026-12-13", "Dawn", ""),
            used("2026-12-20", "Dawn", "22"),
            used("2026-12-20", "Old, one", "1"),
        ] {
            add(&file, &u).unwrap();
        }
        std::fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap()
            .write_all(b"{half a li")
            .unwrap();
        let uses = read(&file);
        assert_eq!(uses.len(), 4);
        let counted = totals(&uses, "2026-12-01", true);
        assert_eq!(counted.len(), 2);
        assert_eq!(
            (counted[0].last.name.as_str(), counted[0].times),
            ("Dawn", 2)
        );
        assert_eq!(counted[0].last.ccli, "22");
        let csv = to_csv(&counted);
        assert!(csv.contains("\"Old, one\",1,,,1,2026-12-20\r\n"), "{csv}");
    }
}
