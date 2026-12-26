//! What is on the screens, kept on disk while the show runs, so a crash
//! costs no more than a moment: started again, Lucerna puts back the run of
//! show, the slide, the background, the timers and the outputs.

use std::{path::PathBuf, time::Duration};

use gpui::{App, AppContext as _, Entity, Task};
use lucerna_core::{Command, Cursor, MediaRef};
use serde::{Deserialize, Serialize};

use crate::{
    document::Document,
    folders,
    live::Live,
    media::Media,
    outputs::{Outputs, Status},
    timers::Timers,
};

/// How often it is looked at.
const EVERY: Duration = Duration::from_secs(1);

/// What is on the screens.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Session {
    show: Option<PathBuf>,
    /// The live item and slide.
    at: Option<(usize, usize)>,
    black: bool,
    cleared: bool,
    all_cleared: bool,
    /// The background, if it isn't the slide's own: its path and whether
    /// it loops.
    background: Option<(String, bool)>,
    /// Whether nothing is on the background although the slide has one.
    no_background: bool,
    /// How far the video is, in milliseconds.
    place: u64,
    /// The outputs that were on.
    outputs: Vec<u32>,
    timers: Vec<TimerState>,
    /// When this was written, in seconds since 1970.
    saved: i64,
}

/// A timer as it was.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TimerState {
    /// Its id.
    pub id: u32,
    /// The milliseconds counted.
    pub counted: i64,
    /// Whether it was running.
    pub running: bool,
    /// Whether it was over the slides.
    pub on_screen: bool,
}

/// The parts of the app it looks at.
#[derive(Clone)]
pub struct Parts {
    pub live: Entity<Live>,
    pub media: Entity<Media>,
    pub outputs: Entity<Outputs>,
    pub timers: Entity<Timers>,
    pub document: Entity<Document>,
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

fn look(parts: &Parts, cx: &App) -> Session {
    let snapshot = parts.live.read(cx).snapshot();
    let document = parts.document.read(cx);
    let own = snapshot.current_slide().and_then(|s| s.background.as_ref());
    let background = snapshot.background.as_ref();
    Session {
        show: document
            .path()
            .filter(|_| !document.is_closed())
            .map(PathBuf::from),
        at: snapshot.cursor.map(|c| (c.item, c.slide)),
        black: snapshot.blanked,
        cleared: snapshot.slide_cleared,
        all_cleared: snapshot.all_cleared,
        background: background
            .filter(|b| Some(*b) != own)
            .map(|b| (b.path.clone(), b.looping)),
        no_background: background.is_none() && own.is_some(),
        place: parts
            .media
            .read(cx)
            .background_status(cx)
            .and_then(|s| s.at)
            .map_or(0, |at| at.as_millis() as u64),
        outputs: parts
            .outputs
            .read(cx)
            .list()
            .iter()
            .filter(|o| o.status != Status::Off)
            .map(|o| o.id)
            .collect(),
        timers: parts.timers.read(cx).states(),
        saved: now(),
    }
}

/// Keeps the session on disk, off the drawing thread, until the app quits.
pub fn keep(parts: Parts, cx: &mut App) -> Task<()> {
    cx.on_app_quit(|_| {
        let _ = std::fs::remove_file(folders::session_file());
        async {}
    })
    .detach();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(EVERY).await;
            let session = cx.update(|cx| look(&parts, cx));
            cx.background_executor()
                .spawn(async move {
                    let path = folders::session_file();
                    let part = path.with_extension("part");
                    let written = serde_json::to_vec(&session)
                        .map_err(std::io::Error::other)
                        .and_then(|bytes| {
                            // A new Lucerna has no folder yet.
                            std::fs::create_dir_all(folders::app_data())?;
                            std::fs::write(&part, bytes)
                        })
                        .and_then(|()| std::fs::rename(&part, &path));
                    if let Err(error) = written {
                        eprintln!("Could not keep the session: {error}");
                    }
                })
                .await;
        }
    })
}

/// Puts back what was on the screens. Returns whether there was anything.
pub fn put_back(parts: &Parts, cx: &mut App) -> bool {
    let Some(session) = std::fs::read(folders::session_file())
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Session>(&bytes).ok())
    else {
        return false;
    };
    let away = (now() - session.saved).max(0) * 1000;
    parts.timers.update(cx, |timers, cx| {
        timers.carry_on(&session.timers, away, cx);
    });
    let opened = session.show.is_some_and(|show: PathBuf| {
        parts.document.update(cx, |d, cx| {
            d.open(&show, cx);
            d.path() == Some(&*show)
        })
    });
    parts.live.update(cx, |live, cx| {
        if let Some((item, slide)) = session.at.filter(|_| opened) {
            live.show(Cursor::new(item, slide), cx);
        }
        if let Some((path, looping)) = session.background {
            let media = MediaRef {
                looping,
                ..MediaRef::once(path)
            };
            live.apply(Command::SetBackground(Some(media)), cx);
        } else if session.no_background {
            live.apply(Command::SetBackground(None), cx);
        }
        if session.all_cleared {
            live.apply(Command::ClearAll, cx);
        } else if session.cleared {
            live.apply(Command::ClearSlide, cx);
        }
        if session.black {
            live.apply(Command::Blank(true), cx);
        }
    });
    for id in session.outputs {
        parts.outputs.update(cx, |outputs, cx| outputs.open(id, cx));
    }
    // The video goes on where it was, once it is open.
    let place = Duration::from_millis(session.place + away as u64);
    if session.place > 0 {
        let media = parts.media.clone();
        cx.spawn(async move |cx| {
            for _ in 0..50 {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let length = cx.read_entity(&media, |m, cx| {
                    m.background_status(cx).and_then(|s| s.length)
                });
                if let Some(length) = length.filter(|l| !l.is_zero()) {
                    let part = (place.as_secs_f64() / length.as_secs_f64()).fract();
                    media.update(cx, |m, cx| m.seek(part, cx));
                    break;
                }
            }
        })
        .detach();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_survives_the_disk() {
        let session = Session {
            show: Some("a/b.lucerna".into()),
            at: Some((2, 5)),
            background: Some(("loop.mp4".into(), true)),
            outputs: vec![1, 3],
            timers: vec![TimerState {
                id: 1,
                counted: 61_000,
                running: true,
                on_screen: false,
            }],
            ..Session::default()
        };
        let text = serde_json::to_string(&session).unwrap();
        assert_eq!(serde_json::from_str::<Session>(&text).unwrap(), session);
    }
}
