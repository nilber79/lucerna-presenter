//! The operator's actions (lists of steps): kept in the settings, run with core's
//! `SequenceRun`, and carried out on the show, the media and the timers.

use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, Instant},
};

use gpui::{Context, Entity, Task};
use lucerna_core::{
    Command, Cursor, Item, ItemId, ItemKind, MediaRef, OverlayKind, Reach, RunState, Sequence,
    SequenceRun, Step, Stop, Trigger, next_stop,
};
use lucerna_storage::settings::{EventSetting, SequenceSetting, StepSetting, TriggerSetting};

use crate::{
    document::Document,
    equipment::Equipment,
    live::Live,
    media::Media,
    music::Music,
    outputs::{Outputs, Status},
    settings::AppSettings,
    timers::Timers,
};

/// How often running sequences move on.
const TICK: Duration = Duration::from_millis(100);

/// The parts of the app that steps act on.
pub struct Doers {
    pub live: Entity<Live>,
    pub media: Entity<Media>,
    pub timers: Entity<Timers>,
    pub settings: Entity<AppSettings>,
    pub music: Entity<Music>,
    pub outputs: Entity<Outputs>,
    pub document: Entity<Document>,
    pub equipment: Entity<Equipment>,
}

/// An action or a playlist in the run of show, as a place to be at.
struct Place {
    item: ItemId,
    /// The slide on the screens then.
    after: Cursor,
    /// [`Live::shows`] then: a click on a slide leaves the place.
    shows: u64,
}

/// All sequences and the ones running.
pub struct Sequences {
    live: Entity<Live>,
    media: Entity<Media>,
    timers: Entity<Timers>,
    settings: Entity<AppSettings>,
    music: Entity<Music>,
    outputs: Entity<Outputs>,
    document: Entity<Document>,
    equipment: Entity<Equipment>,
    list: Vec<Sequence>,
    runs: HashMap<u32, SequenceRun>,
    /// What came of each sequence's last run or step, to show beside it.
    outcomes: HashMap<u32, String>,
    /// The action or playlist in the run of show that Next got to last.
    place: Option<Place>,
    /// The action whose step is being carried out.
    stepping: Option<u32>,
    /// The slide on screen when last looked at, and since when.
    shown: Option<(Option<u64>, Cursor)>,
    shown_at: Instant,
    /// [`Live::shows`] when last looked at.
    shows: u64,
    /// Waits to go to the next slide.
    next_slide: Option<Task<()>>,
    /// Whether its "next slide after" has been done.
    advanced: bool,
    /// When the clock was last looked at.
    looked: Option<jiff::civil::DateTime>,
    clock: Instant,
    _tick: Task<()>,
}

impl Sequences {
    /// Reads the sequences from the settings.
    pub fn new(parts: Doers, cx: &mut Context<Self>) -> Self {
        let Doers {
            live,
            media,
            timers,
            settings,
            music,
            outputs,
            document,
            equipment,
        } = parts;
        let list = settings
            .read(cx)
            .get()
            .sequences
            .iter()
            .map(from_setting)
            .collect();
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        });
        // At once, so a slide's sound starts with it. Until the first look
        // around, what is on the screens may be from before a crash.
        cx.observe(&live, |this, live, cx| {
            if live.update(cx, |l, _| l.take_wants_next()) {
                this.next(cx);
            }
            if this.looked.is_some() {
                this.watch_slide(cx);
            }
        })
        .detach();
        Self {
            live,
            media,
            timers,
            settings,
            music,
            outputs,
            document,
            equipment,
            list,
            runs: HashMap::new(),
            outcomes: HashMap::new(),
            place: None,
            stepping: None,
            shown: None,
            shown_at: Instant::now(),
            shows: 0,
            next_slide: None,
            advanced: false,
            looked: None,
            clock: Instant::now(),
            _tick: tick,
        }
    }

    fn now_ms(&self) -> i64 {
        self.clock.elapsed().as_millis() as i64
    }

    /// Reads the sequences from the settings again, after something else
    /// changed them there.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx).get();
        self.list = settings.sequences.iter().map(from_setting).collect();
        cx.notify();
    }

    /// The sequences.
    pub fn list(&self) -> &[Sequence] {
        &self.list
    }

    /// A sequence's run, while it runs.
    pub fn run_of(&self, id: u32) -> Option<&SequenceRun> {
        self.runs.get(&id)
    }

    /// What came of the last run, or why a step could do nothing.
    pub fn outcome(&self, id: u32) -> Option<&str> {
        self.outcomes.get(&id).map(String::as_str)
    }

    /// Milliseconds left of a timed wait, if the sequence is in one.
    pub fn wait_left_ms(&self, id: u32) -> Option<i64> {
        match self.runs.get(&id)?.state() {
            lucerna_core::RunState::WaitingUntil(until) => Some((until - self.now_ms()).max(0)),
            _ => None,
        }
    }

    /// Runs a sequence from its first step (starting over if it runs).
    pub fn run(&mut self, id: u32, cx: &mut Context<Self>) {
        self.runs.insert(id, SequenceRun::start());
        self.outcomes.remove(&id);
        self.advance(cx);
        cx.notify();
    }

    /// The row of the action or playlist where the operator is, if Next got
    /// to one since the last slide.
    pub fn at_row(&self, cx: &gpui::App) -> Option<usize> {
        let place = self.place.as_ref()?;
        let live = self.live.read(cx);
        let snapshot = live.snapshot();
        if snapshot.cursor != Some(place.after) || live.shows() != place.shows {
            return None;
        }
        let presentation = snapshot.presentation.as_ref()?;
        presentation.items.iter().position(|i| i.id == place.item)
    }

    /// What Next gets to, when that is an action or a playlist.
    pub fn next_row(&self, cx: &gpui::App) -> Option<usize> {
        let snapshot = self.live.read(cx).snapshot();
        if snapshot.aside.is_some() {
            return None;
        }
        let presentation = snapshot.presentation.as_ref()?;
        match next_stop(presentation, snapshot.cursor?, self.at_row(cx))? {
            Stop::Row(row) => Some(row),
            Stop::Slide => None,
        }
    }

    /// Goes to what comes next in the run of show: the next slide, or an
    /// action or a playlist, which it runs.
    pub fn next(&mut self, cx: &mut Context<Self>) {
        let mut started = false;
        // An action that waits for the operator goes on first, also when it
        // went back to a slide before it.
        for row in [self.at_row(cx), self.next_row(cx)].into_iter().flatten() {
            if let Some(ItemKind::Action(id)) = self.kind_of(row, cx)
                && self.state_of(id) == Some(RunState::WaitingForGo)
                && self.stepping != Some(id)
            {
                self.go(id, cx);
                return;
            }
        }
        while let Some(row) = self.next_row(cx) {
            let snapshot = self.live.read(cx).snapshot();
            let (Some(after), Some(presentation)) = (snapshot.cursor, &snapshot.presentation)
            else {
                return;
            };
            let Item {
                id, kind, reach, ..
            } = presentation.items[row];
            let shows = self.live.read(cx).shows();
            // Before it runs: a step of it can be "Next slide".
            self.place = Some(Place {
                item: id,
                after,
                shows,
            });
            started = true;
            let running = match kind {
                ItemKind::Action(id) => self.stepping == Some(id) || self.state_of(id).is_some(),
                _ => false,
            };
            match kind {
                // Its own "Next slide" goes on after it, and doesn't start
                // it over.
                _ if running => {}
                ItemKind::Action(id) => self.run(id, cx),
                ItemKind::Playlist(id) => {
                    let problem = play_playlist(id, &self.media, &self.music, &self.settings, cx);
                    if let Some(problem) = problem {
                        self.document.update(cx, |d, cx| d.tell(problem, cx));
                    }
                }
                _ => {}
            }
            cx.notify();
            // Going on, unless it went somewhere itself.
            if !running && (reach != Reach::RunOn || self.at_row(cx) != Some(row)) {
                return;
            }
        }
        let more = {
            let snapshot = self.live.read(cx).snapshot();
            snapshot.next_cursor().is_some()
        };
        // At the end, the last action keeps its place.
        if more || !started {
            if more {
                self.place = None;
            }
            self.live.update(cx, |l, cx| l.apply(Command::Next, cx));
        }
        cx.notify();
    }

    /// Goes back: from an action to the slide before it, which is still up,
    /// or to the slide before.
    pub fn previous(&mut self, cx: &mut Context<Self>) {
        if self.at_row(cx).is_some() && self.live.read(cx).snapshot().aside.is_none() {
            self.place = None;
            cx.notify();
            return;
        }
        self.live.update(cx, |l, cx| l.apply(Command::Previous, cx));
    }

    fn state_of(&self, id: u32) -> Option<RunState> {
        self.runs.get(&id).map(|r| r.state())
    }

    fn kind_of(&self, row: usize, cx: &gpui::App) -> Option<ItemKind> {
        let snapshot = self.live.read(cx).snapshot();
        Some(snapshot.presentation.as_ref()?.items.get(row)?.kind)
    }

    /// Lets a waiting sequence carry on.
    pub fn go(&mut self, id: u32, cx: &mut Context<Self>) {
        if let Some(run) = self.runs.get_mut(&id) {
            run.go();
        }
        self.advance(cx);
        cx.notify();
    }

    /// Stops every running sequence where it is.
    fn stop_all(&mut self) {
        self.runs.clear();
    }

    /// Clears every screen and stops the music. Running sequences stop too:
    /// one halfway would put things back.
    pub fn clear_everything(&mut self, cx: &mut Context<Self>) {
        self.stop_all();
        self.carry_out(Step::ClearAll, cx);
        cx.notify();
    }

    /// Stops a sequence where it is.
    pub fn stop(&mut self, id: u32, cx: &mut Context<Self>) {
        self.runs.remove(&id);
        cx.notify();
    }

    /// Runs one step on its own, if the sequence allows it.
    pub fn run_step(&mut self, id: u32, index: usize, cx: &mut Context<Self>) {
        let Some(sequence) = self.list.iter().find(|s| s.id == id) else {
            return;
        };
        if !lucerna_core::may_run_alone(sequence, index) {
            return;
        }
        let step = sequence.steps[index].clone();
        let outcome = self
            .carry_out(step, cx)
            .unwrap_or_else(|| format!("Step {} ran", index + 1));
        self.outcomes.insert(id, outcome);
        cx.notify();
    }

    /// After a crash: what is on the screens was there before, and the app
    /// didn't just start, so neither runs anything.
    pub fn carry_on(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.live.read(cx).snapshot();
        self.shown = shown_slide(&snapshot);
        self.shows = self.live.read(cx).shows();
        self.shown_at = Instant::now();
        self.looked = Some(jiff::Zoned::now().datetime());
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        self.watch(cx);
        self.advance(cx);
    }

    /// Moves the running actions on.
    fn advance(&mut self, cx: &mut Context<Self>) {
        if self.runs.is_empty() {
            return;
        }
        let now = self.now_ms();
        let mut due = Vec::new();
        let mut changed = false;
        for sequence in &self.list {
            if let Some(run) = self.runs.get_mut(&sequence.id) {
                let before = run.clone();
                due.extend(
                    run.poll(sequence, now)
                        .into_iter()
                        .map(|s| (sequence.id, s)),
                );
                if run.is_done() {
                    self.outcomes.insert(sequence.id, "Finished".into());
                }
                changed |= *run != before;
            }
        }
        self.runs.retain(|_, run| !run.is_done());
        for (id, step) in due {
            self.stepping = Some(id);
            let problem = self.carry_out(step, cx);
            self.stepping = None;
            if let Some(problem) = problem {
                self.outcomes.insert(id, problem);
            }
        }
        // Redraw while a timed wait counts down.
        if changed
            || self
                .runs
                .values()
                .any(|r| matches!(r.state(), lucerna_core::RunState::WaitingUntil(_)))
        {
            cx.notify();
        }
    }

    /// Does a step. Returns why, if it could do nothing.
    pub(crate) fn carry_out(&mut self, step: Step, cx: &mut Context<Self>) -> Option<String> {
        match step {
            Step::ShowSlide { item, slide } => return self.show(item, slide, cx),
            Step::ShowRow { row, slide } => {
                let found = self
                    .document
                    .read(cx)
                    .presentation()
                    .items
                    .iter()
                    .position(|i| i.name.eq_ignore_ascii_case(row.trim()));
                return match found {
                    Some(item) => self.show(item, slide, cx),
                    None => Some(format!("This run of show has no \u{201c}{row}\u{201d}")),
                };
            }
            Step::OpenShow(path) => {
                let path = Path::new(&path);
                if !path.is_file() {
                    return Some("That run of show is gone".into());
                }
                self.document.update(cx, |d, cx| {
                    if d.path() != Some(path) || d.is_closed() {
                        d.open(path, cx);
                    }
                });
            }
            Step::StartShow(path) => {
                if let Some(problem) = self.carry_out(Step::OpenShow(path), cx) {
                    return Some(problem);
                }
                let items = &self.document.read(cx).presentation().items;
                return match items.iter().position(|i| !i.slides.is_empty()) {
                    Some(first) => self.show(first, 0, cx),
                    None => Some("That run of show has no slides".into()),
                };
            }
            Step::ShowPresentation(path) => {
                let path = Path::new(&path);
                let at = self.document.update(cx, |d, cx| {
                    let known = d.library().iter().find(|e| e.path == path);
                    let there = known.map(|e| e.library_id.clone()).and_then(|id| {
                        let items = &d.presentation().items;
                        items
                            .iter()
                            .position(|i| i.library_id.as_ref() == Some(&id))
                    });
                    there.or_else(|| d.add_from_library(None, path, cx))
                });
                return match at {
                    Some(at) => self.show(at, 0, cx),
                    None => Some("That presentation is gone".into()),
                };
            }
            Step::ShowPassage(reference) => {
                return crate::scripture::show(&self.document, &self.live, &reference, false, cx)
                    .err();
            }
            Step::Next => {
                let up = self.live.read(cx).snapshot();
                if up.is_live() || up.aside.is_some() {
                    self.next(cx)
                } else {
                    self.live.update(cx, |l, cx| l.take(cx))
                }
            }
            Step::Previous => self.previous(cx),
            Step::ClearSlide => self
                .live
                .update(cx, |l, cx| l.apply(Command::ClearSlide, cx)),
            Step::ClearBackground | Step::StopLoop => self
                .live
                .update(cx, |l, cx| l.apply(Command::SetBackground(None), cx)),
            Step::ClearAll => {
                self.timers.update(cx, |t, cx| t.clear_screen(cx));
                self.music.update(cx, |m, cx| m.stop(cx));
                self.live.update(cx, |l, cx| l.apply(Command::ClearAll, cx));
            }
            Step::Black(on) => self
                .live
                .update(cx, |l, cx| l.apply(Command::Blank(on), cx)),
            Step::StartLoop(folder) => {
                let path = Path::new(&folder);
                let files = crate::media_library::list_media(path);
                let name = path
                    .file_name()
                    .map_or_else(|| folder.clone(), |n| n.to_string_lossy().into_owned());
                if files.is_empty() {
                    return Some(if folder.is_empty() {
                        "No folder chosen".into()
                    } else {
                        format!("Nothing to play in {name}")
                    });
                }
                self.media
                    .update(cx, |m, cx| m.play_folder(name, files, cx));
            }
            Step::PlayBackground(path) => {
                if path.is_empty() {
                    return Some("No file chosen".into());
                }
                self.media.update(cx, |m, cx| {
                    m.set_background(Some(MediaRef::looping(path)), cx)
                });
                return self.media.read(cx).last_error();
            }
            Step::PlayPlaylist(id) => {
                return play_playlist(id, &self.media, &self.music, &self.settings, cx);
            }
            Step::PauseBackground => self.media.update(cx, |m, cx| m.toggle_pause(cx)),
            Step::PlaySound(path) => {
                if path.is_empty() {
                    return Some("No file chosen".into());
                }
                self.music.update(cx, |m, cx| m.play_file(&path, cx));
                return self.music.read(cx).last_error().map(str::to_string);
            }
            Step::PauseMusic => self.music.update(cx, |m, cx| m.toggle_pause(cx)),
            Step::NextSong => self.music.update(cx, |m, cx| m.next(cx)),
            Step::StopMusic => self.music.update(cx, |m, cx| m.stop(cx)),
            Step::SetFader(strip, db) => {
                let volume = if db <= -60 {
                    0.0
                } else {
                    10f64.powf(f64::from(db) / 60.0)
                };
                self.with_strip(&strip, move |v, _| *v = volume, cx);
            }
            Step::Mute(strip, on) => self.with_strip(&strip, move |_, m| *m = on, cx),
            Step::StartTimer(id) => self.timers.update(cx, |t, cx| t.restart(id, cx)),
            Step::PauseTimer(id) => self.timers.update(cx, |t, cx| t.toggle_run(id, cx)),
            Step::ResetTimer(id) => self.timers.update(cx, |t, cx| t.reset(id, cx)),
            Step::TimerOnScreen(id, on) => self.timers.update(cx, |t, cx| t.set_screen(id, on, cx)),
            Step::ShowMessage(id) => {
                return crate::messages::show(
                    &self.live,
                    &self.settings,
                    OverlayKind::Message,
                    id,
                    cx,
                );
            }
            Step::HideMessages => self.live.update(cx, |l, cx| {
                l.apply(Command::ClearOverlays(OverlayKind::Message), cx)
            }),
            Step::OverlayOn(id, true) => {
                return crate::messages::show(
                    &self.live,
                    &self.settings,
                    OverlayKind::Design,
                    id,
                    cx,
                );
            }
            Step::OverlayOn(id, false) => {
                crate::messages::hide(&self.live, OverlayKind::Design, id, cx)
            }
            Step::HideOverlays => self.live.update(cx, |l, cx| {
                l.apply(Command::ClearOverlays(OverlayKind::Design), cx)
            }),
            Step::OutputOn(id, on) => {
                let status = self
                    .outputs
                    .read(cx)
                    .list()
                    .into_iter()
                    .find(|o| o.id == id)
                    .map(|o| (o.status == Status::Off, o.target.is_some()));
                match status {
                    None => return Some("That output was deleted".into()),
                    Some((_, false)) if on => {
                        return Some("That output has no display chosen".into());
                    }
                    Some((off, _)) if off == on => {
                        self.outputs.update(cx, |o, cx| o.toggle(id, cx))
                    }
                    _ => {}
                }
            }
            Step::SetLayout(id, layout) => {
                if !self.outputs.read(cx).list().iter().any(|o| o.id == id) {
                    return Some("That output was deleted".into());
                }
                if !crate::layouts::all(cx).iter().any(|l| l.id == layout) {
                    return Some("That layout was deleted".into());
                }
                self.outputs
                    .update(cx, |o, cx| o.set_layout(id, &layout, cx));
            }
            Step::UseLook(id) => {
                let look = self
                    .settings
                    .read(cx)
                    .get()
                    .looks
                    .iter()
                    .find(|l| l.id == id)
                    .cloned();
                match look {
                    Some(look) => self.outputs.update(cx, |o, cx| o.use_look(&look, cx)),
                    None => return Some("That look was deleted".into()),
                }
            }
            Step::SendCommand(id) => {
                return self.equipment.update(cx, |e, cx| e.send(id, cx));
            }
            Step::TvOn(id, on) => {
                return self.equipment.update(cx, |e, cx| e.turn(id, on, cx));
            }
            Step::TvInput(id, hdmi) => {
                return self.equipment.update(cx, |e, cx| e.set_input(id, hdmi, cx));
            }
            Step::RunAction(id) => {
                // An action running itself, or two running each other,
                // would never stop: one that is running isn't started again.
                if self.runs.contains_key(&id) {
                    return Some("That action is already running".into());
                }
                self.runs.insert(id, SequenceRun::start());
            }
            Step::SetVariable(name, value) => {
                crate::variables::set(&self.live, &self.settings, &name, &value, cx)
            }
            Step::Wait(_) | Step::WaitForGo => {}
        }
        None
    }

    fn show(&mut self, item: usize, slide: usize, cx: &mut Context<Self>) -> Option<String> {
        self.live.update(cx, |l, cx| {
            l.show(Cursor::new(item, slide), cx);
            l.last_error()
                .map(|problem| format!("Could not show a slide: {problem}"))
        })
    }

    /// Changes a strip's volume and mute, by its name in the settings.
    fn with_strip(
        &mut self,
        strip: &str,
        change: impl FnOnce(&mut f64, &mut bool),
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| match strip {
                    "video" => change(&mut s.strips.video.volume, &mut s.strips.video.muted),
                    "music" => change(&mut s.strips.audio.volume, &mut s.strips.audio.muted),
                    "web" => change(&mut s.strips.web.volume, &mut s.strips.web.muted),
                    _ => change(&mut s.volume, &mut s.muted),
                },
                cx,
            )
        });
    }

    /// Runs what the slide asks for when it comes on the screens: its action
    /// and sound, then the timer to the next one. A slide that was cleared
    /// and is shown again starts over.
    fn watch_slide(&mut self, cx: &mut Context<Self>) {
        let (snapshot, shows) = {
            let live = self.live.read(cx);
            (live.snapshot(), live.shows())
        };
        let clicked = shows != self.shows;
        self.shows = shows;
        let shown = shown_slide(&snapshot);
        let cue = shown
            .and(snapshot.current_slide())
            .map(|s| s.cue.clone())
            .unwrap_or_default();
        if shown != self.shown {
            self.shown = shown;
            self.shown_at = Instant::now();
            self.advanced = false;
            // Waits for exactly this long, not for the next look around.
            self.next_slide = cue.next_after_ms.map(|ms| {
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(u64::from(ms)))
                        .await;
                    let _ = this.update(cx, |this, cx| this.watch_slide(cx));
                })
            });
            if let Some(sound) = &cue.audio {
                self.music.update(cx, |m, cx| m.play_file(sound, cx));
            }
            if let Some(action) = cue.action {
                self.run(action, cx);
            }
        } else if clicked && !self.music.read(cx).active() {
            // The slide on screen, clicked again: its sound is over, or was
            // chosen while the slide was up already.
            if let Some(sound) = &cue.audio {
                self.music.update(cx, |m, cx| m.play_file(sound, cx));
            }
        }
        let ended = self.music.update(cx, |m, _| m.take_ended_files());
        let sound_over = cue.next_after_sound && cue.audio.is_some_and(|a| ended.contains(&a));
        let time_over = cue
            .next_after_ms
            .is_some_and(|ms| self.shown_at.elapsed() >= Duration::from_millis(u64::from(ms)));
        if !self.advanced && (sound_over || time_over) {
            self.advanced = true;
            self.next(cx);
        }
    }

    /// Runs what each slide asks for when it goes live, and the actions
    /// whose time, timer, playlist or video has come.
    fn watch(&mut self, cx: &mut Context<Self>) {
        self.watch_slide(cx);
        let mut due = Vec::new();
        let now = jiff::Zoned::now().datetime();
        let last = self.looked.replace(now);
        let timers = self.timers.update(cx, |t, _| t.take_ended());
        let mut playlists = self.media.update(cx, |m, _| m.take_ended_playlists());
        playlists.extend(self.music.update(cx, |m, _| m.take_ended()));
        let files = self.media.update(cx, |m, _| m.take_ended_files());
        for sequence in &self.list {
            let runs = sequence.triggers.iter().any(|t| match t {
                Trigger::TimerEnds(id) => timers.contains(id),
                Trigger::PlaylistEnds(id) => playlists.contains(id),
                Trigger::VideoEnds(path) => files.contains(path),
                Trigger::AppStarts => last.is_none(),
            });
            if runs {
                due.push(sequence.id);
            }
        }
        for id in due {
            self.run(id, cx);
        }
        if let Some(last) = last {
            let events: Vec<EventSetting> = self
                .settings
                .read(cx)
                .get()
                .events
                .iter()
                .filter(|e| crate::calendar::due(e, last, now))
                .cloned()
                .collect();
            for event in events {
                self.run_event(&event, cx);
            }
        }
    }

    /// Does what a calendar event does, now.
    pub fn run_event(&mut self, event: &EventSetting, cx: &mut Context<Self>) {
        let problems: Vec<String> = event
            .steps
            .iter()
            .filter_map(to_step)
            .filter_map(|step| self.carry_out(step, cx))
            .collect();
        let told = if problems.is_empty() {
            format!("The calendar ran {}", event.name)
        } else {
            format!("{}: {}", event.name, problems.join(". "))
        };
        self.document.update(cx, |d, cx| d.tell(told, cx));
        cx.notify();
    }

    /// Adds an empty sequence and returns its id.
    pub fn add(&mut self, cx: &mut Context<Self>) -> u32 {
        let id = self.list.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        self.list.push(Sequence {
            id,
            name: "New action".into(),
            in_order: false,
            steps: Vec::new(),
            triggers: Vec::new(),
            hidden: false,
        });
        self.save(cx);
        id
    }

    /// Makes a copy of an action and returns its id. The copy doesn't run
    /// by itself, so nothing happens twice.
    pub fn copy(&mut self, id: u32, cx: &mut Context<Self>) -> Option<u32> {
        let mut copy = self.list.iter().find(|s| s.id == id)?.clone();
        copy.id = self.add(cx);
        copy.name = format!("{} copy", copy.name);
        copy.triggers.clear();
        let new = copy.id;
        self.edit(new, |s| *s = copy, cx);
        Some(new)
    }

    /// Changes a sequence: its steps, name or in-order switch. A running
    /// sequence stops, since its steps may have moved.
    pub fn edit(&mut self, id: u32, change: impl FnOnce(&mut Sequence), cx: &mut Context<Self>) {
        if let Some(sequence) = self.list.iter_mut().find(|s| s.id == id) {
            change(sequence);
        }
        self.runs.remove(&id);
        self.outcomes.remove(&id);
        self.save(cx);
    }

    /// The steps that name a layout follow its new id.
    pub fn layout_renamed(&mut self, from: &str, to: &str, cx: &mut Context<Self>) {
        for step in self.list.iter_mut().flat_map(|s| &mut s.steps) {
            if let Step::SetLayout(_, layout) = step
                && layout == from
            {
                *layout = to.to_string();
            }
        }
        self.save(cx);
    }

    /// Puts a sequence elsewhere in the list.
    pub fn move_to(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        crate::arrange::reorder(&mut self.list, from, to);
        self.save(cx);
    }

    /// Deletes a sequence.
    pub fn remove(&mut self, id: u32, cx: &mut Context<Self>) {
        self.list.retain(|s| s.id != id);
        self.runs.remove(&id);
        self.save(cx);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let list: Vec<SequenceSetting> = self.list.iter().map(to_setting).collect();
        self.settings
            .update(cx, |s, cx| s.update(|s| s.sequences = list, cx));
        cx.notify();
    }
}

/// The slide on the screens, if it isn't cleared, and whose it is.
fn shown_slide(snapshot: &lucerna_core::LiveSnapshot) -> Option<(Option<u64>, Cursor)> {
    let cursor = snapshot.shown_cursor().filter(|_| snapshot.shows_slide())?;
    Some((snapshot.presentation.as_ref().map(|p| p.id.0), cursor))
}

/// Plays the playlist with this id: music on the music layer, videos and
/// pictures on the background layer. Returns why, if it could not.
pub fn play_playlist(
    id: u32,
    media: &Entity<Media>,
    music: &Entity<Music>,
    settings: &Entity<AppSettings>,
    cx: &mut gpui::App,
) -> Option<String> {
    let Some(playlist) = settings
        .read(cx)
        .get()
        .playlists
        .iter()
        .find(|p| p.id == id)
        .cloned()
    else {
        return Some("That playlist was deleted".into());
    };
    if playlist.items.is_empty() {
        return Some(format!("{} is empty", playlist.name));
    }
    if crate::music::is_music(&playlist) {
        music.update(cx, |m, cx| m.play_list(&playlist, cx));
        music.read(cx).last_error().map(str::to_string)
    } else {
        media.update(cx, |m, cx| m.play_list(&playlist, None, cx));
        media.read(cx).last_error()
    }
}

/// A step as the settings keep it.
pub(crate) fn to_step_setting(s: &Step) -> StepSetting {
    let step = |kind: &str, a: u64, b: u64, text: &str| StepSetting {
        kind: kind.into(),
        a,
        b,
        text: text.into(),
        value: String::new(),
    };
    match s {
        Step::ShowSlide { item, slide } => step("show_slide", *item as u64, *slide as u64, ""),
        Step::ShowRow { row, slide } => step("show_row", 0, *slide as u64, row),
        Step::OpenShow(path) => step("open_show", 0, 0, path),
        Step::StartShow(path) => step("start_show", 0, 0, path),
        Step::ShowPresentation(path) => step("show_presentation", 0, 0, path),
        Step::ShowPassage(reference) => step("show_passage", 0, 0, reference),
        Step::Previous => step("previous", 0, 0, ""),
        Step::PlayBackground(path) => step("play_background", 0, 0, path),
        Step::PlayPlaylist(id) => step("play_playlist", u64::from(*id), 0, ""),
        Step::PauseBackground => step("pause_background", 0, 0, ""),
        Step::PlaySound(path) => step("play_sound", 0, 0, path),
        Step::PauseMusic => step("pause_music", 0, 0, ""),
        Step::NextSong => step("next_song", 0, 0, ""),
        Step::StopMusic => step("stop_music", 0, 0, ""),
        // Kept from 0 up: 0 is -60 dB.
        Step::SetFader(strip, db) => step("set_fader", (*db + 60).max(0) as u64, 0, strip),
        Step::Mute(strip, on) => step("mute", u64::from(*on), 0, strip),
        Step::PauseTimer(id) => step("pause_timer", u64::from(*id), 0, ""),
        Step::ResetTimer(id) => step("reset_timer", u64::from(*id), 0, ""),
        Step::ShowMessage(id) => step("show_message", u64::from(*id), 0, ""),
        Step::HideMessages => step("hide_messages", 0, 0, ""),
        Step::OverlayOn(id, on) => step("overlay_on", u64::from(*id), u64::from(*on), ""),
        Step::HideOverlays => step("hide_overlays", 0, 0, ""),
        Step::OutputOn(id, on) => step("output_on", u64::from(*id), u64::from(*on), ""),
        Step::SetLayout(id, layout) => step("set_layout", u64::from(*id), 0, layout),
        Step::UseLook(id) => step("use_look", u64::from(*id), 0, ""),
        Step::SendCommand(id) => step("send_command", u64::from(*id), 0, ""),
        Step::TvOn(id, on) => step("tv_on", u64::from(*id), u64::from(*on), ""),
        Step::TvInput(id, hdmi) => step("tv_input", u64::from(*id), u64::from(*hdmi), ""),
        Step::RunAction(id) => step("run_action", u64::from(*id), 0, ""),
        Step::Next => step("next", 0, 0, ""),
        Step::ClearSlide => step("clear_slide", 0, 0, ""),
        Step::ClearBackground => step("clear_background", 0, 0, ""),
        Step::ClearAll => step("clear_all", 0, 0, ""),
        Step::Black(on) => step("black", u64::from(*on), 0, ""),
        Step::StartLoop(folder) => step("start_loop", 0, 0, folder),
        Step::StopLoop => step("stop_loop", 0, 0, ""),
        Step::StartTimer(id) => step("start_timer", u64::from(*id), 0, ""),
        Step::TimerOnScreen(id, on) => step("timer_on_screen", u64::from(*id), u64::from(*on), ""),
        Step::SetVariable(name, value) => StepSetting {
            value: value.clone(),
            ..step("set_variable", 0, 0, name)
        },
        Step::Wait(seconds) => step("wait", u64::from(*seconds), 0, ""),
        Step::WaitForGo => step("wait_for_go", 0, 0, ""),
    }
}

fn to_setting(sequence: &Sequence) -> SequenceSetting {
    SequenceSetting {
        id: sequence.id,
        name: sequence.name.clone(),
        in_order: sequence.in_order,
        hidden: sequence.hidden,
        steps: sequence.steps.iter().map(to_step_setting).collect(),
        triggers: sequence
            .triggers
            .iter()
            .map(|t| {
                let trigger = |kind: &str, a: u64, b: u64, text: &str| TriggerSetting {
                    kind: kind.into(),
                    a,
                    b,
                    text: text.into(),
                };
                match t {
                    Trigger::TimerEnds(id) => trigger("timer", u64::from(*id), 0, ""),
                    Trigger::PlaylistEnds(id) => trigger("playlist", u64::from(*id), 0, ""),
                    Trigger::VideoEnds(path) => trigger("video", 0, 0, path),
                    Trigger::AppStarts => trigger("start", 0, 0, ""),
                }
            })
            .collect(),
    }
}

/// `None` for a step a newer version added.
pub(crate) fn to_step(s: &StepSetting) -> Option<Step> {
    Some(match s.kind.as_str() {
        "show_slide" => Step::ShowSlide {
            item: s.a as usize,
            slide: s.b as usize,
        },
        "show_row" => Step::ShowRow {
            row: s.text.clone(),
            slide: s.b as usize,
        },
        "open_show" => Step::OpenShow(s.text.clone()),
        "start_show" => Step::StartShow(s.text.clone()),
        "show_passage" => Step::ShowPassage(s.text.clone()),
        "show_presentation" => Step::ShowPresentation(s.text.clone()),
        "previous" => Step::Previous,
        "play_background" => Step::PlayBackground(s.text.clone()),
        "play_playlist" => Step::PlayPlaylist(s.a as u32),
        "pause_background" => Step::PauseBackground,
        "play_sound" => Step::PlaySound(s.text.clone()),
        "pause_music" => Step::PauseMusic,
        "next_song" => Step::NextSong,
        "stop_music" => Step::StopMusic,
        "set_fader" => Step::SetFader(s.text.clone(), (s.a as i32).min(70) - 60),
        "mute" => Step::Mute(s.text.clone(), s.a != 0),
        "pause_timer" => Step::PauseTimer(s.a as u32),
        "reset_timer" => Step::ResetTimer(s.a as u32),
        "show_message" => Step::ShowMessage(s.a as u32),
        "hide_messages" => Step::HideMessages,
        "overlay_on" => Step::OverlayOn(s.a as u32, s.b != 0),
        "hide_overlays" => Step::HideOverlays,
        "output_on" => Step::OutputOn(s.a as u32, s.b != 0),
        "send_command" => Step::SendCommand(s.a as u32),
        "tv_on" => Step::TvOn(s.a as u32, s.b != 0),
        "tv_input" => Step::TvInput(s.a as u32, s.b as u8),
        "set_layout" => Step::SetLayout(s.a as u32, s.text.clone()),
        "use_look" => Step::UseLook(s.a as u32),
        "run_action" => Step::RunAction(s.a as u32),
        "next" => Step::Next,
        "clear_slide" => Step::ClearSlide,
        "clear_background" => Step::ClearBackground,
        "clear_all" => Step::ClearAll,
        "black" => Step::Black(s.a != 0),
        "start_loop" => Step::StartLoop(s.text.clone()),
        "stop_loop" => Step::StopLoop,
        "start_timer" => Step::StartTimer(s.a as u32),
        "timer_on_screen" => Step::TimerOnScreen(s.a as u32, s.b != 0),
        "set_variable" => Step::SetVariable(s.text.clone(), s.value.clone()),
        "wait" => Step::Wait(s.a as u32),
        "wait_for_go" => Step::WaitForGo,
        _ => return None,
    })
}

fn from_setting(setting: &SequenceSetting) -> Sequence {
    Sequence {
        id: setting.id,
        name: setting.name.clone(),
        in_order: setting.in_order,
        steps: setting.steps.iter().filter_map(to_step).collect(),
        hidden: setting.hidden,
        triggers: setting
            .triggers
            .iter()
            .filter_map(|t| {
                Some(match t.kind.as_str() {
                    "timer" => Trigger::TimerEnds(t.a as u32),
                    "playlist" => Trigger::PlaylistEnds(t.a as u32),
                    "video" => Trigger::VideoEnds(t.text.clone()),
                    "start" => Trigger::AppStarts,
                    _ => return None,
                })
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_survive_the_settings_file() {
        let sequence = Sequence {
            id: 4,
            name: "Start".into(),
            in_order: true,
            hidden: true,
            steps: vec![
                Step::StopLoop,
                Step::StartLoop("/media/lobby".into()),
                Step::Wait(3),
                Step::ShowSlide { item: 2, slide: 1 },
                Step::Black(true),
                Step::TimerOnScreen(7, true),
                Step::SetVariable("Speaker".into(), "Pastor Ann".into()),
                Step::StartTimer(7),
                Step::OverlayOn(3, true),
                Step::StartShow("/shows/a.lucerna".into()),
                Step::ShowPresentation("/library/b.lucitem".into()),
                Step::ShowPassage("John 3:16".into()),
                Step::HideOverlays,
                Step::WaitForGo,
                Step::Next,
                Step::ClearAll,
                Step::ShowRow {
                    row: "Welcome".into(),
                    slide: 2,
                },
                Step::SetFader("music".into(), -20),
                Step::Mute("main".into(), true),
                Step::PlayPlaylist(3),
                Step::OutputOn(2, true),
                Step::SetLayout(2, "custom:Band".into()),
                Step::SendCommand(5),
                Step::TvOn(lucerna_core::ALL_TVS, true),
                Step::TvInput(2, 3),
            ],
            triggers: vec![Trigger::TimerEnds(7), Trigger::AppStarts],
        };
        assert_eq!(from_setting(&to_setting(&sequence)), sequence);
    }
}
