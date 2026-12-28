//! Shows the slides of an item at their recorded times while a recording
//! plays, and records those times.

use std::time::{Duration, Instant};

use gpui::{App, Context, Entity, Task};
use lucerna_core::{
    Cursor, Do, Follow, Item, ItemId, Mark, Timing,
    timecode::{Passed, come_to},
};

use crate::{document::Document, live::Live, media::Media, music::Music, timecode::TimecodeClock};

/// How often to look where the sound is, while following and otherwise.
const TICK: Duration = Duration::from_millis(15);
const REST: Duration = Duration::from_millis(100);

/// How often the place in the sound is drawn anew.
const REDRAW: Duration = Duration::from_millis(100);

/// How long a sound may take to start.
const GRACE: Duration = Duration::from_secs(3);

/// What tells the time.
enum Clock {
    /// This sound on the music layer.
    Sound(String),
    /// This video behind the slides.
    Video(String),
    /// The time since the first slide.
    Time,
    /// The timecode, from here. A recording begins where the code does.
    Timecode(Option<u32>),
}

enum Mode {
    Record(Vec<Mark>),
    Follow(Follow),
    /// The operator went to another slide. The sound plays on.
    LetGo,
}

struct Run {
    item: ItemId,
    clock: Clock,
    mode: Mode,
    since: Instant,
    /// Whether the sound or video was heard of.
    began: bool,
}

impl Run {
    /// Whether this waits for a timecode to begin.
    fn waits(&self) -> bool {
        matches!(self.clock, Clock::Timecode(None))
    }
}

/// What the operator sees of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    /// Recording, once the timecode begins.
    Waiting,
    Recording,
    Following,
    LetGo,
}

/// Follows or records the times of one item's slides.
pub struct SlideTiming {
    live: Entity<Live>,
    media: Entity<Media>,
    music: Entity<Music>,
    document: Entity<Document>,
    timecode: Entity<TimecodeClock>,
    run: Option<Run>,
    /// The slide on the screens when last looked at.
    seen: Option<(ItemId, usize)>,
    /// Whether the first look around is over: what is on the screens before
    /// may be from before a crash.
    ready: bool,
    drawn: Instant,
    _tick: Task<()>,
}

/// The slide in front of the audience, if it is one of the run of show.
fn shown(live: &Live) -> Option<(ItemId, usize)> {
    let snapshot = live.snapshot();
    let cursor = snapshot.shown_cursor().filter(|_| snapshot.shows_slide())?;
    let item = snapshot.presentation.as_ref()?.items.get(cursor.item)?;
    Some((item.id, cursor.slide))
}

/// The sound that goes with `item`: its own, or the one its first slide
/// plays. The second says whether the slide plays it.
fn sound_of(item: &Item) -> Option<(String, bool)> {
    let own = item.timing.as_ref().and_then(|t| t.audio.clone());
    let by_slide = || Some((item.slides.first()?.cue.audio.clone()?, true));
    own.map(|path| (path, false)).or_else(by_slide)
}

/// The video that plays once behind all slides of `item`.
fn video_of(item: &Item) -> Option<String> {
    let video = item.slides.first()?.background.as_ref()?;
    let once = !video.looping && !crate::media::is_image(&video.path);
    let all = item
        .slides
        .iter()
        .all(|s| s.background.as_ref().is_some_and(|b| b.path == video.path));
    (once && all).then(|| video.path.clone())
}

impl SlideTiming {
    pub fn new(
        live: Entity<Live>,
        media: Entity<Media>,
        music: Entity<Music>,
        document: Entity<Document>,
        timecode: Entity<TimecodeClock>,
        cx: &mut Context<Self>,
    ) -> Self {
        let tick = cx.spawn(async move |this, cx| {
            loop {
                let Ok(busy) = this.update(cx, |this, cx| {
                    this.tick(cx);
                    this.run.is_some()
                }) else {
                    break;
                };
                let wait = if busy { TICK } else { REST };
                cx.background_executor().timer(wait).await;
            }
        });
        cx.observe(&live, |this, _, cx| this.look(cx)).detach();
        cx.subscribe(&timecode, |this, _, passed, cx| this.chase(*passed, cx))
            .detach();
        Self {
            live,
            media,
            music,
            document,
            timecode,
            run: None,
            seen: None,
            ready: false,
            drawn: Instant::now(),
            _tick: tick,
        }
    }

    /// What goes on with this item now.
    pub fn doing(&self, item: ItemId) -> Option<Doing> {
        let run = self.run.as_ref().filter(|r| r.item == item)?;
        Some(match run.mode {
            Mode::Record(_) if run.waits() => Doing::Waiting,
            Mode::Record(_) => Doing::Recording,
            Mode::Follow(_) => Doing::Following,
            Mode::LetGo => Doing::LetGo,
        })
    }

    /// Where the sound is, in milliseconds.
    pub fn place(&self, cx: &App) -> Option<u32> {
        let run = self.run.as_ref()?;
        Some(self.at(run, cx).unwrap_or(0))
    }

    /// What the times recorded so far are.
    pub fn recorded(&self, item: ItemId) -> Option<&[Mark]> {
        match self.run.as_ref().filter(|r| r.item == item) {
            Some(Run {
                mode: Mode::Record(marks),
                ..
            }) => Some(marks),
            _ => None,
        }
    }

    /// Where the clock of `run` is, or `None` when it doesn't go (yet, or
    /// any more).
    fn at(&self, run: &Run, cx: &App) -> Option<u32> {
        let place = match &run.clock {
            Clock::Time => Some(run.since.elapsed()),
            Clock::Timecode(from) => {
                let clock = self.timecode.read(cx);
                let heeded = clock.follows(cx) || matches!(run.mode, Mode::Record(_));
                let now = clock.place().filter(|_| heeded);
                let since = |now: u32| now.checked_sub((*from)?);
                now.and_then(since)
                    .map(|ms| Duration::from_millis(ms.into()))
            }
            Clock::Sound(path) => {
                let music = self.music.read(cx);
                let ours = music.song() == Some(path.as_str());
                ours.then(|| music.status().map(|s| s.at)).flatten()
            }
            Clock::Video(path) => {
                let video = self.media.read(cx).background_status(cx);
                video.filter(|v| &v.path == path).and_then(|v| v.at)
            }
        };
        place.map(|p| p.as_millis() as u32)
    }

    fn item(&self, id: ItemId, cx: &App) -> Option<(usize, Item)> {
        let snapshot = self.live.read(cx).snapshot();
        let items = &snapshot.presentation.as_ref()?.items;
        let at = items.iter().position(|i| i.id == id)?;
        Some((at, items[at].clone()))
    }

    /// Shows the item's first slide, starts its sound, and shows the others
    /// at their times.
    pub fn play(&mut self, id: ItemId, cx: &mut Context<Self>) {
        let Some((_, item)) = self.item(id, cx) else {
            return;
        };
        let marks = item.timing.as_ref().map_or(&[][..], |t| &t.marks);
        let (follow, Some(first)) = Follow::start(marks, 0) else {
            return;
        };
        self.start(id, first, Mode::Follow(follow), cx);
    }

    /// Whether `item` goes by the timecode.
    pub fn by_timecode(&self, item: &Item, cx: &App) -> bool {
        let has = item.timing.as_ref().is_some_and(|t| t.timecode.is_some());
        has && self.timecode.read(cx).setting(cx).on
    }

    /// The timecode went on: it may have come to an item.
    fn chase(&mut self, passed: Passed, cx: &mut Context<Self>) {
        if matches!(&self.run, Some(run) if matches!(run.mode, Mode::Record(_))) {
            return;
        }
        let found = {
            let snapshot = self.live.read(cx).snapshot();
            let Some(p) = snapshot.presentation.as_ref() else {
                return;
            };
            let begins = p.items.iter().map(|item| {
                let timing = item.timing.as_ref().filter(|_| !item.slides.is_empty())?;
                Some((timing.timecode?, timing.marks.last().map_or(0, |m| m.at_ms)))
            });
            let begins: Vec<_> = begins.collect();
            come_to(&begins, passed).map(|at| (at, p.items[at].id, p.items[at].timing.clone()))
        };
        let Some((at, id, Some(timing))) = found else {
            return;
        };
        let follows = |r: &Run| r.item == id && matches!(r.mode, Mode::Follow(_));
        if self.run.as_ref().is_some_and(follows) {
            return;
        }
        let since = passed.until.saturating_sub(timing.timecode.unwrap_or(0));
        let (follow, Some(slide)) = Follow::start(&timing.marks, since) else {
            return;
        };
        self.end(cx);
        self.run = Some(Run {
            item: id,
            clock: Clock::Timecode(timing.timecode),
            mode: Mode::Follow(follow),
            since: Instant::now(),
            began: true,
        });
        if self.seen != Some((id, slide)) {
            self.show(at, id, slide, cx);
        }
        cx.notify();
    }

    /// Shows the item's first slide, starts its sound, and keeps when the
    /// operator goes to each of the others.
    pub fn record(&mut self, id: ItemId, cx: &mut Context<Self>) {
        let first = Mark { at_ms: 0, slide: 0 };
        self.start(id, 0, Mode::Record(vec![first]), cx);
    }

    fn start(&mut self, id: ItemId, first: usize, mode: Mode, cx: &mut Context<Self>) {
        let Some((at, item)) = self.item(id, cx) else {
            return;
        };
        let up = self.seen == Some((id, first));
        let clock = match (sound_of(&item), video_of(&item)) {
            _ if self.by_timecode(&item, cx) => Clock::Timecode(self.timecode.read(cx).place()),
            (Some((path, by_slide)), _) => {
                // The slide plays its own sound when it comes on.
                if up || !by_slide {
                    self.music.update(cx, |m, cx| m.play_file(&path, cx));
                }
                Clock::Sound(path)
            }
            (None, Some(path)) => {
                if up {
                    self.media.update(cx, |m, cx| m.seek(0.0, cx));
                }
                Clock::Video(path)
            }
            (None, None) => Clock::Time,
        };
        self.run = Some(Run {
            item: id,
            clock,
            mode,
            since: Instant::now(),
            began: false,
        });
        if !up {
            self.show(at, id, first, cx);
        }
        cx.notify();
    }

    fn show(&mut self, item: usize, id: ItemId, slide: usize, cx: &mut Context<Self>) {
        self.seen = Some((id, slide));
        self.live
            .update(cx, |l, cx| l.show(Cursor::new(item, slide), cx));
    }

    /// Stops the sound, keeps what was recorded, and leaves the slides
    /// alone.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        let sound = matches!(&self.run, Some(r) if matches!(r.clock, Clock::Sound(_)));
        if sound {
            self.music.update(cx, |m, cx| m.stop(cx));
        }
        self.end(cx);
    }

    /// Goes on with the slide that belongs where the sound is.
    pub fn follow_again(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &self.run else { return };
        let (id, at_ms) = (run.item, self.at(run, cx).unwrap_or(0));
        let Some((at, item)) = self.item(id, cx) else {
            return;
        };
        let marks = item.timing.map(|t| t.marks).unwrap_or_default();
        let (follow, Some(slide)) = Follow::start(&marks, at_ms) else {
            return;
        };
        if let Some(run) = &mut self.run {
            run.mode = Mode::Follow(follow);
        }
        if self.seen != Some((id, slide)) {
            self.show(at, id, slide, cx);
        }
        cx.notify();
    }

    fn end(&mut self, cx: &mut Context<Self>) {
        let Some(run) = self.run.take() else { return };
        if let Mode::Record(marks) = run.mode
            && marks.len() > 1
            && let Some((_, item)) = self.item(run.item, cx)
        {
            let slides = item.slides.len();
            self.document.update(cx, |d, cx| {
                d.change_timing(run.item, cx, |t: &mut Timing| {
                    if let Clock::Timecode(from) = run.clock {
                        t.timecode = from;
                    }
                    t.marks = marks;
                    t.slides = slides;
                })
            });
        }
        cx.notify();
    }

    /// Another slide may have come on.
    fn look(&mut self, cx: &mut Context<Self>) {
        let now = shown(self.live.read(cx));
        if now == self.seen {
            return;
        }
        self.seen = now;
        let Some((id, slide)) = now.filter(|_| self.ready) else {
            return;
        };
        let place = self.place(cx);
        if let Some(run) = self.run.as_mut().filter(|r| r.item == id)
            && let waits = run.waits()
            && let Mode::Record(marks) = &mut run.mode
        {
            if waits {
                // The code begins with whatever slide is there then.
                *marks = vec![Mark { at_ms: 0, slide }];
                return;
            }
            marks.push(Mark {
                at_ms: place.unwrap_or(0),
                slide,
            });
            cx.notify();
            return;
        }
        // A click on the first slide doesn't start the song over.
        if self.run.as_ref().is_some_and(|r| r.item == id) {
            return;
        }
        let item = self.item(id, cx).map(|(_, item)| item);
        let auto = item
            .filter(|item| !self.by_timecode(item, cx))
            .and_then(|item| item.timing);
        if auto.is_some_and(|t| t.auto && t.marks.first().is_some_and(|m| m.slide == slide)) {
            self.play(id, cx);
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        self.ready = true;
        let code = self.timecode.read(cx).place();
        let Some(run) = &mut self.run else { return };
        if run.waits() {
            // Known a few pictures after it began, mostly on a whole second.
            let begun = code.map(|ms| {
                if ms % 1000 < 250 {
                    ms / 1000 * 1000
                } else {
                    ms
                }
            });
            run.clock = Clock::Timecode(begun);
        }
        let waits = run.waits();
        let Some(run) = &self.run else { return };
        let id = run.item;
        let place = self.at(run, cx);
        let late = run.began || run.since.elapsed() > GRACE;
        let paused = matches!(run.clock, Clock::Sound(_))
            && self.music.read(cx).status().is_some_and(|s| s.paused);
        // The sound is over or was changed, or the operator went on to
        // something else.
        let left = self.seen.is_some_and(|(item, _)| item != id);
        if left || (place.is_none() && late && !paused && !waits) {
            return self.end(cx);
        }
        let Some(at_ms) = place else { return };
        let Some((item_at, item)) = self.item(id, cx) else {
            return self.end(cx);
        };
        let marks = item.timing.map(|t| t.marks).unwrap_or_default();
        let on = self.seen.map(|(_, slide)| slide);
        let Some(run) = &mut self.run else { return };
        run.began = true;
        let mut show = None;
        if let Mode::Follow(follow) = &mut run.mode {
            match on.map_or(Do::LetGo, |on| follow.step(&marks, at_ms, on)) {
                Do::Wait => {}
                Do::Show(slide) => show = Some(slide),
                Do::LetGo => run.mode = Mode::LetGo,
            }
        }
        let over = marks.last().is_none_or(|m| m.at_ms <= at_ms);
        let by_time = matches!(run.clock, Clock::Time) && !matches!(run.mode, Mode::Record(_));
        if let Some(slide) = show {
            self.show(item_at, id, slide, cx);
        }
        if by_time && over {
            return self.end(cx);
        }
        if show.is_some() || self.drawn.elapsed() >= REDRAW {
            self.drawn = Instant::now();
            cx.notify();
        }
    }
}
