//! SongSelect Lyric Videos: CCLI's own player page, worked with the
//! player's own keys, as a person would.
//!
//! Lucerna looks at what the page shows and never changes it, takes no
//! pictures or files from it, and keeps nothing: what the page stores for
//! playing offline is the page's own. This module decides which key to
//! press when; `web.rs` has the browser.

use std::time::{Duration, Instant};

use serde_json::Value;

const SETLISTS: &str = "https://songselect.ccli.com/lyric-videos/setlists/";

/// Where the operator signs in and makes setlists.
pub const SONGSELECT: &str = "https://songselect.ccli.com/lyric-videos";

/// Whether `address` is a SongSelect lyric video setlist, which ends in
/// an id such as `0b0e6f3c-1d2a-4c5b-8e7f-0123456789ab`.
pub fn is_lyric_video(address: &str) -> bool {
    let Some(id) = address.trim().strip_prefix(SETLISTS) else {
        return false;
    };
    let parts: Vec<&str> = id.trim_end_matches('/').split('-').collect();
    parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && parts
            .iter()
            .all(|p| p.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Looks at the page and answers with JSON. It only reads.
pub(crate) const LOOK: &str = r#"(() => {
  const shown = (e) => e.offsetWidth > 0 && e.offsetHeight > 0;
  const any = (what) => Array.from(document.querySelectorAll(what)).some(shown);
  const media = Array.from(document.querySelectorAll('video, audio'));
  // The page may hold short looping clips too: the song is the longest one
  // that doesn't loop.
  const song = media
    .filter((m) => isFinite(m.duration) && m.duration >= 20 && !m.loop)
    .sort((a, b) => b.duration - a.duration)[0];
  let offline = false;
  for (const e of document.querySelectorAll('[title], [aria-label]'))
    if (/backed up/i.test(e.getAttribute('title') || e.getAttribute('aria-label') || '')) offline = true;
  return JSON.stringify({
    controls: !!song || !!document.querySelector('i.fa-play, i.fa-pause'),
    playing: song ? !song.paused && !song.ended
      : any('i.fa-pause') ? true : any('i.fa-play') ? false : null,
    ended: !!song && song.ended,
    spinner: any('i[class*="spinner"]'),
    present: !!document.fullscreenElement,
    sign_in: !!document.querySelector('input[type="password"]')
      || /(sign-?in|log-?in|authorize|b2clogin)/i.test(location.href),
    asks: Array.from(document.querySelectorAll('a, button'))
      .some((e) => /^\s*(sign|log)\s*in\s*$/i.test(e.textContent || '') && shown(e)),
    home: location.hostname === 'songselect.ccli.com' && document.readyState === 'complete',
    title: document.title || '',
    offline,
    broken: media.some((m) => m.error && m.error.code >= 3),
    at: song ? song.currentTime : null,
    length: song ? song.duration : null,
  });
})()"#;

/// What the page shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Page {
    /// The player is there.
    pub controls: bool,
    pub playing: Option<bool>,
    pub ended: bool,
    pub spinner: bool,
    /// Full screen, without the page around the video.
    pub present: bool,
    pub signed_out: bool,
    /// It offers to sign in.
    pub asks: bool,
    /// It is SongSelect's own page, and loaded.
    pub home: bool,
    /// What the browser's tab would say.
    pub title: String,
    /// The page has the video stored, so the internet may fail.
    pub offline: bool,
    /// Its video can't be decoded.
    pub broken: bool,
    pub at: Option<f64>,
    pub length: Option<f64>,
}

impl Page {
    /// Reads [`LOOK`]'s answer.
    pub fn read(json: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(json).ok()?;
        let is = |key: &str| v[key].as_bool() == Some(true);
        Some(Self {
            controls: is("controls"),
            playing: v["playing"].as_bool(),
            ended: is("ended"),
            spinner: is("spinner"),
            present: is("present"),
            signed_out: is("sign_in") && !is("controls"),
            asks: is("asks"),
            home: is("home"),
            title: v["title"].as_str().unwrap_or_default().to_string(),
            offline: is("offline"),
            broken: is("broken"),
            at: v["at"].as_f64(),
            length: v["length"].as_f64(),
        })
    }
}

/// Whether the operator is signed in to SongSelect, as far as its pages
/// have shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Account {
    /// No page has been looked at yet.
    #[default]
    Unknown,
    /// Being looked at.
    Checking,
    /// Lyric videos will play.
    SignedIn,
    /// Lyric videos won't play until the operator signs in.
    SignedOut,
}

/// Finds out from SongSelect's own first page whether someone is signed
/// in. The page can take a moment to show that it wants a sign-in, so
/// being signed in counts once the page has looked so for a while.
#[derive(Debug)]
pub(crate) struct Check {
    started: Instant,
    good_since: Option<Instant>,
}

impl Check {
    pub fn new(now: Instant) -> Self {
        Self {
            started: now,
            good_since: None,
        }
    }

    /// The answer, once there is one.
    pub fn step(&mut self, page: &Page, now: Instant) -> Option<Account> {
        if page.signed_out || page.asks {
            return Some(Account::SignedOut);
        }
        if !page.home {
            self.good_since = None;
        } else if now.duration_since(*self.good_since.get_or_insert(now)) > Duration::from_secs(3) {
            return Some(Account::SignedIn);
        }
        (now.duration_since(self.started) > Duration::from_secs(40)).then_some(Account::Unknown)
    }
}

/// The setlist's own name in what the browser's tab says, if it is there.
pub(crate) fn setlist_name(title: &str) -> Option<String> {
    title
        .split(['|', '\u{2013}', '\u{2014}'])
        .flat_map(|part| part.split(" - "))
        .map(str::trim)
        .find(|part| {
            let part = part.to_lowercase();
            !part.is_empty()
                && !["songselect", "ccli", "lyric video", "setlist", "http"]
                    .iter()
                    .any(|own| part.starts_with(own))
        })
        .map(str::to_string)
}

/// What the page should be doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Goal {
    /// Loaded and in present mode, not started. The page stores a video
    /// for offline only once it is in present mode.
    Ready,
    /// On the screens and playing.
    Live,
    /// On the screens, paused by the operator.
    Paused,
    /// Off the screens: paused and back at the start.
    Stopped,
}

/// Something to do to the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Press {
    /// One of the player's keys: f present mode, k play or pause, 0 back
    /// to the start.
    Key(char),
    /// Load the page again.
    Reload,
}

/// The player can be slow to show that a key worked; pressing k again too
/// soon would undo it.
const PATIENCE: Duration = Duration::from_millis(1500);
/// Going to a slide and back at once shouldn't stop the video.
const LINGER: Duration = Duration::from_millis(600);
/// Going back to the start can start the video again a moment later.
const SETTLE: Duration = Duration::from_secs(4);
/// A spinner this long means the page is stuck.
const STUCK: Duration = Duration::from_secs(8);
/// Give up on a key after this many tries.
const TRIES: u32 = 5;

/// Decides what to press, from looking at the page a few times a second.
#[derive(Debug)]
pub(crate) struct Driver {
    goal: Goal,
    /// When the goal was set.
    since: Instant,
    /// The last key pressed, when, and how many times in a row.
    last: Option<(Press, Instant, u32)>,
    /// Whether it has played since the goal was set.
    pub played: bool,
    rewound: Option<Instant>,
    spinning: Option<Instant>,
    reloaded: bool,
}

impl Driver {
    pub fn new(goal: Goal, now: Instant) -> Self {
        Self {
            goal,
            since: now,
            last: None,
            played: false,
            rewound: None,
            spinning: None,
            reloaded: false,
        }
    }

    pub fn goal(&self) -> Goal {
        self.goal
    }

    /// Changes what the page should be doing. A new goal ends the old one.
    pub fn set(&mut self, goal: Goal, now: Instant) {
        if goal == self.goal {
            return;
        }
        // Taken back before it was stopped: it never stopped playing.
        let still_playing = goal == Goal::Live
            && self.goal == Goal::Stopped
            && self.rewound.is_none()
            && now.duration_since(self.since) < LINGER;
        // Something that never played needs no stopping.
        let unplayed = goal == Goal::Stopped && self.goal == Goal::Ready;
        let played = self.played;
        *self = Self::new(if unplayed { Goal::Ready } else { goal }, now);
        self.played = still_playing && played;
    }

    /// What to press now, if anything.
    pub fn step(&mut self, page: &Page, now: Instant) -> Option<Press> {
        if !page.controls {
            return None;
        }
        if page.spinner {
            self.spinning.get_or_insert(now);
        } else {
            self.spinning = None;
        }
        let spun = self.spinning.map(|at| now.duration_since(at));
        match self.goal {
            Goal::Ready | Goal::Live if !page.present => {
                // A paused player can show its spinner for good, so don't
                // wait for that too long.
                if spun.is_none_or(|s| s > Duration::from_secs(3)) {
                    self.press(Press::Key('f'), now)
                } else {
                    None
                }
            }
            Goal::Ready => None,
            Goal::Live => {
                if page.playing == Some(true) {
                    self.played = true;
                    if spun.is_some_and(|s| s > STUCK) && !self.reloaded {
                        self.reloaded = true;
                        self.played = false;
                        self.spinning = None;
                        self.last = None;
                        return Some(Press::Reload);
                    }
                    return None;
                }
                // Once it has played, stopping is the video's own end.
                if self.played {
                    return None;
                }
                self.press(Press::Key('k'), now)
            }
            Goal::Paused => (page.playing == Some(true))
                .then(|| self.press(Press::Key('k'), now))
                .flatten(),
            Goal::Stopped => {
                if now.duration_since(self.since) < LINGER {
                    return None;
                }
                match self.rewound {
                    None if page.playing == Some(true)
                        && now.duration_since(self.since) < LINGER + SETTLE =>
                    {
                        self.press(Press::Key('k'), now)
                    }
                    None => {
                        self.rewound = Some(now);
                        self.last = None;
                        Some(Press::Key('0'))
                    }
                    Some(at) if now.duration_since(at) < SETTLE => (page.playing == Some(true))
                        .then(|| self.press(Press::Key('k'), now))
                        .flatten(),
                    Some(_) => {
                        self.goal = Goal::Ready;
                        self.last = None;
                        None
                    }
                }
            }
        }
    }

    fn press(&mut self, press: Press, now: Instant) -> Option<Press> {
        let count = match self.last {
            Some((last, at, count)) if last == press => {
                if now.duration_since(at) < PATIENCE || count >= TRIES {
                    return None;
                }
                count + 1
            }
            // Another key just now: let it take effect.
            Some((_, at, _)) if now.duration_since(at) < PATIENCE / 2 => return None,
            _ => 1,
        };
        self.last = Some((press, now, count));
        Some(press)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page that does what the keys say, a little late.
    struct Pretend {
        page: Page,
        now: Instant,
        pressed: String,
    }

    impl Pretend {
        fn new() -> Self {
            Self {
                page: Page {
                    controls: true,
                    playing: Some(false),
                    ..Page::default()
                },
                now: Instant::now(),
                pressed: String::new(),
            }
        }

        fn run(&mut self, driver: &mut Driver, millis: u64) {
            for _ in 0..millis / 250 {
                self.now += Duration::from_millis(250);
                match driver.step(&self.page, self.now) {
                    Some(Press::Key(key)) => {
                        self.pressed.push(key);
                        match key {
                            'f' => self.page.present = !self.page.present,
                            'k' => self.page.playing = self.page.playing.map(|p| !p),
                            // The real page starts again after going back.
                            '0' => self.page.playing = Some(true),
                            _ => {}
                        }
                    }
                    Some(Press::Reload) => self.pressed.push('r'),
                    None => {}
                }
            }
        }
    }

    #[test]
    fn a_video_goes_live_and_is_put_back_at_its_start() {
        let mut page = Pretend::new();
        let mut driver = Driver::new(Goal::Ready, page.now);
        page.run(&mut driver, 3000);
        assert_eq!(page.pressed, "f");
        driver.set(Goal::Live, page.now);
        page.run(&mut driver, 5000);
        assert_eq!(page.pressed, "fk");
        driver.set(Goal::Stopped, page.now);
        page.run(&mut driver, 8000);
        assert_eq!(page.pressed, "fkk0k");
        assert_eq!(page.page.playing, Some(false));
        assert_eq!(driver.goal(), Goal::Ready);
        driver.set(Goal::Live, page.now);
        page.run(&mut driver, 3000);
        assert_eq!(page.pressed, "fkk0kk");
    }

    #[test]
    fn away_and_back_at_once_keeps_playing_and_an_end_is_an_end() {
        let mut page = Pretend::new();
        let mut driver = Driver::new(Goal::Live, page.now);
        page.run(&mut driver, 4000);
        assert_eq!(page.pressed, "fk");
        driver.set(Goal::Stopped, page.now);
        page.run(&mut driver, 250);
        driver.set(Goal::Live, page.now);
        page.run(&mut driver, 2000);
        page.page.playing = Some(false);
        page.page.ended = true;
        page.run(&mut driver, 5000);
        assert_eq!(page.pressed, "fk");
    }

    #[test]
    fn a_stuck_page_is_loaded_again_once() {
        let mut page = Pretend::new();
        let mut driver = Driver::new(Goal::Live, page.now);
        page.run(&mut driver, 4000);
        page.page.spinner = true;
        page.run(&mut driver, 30_000);
        assert_eq!(page.pressed, "fkr");
    }

    #[test]
    fn a_page_that_never_answers_is_not_hammered() {
        let page = Page {
            controls: true,
            present: true,
            playing: Some(false),
            ..Page::default()
        };
        let start = Instant::now();
        let mut driver = Driver::new(Goal::Live, start);
        let presses = (0..400)
            .filter_map(|n| driver.step(&page, start + Duration::from_millis(250 * n)))
            .count();
        assert_eq!(presses, TRIES as usize);
    }

    #[test]
    fn only_setlists_are_lyric_videos() {
        let id = "0b0e6f3c-1d2a-4c5b-8e7f-0123456789ab";
        assert!(is_lyric_video(&format!("{SETLISTS}{id}")));
        assert!(is_lyric_video(&format!(" {SETLISTS}{id}/ ")));
        assert!(!is_lyric_video(&format!("{SETLISTS}{id}/edit")));
        assert!(!is_lyric_video(SONGSELECT));
        assert!(!is_lyric_video(&format!("https://example.com/{id}")));
    }

    #[test]
    fn the_pages_answer_is_read() {
        let page = Page::read(
            r#"{"controls":false,"playing":null,"sign_in":true,"at":null,"length":245.5}"#,
        )
        .unwrap();
        assert!(page.signed_out);
        assert_eq!(page.playing, None);
        assert_eq!(page.length, Some(245.5));
        assert!(Page::read("undefined").is_none());
    }

    #[test]
    fn being_signed_in_is_read_from_the_first_page() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let home = Page {
            home: true,
            ..Page::default()
        };
        let mut check = Check::new(start);
        assert_eq!(check.step(&Page::default(), after(500)), None);
        assert_eq!(check.step(&home, after(1000)), None);
        assert_eq!(check.step(&home, after(4500)), Some(Account::SignedIn));

        let mut check = Check::new(start);
        assert_eq!(check.step(&home, after(1000)), None);
        let asks = Page { asks: true, ..home };
        assert_eq!(check.step(&asks, after(1500)), Some(Account::SignedOut));

        let mut check = Check::new(start);
        let blank = Page::default();
        assert_eq!(check.step(&blank, after(41_000)), Some(Account::Unknown));
    }

    #[test]
    fn a_setlist_goes_by_its_own_name() {
        assert_eq!(setlist_name("SongSelect Lyric Videos by CCLI"), None);
        assert_eq!(setlist_name(""), None);
        assert_eq!(
            setlist_name("Christmas Eve | SongSelect").as_deref(),
            Some("Christmas Eve")
        );
    }
}
