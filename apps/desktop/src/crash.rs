//! What went wrong, kept on disk: when Lucerna stops because of an error in
//! it, the error's words and where it happened go into a small text file
//! before the program ends. Nothing is sent anywhere.

use std::{
    backtrace::Backtrace,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

use crate::folders;

/// How many reports are kept.
const KEPT: usize = 20;

fn folder() -> PathBuf {
    folders::app_data().join("Crash reports")
}

/// Writes a report of every error that ends a part of the program, from
/// now on.
pub fn keep_reports() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |error| {
        usual(error);
        let thread = std::thread::current();
        let mut text = String::new();
        let _ = writeln!(text, "{error}");
        let _ = writeln!(text, "In thread: {}", thread.name().unwrap_or("unnamed"));
        let _ = writeln!(text, "\n{}", Backtrace::force_capture());
        write(&text);
    }));
}

/// Writes a report with `what` happened.
pub fn write(what: &str) {
    let _ = write_in(&folder(), what);
}

/// The same, unless the app wrote a report itself just now, which says more.
pub fn write_unless_new(what: &str) {
    let new = newest()
        .and_then(|r| r.metadata().ok()?.modified().ok()?.elapsed().ok())
        .is_some_and(|age| age.as_secs() < 30);
    if !new {
        write(what);
    }
}

fn write_in(folder: &Path, what: &str) -> std::io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let now = jiff::Zoned::now();
    let name = now.strftime("%Y-%m-%d %H.%M.%S%.3f").to_string();
    let text = format!(
        "Lucerna Presenter {} on {} {}\n{}\n\n{what}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        now.strftime("%Y-%m-%d %H:%M:%S"),
    );
    let path = folder.join(format!("{name}.txt"));
    fs::write(&path, text)?;
    tidy(folder);
    Ok(path)
}

/// Removes the oldest reports when there are many.
fn tidy(folder: &Path) {
    let mut all = reports_in(folder);
    let extra = all.len().saturating_sub(KEPT);
    for old in all.drain(..extra) {
        let _ = fs::remove_file(old);
    }
}

/// The reports, the oldest first.
fn reports_in(folder: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    all.sort();
    all
}

/// The newest report, if there is one.
pub fn newest() -> Option<PathBuf> {
    reports_in(&folder()).pop()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_is_written_and_old_ones_go() {
        let folder = std::env::temp_dir().join(format!("lucerna-crash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        for n in 0..KEPT + 5 {
            fs::write(folder.join(format!("2020-01-01 00.00.{n:02}.txt")), "old").unwrap();
        }
        let path = write_in(&folder, "it broke at slide.rs:1").unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("slide.rs:1"));
        let left = reports_in(&folder);
        assert_eq!(left.len(), KEPT);
        assert_eq!(left.last(), Some(&path));
        let _ = fs::remove_dir_all(&folder);
    }
}
