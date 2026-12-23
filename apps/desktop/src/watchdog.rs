//! Starts Lucerna again when it crashes or hangs.
//!
//! Lucerna runs as two processes: a small one that only watches, and the
//! app itself, which the first one starts. The app says it is alive every
//! second from the thread that draws. If it ends without saying goodbye, or
//! goes quiet, the watcher starts it again and [`crate::session`] puts the
//! show back. While the app hangs its outputs hold their last picture, so
//! the audience sees a still picture and then the same slide again.

use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, ExitCode, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

/// Set for the app itself: "1" for a first start, "again" for one after a
/// crash or a hang.
pub(crate) const VARIABLE: &str = "LUCERNA_WATCHED";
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
    std::env::var_os(VARIABLE).is_none()
        && (!cfg!(debug_assertions) || std::env::var_os("LUCERNA_WATCH").is_some())
}

/// Whether the app was started again after a crash or a hang.
pub fn started_again() -> bool {
    std::env::var(VARIABLE).is_ok_and(|v| v == "again")
}

/// Runs the app until it ends the way it should. `None` if it couldn't be
/// started, so the caller can be the app itself.
pub fn watch() -> Option<ExitCode> {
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

fn say(word: &str) {
    if std::env::var_os(VARIABLE).is_some() {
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
