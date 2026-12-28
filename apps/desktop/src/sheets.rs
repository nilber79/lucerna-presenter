//! The cells of tables and charts that come from a CSV file or a web
//! address. Files are looked at every two seconds and addresses every
//! minute, so what is on the screens follows them.

use crate::language::t;
use std::{
    collections::BTreeMap,
    io::Read,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime},
};

use gpui::App;
use lucerna_core::{DataBox, cells_from_text};

/// The cells of a table or chart.
pub(crate) type Rows = Vec<Vec<String>>;

/// How often files are looked at.
const EVERY: Duration = Duration::from_secs(2);

/// How often a web address is asked.
const ASK: Duration = Duration::from_secs(60);

/// The largest file read, in bytes, and the most rows and columns shown.
const LARGEST: u64 = 2_000_000;
pub(crate) const MOST_ROWS: usize = 60;
pub(crate) const MOST_COLUMNS: usize = 12;

/// What is known of one file or address.
#[derive(Default)]
struct Sheet {
    /// What was read last.
    rows: Option<Rows>,
    /// Why it can't be read now.
    trouble: Option<String>,
    /// The file's time when it was read.
    modified: Option<SystemTime>,
    /// When it was asked last.
    asked: Option<Instant>,
    /// An answer is on its way.
    busy: bool,
}

/// Every file and address that was drawn since the start.
static SHEETS: Mutex<BTreeMap<String, Sheet>> = Mutex::new(BTreeMap::new());

fn sheets() -> MutexGuard<'static, BTreeMap<String, Sheet>> {
    SHEETS.lock().unwrap_or_else(|gone| gone.into_inner())
}

fn is_address(file: &str) -> bool {
    file.starts_with("https://") || file.starts_with("http://")
}

/// Whether there is something to read: not just the start of an address.
fn is_whole(file: &str) -> bool {
    !matches!(file.trim_end_matches('/'), "" | "https:" | "http:")
}

/// The cells `data` shows now.
pub(crate) fn rows(data: &DataBox) -> Rows {
    if !is_whole(&data.file) {
        return data.rows.clone();
    }
    let mut sheets = sheets();
    if !sheets.contains_key(&data.file) {
        sheets.insert(data.file.clone(), Sheet::default());
    }
    let read = sheets.get(&data.file).and_then(|s| s.rows.clone());
    read.unwrap_or_else(|| data.rows.clone())
}

/// Why the cells of `file` can't be read now.
pub(crate) fn trouble(file: &str) -> Option<String> {
    sheets().get(file)?.trouble.clone()
}

/// Where the cells of a web address are. The link to a Google sheet is one
/// to a web page, so it is turned into the one to its cells.
fn cells_address(address: &str) -> String {
    let sheet = address
        .split_once("docs.google.com/spreadsheets/d/")
        .map(|(_, rest)| rest)
        .filter(|rest| !rest.starts_with("e/") && !rest.contains("format=csv"));
    let Some(rest) = sheet else {
        return address.to_string();
    };
    let id = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let tab: String = rest
        .rsplit_once("gid=")
        .map(|(_, gid)| gid.chars().take_while(char::is_ascii_digit).collect())
        .unwrap_or_default();
    let tab = if tab.is_empty() {
        String::new()
    } else {
        format!("&gid={tab}")
    };
    format!("https://docs.google.com/spreadsheets/d/{id}/export?format=csv{tab}")
}

/// Reads the cells of a file or address.
pub(crate) fn read(file: &str) -> Result<Rows, String> {
    let mut bytes = Vec::new();
    if is_address(file) {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        let mut answer = agent
            .get(cells_address(file))
            .header("User-Agent", "Lucerna-Presenter")
            .call()
            .map_err(|why| match why {
                ureq::Error::StatusCode(401 | 403) => t("It isn't shared with everyone.").into(),
                ureq::Error::StatusCode(404) => t("There is nothing at this address.").to_string(),
                _ => t("No answer from this address.").into(),
            })?;
        let mut body = answer.body_mut().as_reader().take(LARGEST);
        body.read_to_end(&mut bytes)
            .map_err(|_| t("The answer broke off."))?;
    } else {
        let file = std::fs::File::open(file).map_err(|_| t("The file can't be opened."))?;
        file.take(LARGEST)
            .read_to_end(&mut bytes)
            .map_err(|_| t("The file can't be read."))?;
    }
    // Older programs write a byte for each letter.
    let text = String::from_utf8(bytes)
        .unwrap_or_else(|old| old.as_bytes().iter().map(|b| char::from(*b)).collect());
    if text.contains('\0') || text.starts_with("PK") {
        return Err(t("This isn't a CSV file.").into());
    }
    if text.trim_start().starts_with('<') {
        return Err(t("This is a web page, not a CSV file.").into());
    }
    let mut rows = cells_from_text(&text);
    if rows.is_empty() {
        return Err(t("There are no cells in it.").into());
    }
    rows.truncate(MOST_ROWS);
    for row in &mut rows {
        row.truncate(MOST_COLUMNS);
    }
    Ok(rows)
}

/// Keeps what was read. Says whether something else is shown now.
pub(crate) fn keep(file: &str, read: Result<Rows, String>, modified: Option<SystemTime>) -> bool {
    let mut sheets = sheets();
    let sheet = sheets.entry(file.to_string()).or_default();
    sheet.busy = false;
    sheet.asked = Some(Instant::now());
    let (rows, trouble) = match read {
        Ok(rows) => {
            // One that couldn't be read is tried again.
            sheet.modified = modified;
            (Some(rows), None)
        }
        Err(why) => (sheet.rows.clone(), Some(why)),
    };
    let changed = rows != sheet.rows || trouble != sheet.trouble;
    sheet.rows = rows;
    sheet.trouble = trouble;
    changed
}

fn modified(file: &str) -> Option<SystemTime> {
    std::fs::metadata(file).and_then(|m| m.modified()).ok()
}

/// What to look at now. Marks it as being looked at.
fn due() -> Vec<(String, Option<SystemTime>)> {
    sheets()
        .iter_mut()
        .filter(|(file, sheet)| {
            let every = if is_address(file) { ASK } else { EVERY };
            !sheet.busy && sheet.asked.is_none_or(|at| at.elapsed() >= every)
        })
        .map(|(file, sheet)| {
            sheet.busy = true;
            (file.clone(), sheet.modified)
        })
        .collect()
}

/// Starts following the files and addresses.
pub(crate) fn start(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            for (file, known) in due() {
                let work = cx.background_executor().spawn(async move {
                    let now = modified(&file);
                    if now.is_some() && now == known {
                        // As it was.
                        let mut sheets = sheets();
                        if let Some(sheet) = sheets.get_mut(&file) {
                            sheet.busy = false;
                            sheet.asked = Some(Instant::now());
                        }
                        return false;
                    }
                    let read = read(&file);
                    keep(&file, read, now)
                });
                cx.spawn(async move |cx| {
                    if work.await {
                        cx.update(|cx| cx.refresh_windows());
                    }
                })
                .detach();
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_to_google_sheets_lead_to_their_cells() {
        assert_eq!(
            cells_address("https://docs.google.com/spreadsheets/d/AbC-1/edit?gid=12#gid=12"),
            "https://docs.google.com/spreadsheets/d/AbC-1/export?format=csv&gid=12"
        );
        assert_eq!(
            cells_address("https://docs.google.com/spreadsheets/d/AbC-1/edit?usp=sharing"),
            "https://docs.google.com/spreadsheets/d/AbC-1/export?format=csv"
        );
        for same in [
            "https://docs.google.com/spreadsheets/d/e/X/pub?output=csv",
            "https://example.com/a.csv",
        ] {
            assert_eq!(cells_address(same), same);
        }
    }

    #[test]
    fn files_show_their_cells_and_the_last_ones_when_they_are_gone() {
        let file = std::env::temp_dir().join(format!("lucerna-sheet-{}.csv", std::process::id()));
        std::fs::write(&file, "Name,Given\nSpring,40\n").unwrap();
        let path = file.to_string_lossy().into_owned();
        let data = DataBox {
            file: path.clone(),
            ..DataBox::default()
        };
        assert_eq!(rows(&data), data.rows);
        assert!(keep(&path, read(&path), modified(&path)));
        assert_eq!(rows(&data), [["Name", "Given"], ["Spring", "40"]]);
        std::fs::remove_file(&file).unwrap();
        assert!(keep(&path, read(&path), None));
        assert_eq!(rows(&data)[1][0], "Spring");
        assert!(trouble(&path).is_some());
    }

    #[test]
    fn half_an_address_reads_nothing() {
        assert!(!is_whole("https://"));
        assert!(!is_whole(""));
        assert!(is_whole("https://example.com/a.csv"));
    }
}
