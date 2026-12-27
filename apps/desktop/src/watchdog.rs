//! Starts Lucerna again when it crashes or hangs.
//!
//! Lucerna runs as two processes: a small one that only watches, and the
//! app itself, which the first one starts. The app says it is alive every
//! second from the thread that draws. If it ends without saying goodbye, or
//! goes quiet, the watcher starts it again and [`crate::session`] puts the
//! show back. While the app hangs its outputs hold their last picture, so
//! the audience sees a still picture and then the same slide again.
//!
//! On macOS it is the other way around: the app is the first process, since
//! the Dock waits for the one it opened to become an app, and it starts the
//! watcher. After a crash the watcher opens a new app, which has a watcher of
//! its own.

use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, ExitCode, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Set for the app itself: "1" for a first start, "again" for one after a
/// crash or a hang. "watch" is for a watcher that the app started.
pub(crate) const VARIABLE: &str = "LUCERNA_WATCHED";
/// When the app ended lately, for the next watcher: seconds with commas.
const ENDS: &str = "LUCERNA_ENDS";
const ALIVE: &str = "lucerna:alive";
const GOODBYE: &str = "lucerna:goodbye";

/// How often the watcher looks.
const LOOK: Duration = Duration::from_millis(500);
/// Quiet for this many looks (20 seconds) is a hang: long enough that a
/// slow moment never counts.
const HANGING: u32 = 40;
/// Quiet looks allowed while starting, when much is read.
const STARTING: u32 = 120;
/// Ending this often within [`SOON`] means starting again doesn't help.
const TRIES: usize = 3;
const SOON: Duration = Duration::from_secs(120);

/// Whether this process is the one to watch. Test builds run without a
/// watcher, so a debugger can stop them, unless `LUCERNA_WATCH` is set.
pub fn is_watcher() -> bool {
    if app_comes_first() {
        std::env::var(VARIABLE).is_ok_and(|v| v == "watch")
    } else {
        std::env::var_os(VARIABLE).is_none() && watching()
    }
}

fn watching() -> bool {
    !cfg!(debug_assertions) || std::env::var_os("LUCERNA_WATCH").is_some()
}

/// Whether the app starts the watcher. Test builds can try it anywhere, with
/// `LUCERNA_WATCH=app-first`.
fn app_comes_first() -> bool {
    cfg!(target_os = "macos")
        || (cfg!(debug_assertions)
            && std::env::var("LUCERNA_WATCH").is_ok_and(|v| v == "app-first"))
}

/// Whether the app was started again after a crash or a hang.
pub fn started_again() -> bool {
    std::env::var(VARIABLE).is_ok_and(|v| v == "again")
}

/// Runs the app until it ends the way it should. `None` if it couldn't be
/// started, so the caller can be the app itself.
pub fn watch() -> Option<ExitCode> {
    if app_comes_first() {
        return Some(watch_the_app_that_started_this());
    }
    let mut ends: Vec<Instant> = Vec::new();
    loop {
        let mut app = start(!ends.is_empty())?;
        if let Some(code) = follow(&mut app) {
            return Some(code);
        }
        ends.retain(|at| at.elapsed() < SOON);
        ends.push(Instant::now());
        if ends.len() > TRIES {
            return Some(ExitCode::FAILURE);
        }
    }
}

fn start(again: bool) -> Option<Child> {
    Command::new(std::env::current_exe().ok()?)
        .args(std::env::args_os().skip(1))
        .env(VARIABLE, if again { "again" } else { "1" })
        .stdout(Stdio::piped())
        .spawn()
        .ok()
}

/// Waits until the app ends. `None` if it crashed, or hung and was stopped.
fn follow(app: &mut Child) -> Option<ExitCode> {
    let quiet = Arc::new(AtomicU32::new(0));
    let goodbye = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(AtomicBool::new(false));
    if let Some(words) = app.stdout.take() {
        let (quiet, goodbye, seen) = (quiet.clone(), goodbye.clone(), seen.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(words).split(b'\n').map_while(Result::ok) {
                let line = String::from_utf8_lossy(&line);
                match line.trim() {
                    ALIVE => {
                        quiet.store(0, Ordering::SeqCst);
                        seen.store(true, Ordering::SeqCst);
                    }
                    GOODBYE => goodbye.store(true, Ordering::SeqCst),
                    other => {
                        let _ = writeln!(std::io::stdout(), "{other}");
                    }
                }
            }
        });
    }
    loop {
        std::thread::sleep(LOOK);
        let left = goodbye.load(Ordering::SeqCst);
        match app.try_wait() {
            Ok(Some(status)) if left || status.success() => return Some(ExitCode::SUCCESS),
            Ok(Some(status)) => {
                crate::crash::write_unless_new(&format!("Lucerna ended by itself: {status}."));
                return None;
            }
            Ok(None) => {}
            Err(_) => return Some(ExitCode::FAILURE),
        }
        // Counting looks instead of time: a computer waking from sleep
        // gives the app its chance to speak first.
        let quiet = quiet.fetch_add(1, Ordering::SeqCst);
        let most = if seen.load(Ordering::SeqCst) {
            HANGING
        } else {
            STARTING
        };
        if quiet > most {
            crate::crash::write("Lucerna didn't answer for a while, so it was started again.");
            let _ = app.kill();
            let _ = app.wait();
            return left.then_some(ExitCode::SUCCESS);
        }
    }
}

/// Where the app talks to the watcher it started.
static WATCHER: Mutex<Option<ChildStdin>> = Mutex::new(None);

/// Starts the watcher, where that is up to the app. Call it first thing.
pub fn begin() {
    let check = std::env::var_os("LUCERNA_CHECK_WEB").is_some();
    if !app_comes_first() || !watching() || check {
        return;
    }
    let watcher = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .arg(std::process::id().to_string())
            .env(VARIABLE, "watch")
            .stdin(Stdio::piped())
            .spawn()
    });
    match watcher {
        Ok(mut watcher) => {
            if let Ok(mut to) = WATCHER.lock() {
                *to = watcher.stdin.take();
            }
        }
        Err(error) => eprintln!("Lucerna runs without a watcher: {error}"),
    }
}

/// Listens to the app until it ends, and opens a new one if it crashed or
/// hung.
fn watch_the_app_that_started_this() -> ExitCode {
    let quiet = Arc::new(AtomicU32::new(0));
    let goodbye = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(AtomicBool::new(false));
    let ended = Arc::new(AtomicBool::new(false));
    {
        let (quiet, goodbye, seen, ended) =
            (quiet.clone(), goodbye.clone(), seen.clone(), ended.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(std::io::stdin())
                .lines()
                .map_while(Result::ok)
            {
                match line.trim() {
                    ALIVE => {
                        quiet.store(0, Ordering::SeqCst);
                        seen.store(true, Ordering::SeqCst);
                    }
                    GOODBYE => goodbye.store(true, Ordering::SeqCst),
                    _ => {}
                }
            }
            // The system closes the line when the app is gone, however it
            // went.
            ended.store(true, Ordering::SeqCst);
        });
    }
    loop {
        std::thread::sleep(LOOK);
        if ended.load(Ordering::SeqCst) {
            if goodbye.load(Ordering::SeqCst) {
                return ExitCode::SUCCESS;
            }
            crate::crash::write_unless_new("Lucerna ended by itself.");
            break;
        }
        let quiet = quiet.fetch_add(1, Ordering::SeqCst);
        let most = if seen.load(Ordering::SeqCst) {
            HANGING
        } else {
            STARTING
        };
        if quiet > most {
            if let Some(app) = std::env::args().nth(1) {
                let _ = Command::new("/bin/kill").args(["-9", &app]).status();
            }
            if goodbye.load(Ordering::SeqCst) {
                return ExitCode::SUCCESS;
            }
            crate::crash::write("Lucerna didn't answer for a while, so it was started again.");
            break;
        }
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let ends = ends_lately(&std::env::var(ENDS).unwrap_or_default(), now);
    if ends.len() > TRIES {
        return ExitCode::FAILURE;
    }
    let ends: Vec<String> = ends.iter().map(u64::to_string).collect();
    let started = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .env(VARIABLE, "again")
            .env(ENDS, ends.join(","))
            .stdin(Stdio::null())
            .spawn()
    });
    match started {
        Ok(_) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// The ends that still count, with the one just now.
fn ends_lately(before: &str, now: u64) -> Vec<u64> {
    before
        .split(',')
        .filter_map(|at| at.parse().ok())
        .filter(|at| now.saturating_sub(*at) < SOON.as_secs())
        .chain([now])
        .collect()
}

fn say(word: &str) {
    if app_comes_first() {
        if let Ok(mut to) = WATCHER.lock()
            && let Some(to) = to.as_mut()
        {
            let _ = writeln!(to, "{word}").and_then(|()| to.flush());
        }
    } else if std::env::var_os(VARIABLE).is_some() {
        // The watcher may be gone; the app goes on without it.
        let mut out = std::io::stdout();
        let _ = writeln!(out, "{word}").and_then(|()| out.flush());
    }
}

/// Tells the watcher the app is alive, for as long as it is.
pub fn report(cx: &mut gpui::App) {
    cx.on_app_quit(|_| {
        say(GOODBYE);
        async {}
    })
    .detach();
    cx.spawn(async move |cx| {
        loop {
            say(ALIVE);
            cx.background_executor().timer(Duration::from_secs(1)).await;
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ends_shortly_after_each_other_count() {
        assert_eq!(ends_lately("", 1000), [1000]);
        assert_eq!(ends_lately("700,950,990", 1000), [950, 990, 1000]);
    }
}
