//! The operator's sequences: kept in the settings, run with core's
//! `SequenceRun`, and carried out on the show, the media and the timers.

use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, Instant},
};

use gpui::{Context, Entity, Task};
use lucerna_core::{Command, Cursor, Sequence, SequenceRun, Step};
use lucerna_storage::settings::{SequenceSetting, StepSetting};

use crate::{live::Live, media::Media, settings::AppSettings, timers::Timers};

/// How often running sequences move on.
const TICK: Duration = Duration::from_millis(100);

/// All sequences and the ones running.
pub struct Sequences {
    live: Entity<Live>,
    media: Entity<Media>,
    timers: Entity<Timers>,
    settings: Entity<AppSettings>,
    list: Vec<Sequence>,
    runs: HashMap<u32, SequenceRun>,
    /// What came of each sequence's last run or step, to show beside it.
    outcomes: HashMap<u32, String>,
    clock: Instant,
    _tick: Task<()>,
}

impl Sequences {
    /// Reads the sequences from the settings.
    pub fn new(
        live: Entity<Live>,
        media: Entity<Media>,
        timers: Entity<Timers>,
        settings: Entity<AppSettings>,
        cx: &mut Context<Self>,
    ) -> Self {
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
        Self {
            live,
            media,
            timers,
            settings,
            list,
            runs: HashMap::new(),
            outcomes: HashMap::new(),
            clock: Instant::now(),
            _tick: tick,
        }
    }

    fn now_ms(&self) -> i64 {
        self.clock.elapsed().as_millis() as i64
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
        self.tick(cx);
        cx.notify();
    }

    /// Lets a waiting sequence carry on.
    pub fn go(&mut self, id: u32, cx: &mut Context<Self>) {
        if let Some(run) = self.runs.get_mut(&id) {
            run.go();
        }
        self.tick(cx);
        cx.notify();
    }

    /// Stops a running sequence where it is.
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

    fn tick(&mut self, cx: &mut Context<Self>) {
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
            if let Some(problem) = self.carry_out(step, cx) {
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
    fn carry_out(&mut self, step: Step, cx: &mut Context<Self>) -> Option<String> {
        match step {
            Step::ShowSlide { item, slide } => {
                let problem = self.live.update(cx, |l, cx| {
                    l.show(Cursor::new(item, slide), cx);
                    l.last_error().map(str::to_string)
                });
                if let Some(problem) = problem {
                    return Some(format!("Could not show a slide: {problem}"));
                }
            }
            Step::Next => self.live.update(cx, |l, cx| {
                if l.snapshot().is_live() {
                    l.apply(Command::Next, cx)
                } else {
                    l.take(cx)
                }
            }),
            Step::ClearSlide => self
                .live
                .update(cx, |l, cx| l.apply(Command::ClearSlide, cx)),
            Step::ClearBackground => self
                .live
                .update(cx, |l, cx| l.apply(Command::SetBackground(None), cx)),
            Step::ClearAll => {
                self.timers.update(cx, |t, cx| t.clear_screen(cx));
                self.live.update(cx, |l, cx| l.apply(Command::ClearAll, cx));
            }
            Step::Black(on) => self
                .live
                .update(cx, |l, cx| l.apply(Command::Blank(on), cx)),
            Step::StartLoop(folder) => {
                let path = Path::new(&folder);
                let files = crate::media_library::list_videos(path);
                let name = path
                    .file_name()
                    .map_or_else(|| folder.clone(), |n| n.to_string_lossy().into_owned());
                if files.is_empty() {
                    return Some(if folder.is_empty() {
                        "Start loop has no folder: add one on the Media screen".into()
                    } else {
                        format!("Nothing to loop in {name}")
                    });
                }
                self.media.update(cx, |m, cx| m.start_loop(name, files, cx));
            }
            Step::StopLoop => self.media.update(cx, |m, cx| m.stop_loop(cx)),
            Step::StartTimer(id) => self.timers.update(cx, |t, cx| t.restart(id, cx)),
            Step::TimerOnScreen(id, on) => self.timers.update(cx, |t, cx| t.set_screen(id, on, cx)),
            Step::SetVariable(name, value) => {
                crate::variables::set(&self.live, &self.settings, &name, &value, cx)
            }
            Step::Wait(_) | Step::WaitForGo => {}
        }
        None
    }

    /// Adds an empty sequence and returns its id.
    pub fn add(&mut self, cx: &mut Context<Self>) -> u32 {
        let id = self.list.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        self.list.push(Sequence {
            id,
            name: format!("Sequence {id}"),
            in_order: false,
            steps: Vec::new(),
        });
        self.save(cx);
        id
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

    /// Removes a sequence.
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

fn to_setting(sequence: &Sequence) -> SequenceSetting {
    let step = |kind: &str, a: u64, b: u64, text: &str| StepSetting {
        kind: kind.into(),
        a,
        b,
        text: text.into(),
        value: String::new(),
    };
    SequenceSetting {
        id: sequence.id,
        name: sequence.name.clone(),
        in_order: sequence.in_order,
        steps: sequence
            .steps
            .iter()
            .map(|s| match s {
                Step::ShowSlide { item, slide } => {
                    step("show_slide", *item as u64, *slide as u64, "")
                }
                Step::Next => step("next", 0, 0, ""),
                Step::ClearSlide => step("clear_slide", 0, 0, ""),
                Step::ClearBackground => step("clear_background", 0, 0, ""),
                Step::ClearAll => step("clear_all", 0, 0, ""),
                Step::Black(on) => step("black", u64::from(*on), 0, ""),
                Step::StartLoop(folder) => step("start_loop", 0, 0, folder),
                Step::StopLoop => step("stop_loop", 0, 0, ""),
                Step::StartTimer(id) => step("start_timer", u64::from(*id), 0, ""),
                Step::TimerOnScreen(id, on) => {
                    step("timer_on_screen", u64::from(*id), u64::from(*on), "")
                }
                Step::SetVariable(name, value) => StepSetting {
                    value: value.clone(),
                    ..step("set_variable", 0, 0, name)
                },
                Step::Wait(seconds) => step("wait", u64::from(*seconds), 0, ""),
                Step::WaitForGo => step("wait_for_go", 0, 0, ""),
            })
            .collect(),
    }
}

fn from_setting(setting: &SequenceSetting) -> Sequence {
    Sequence {
        id: setting.id,
        name: setting.name.clone(),
        in_order: setting.in_order,
        steps: setting
            .steps
            .iter()
            .filter_map(|s| {
                Some(match s.kind.as_str() {
                    "show_slide" => Step::ShowSlide {
                        item: s.a as usize,
                        slide: s.b as usize,
                    },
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
            steps: vec![
                Step::StopLoop,
                Step::StartLoop("/media/lobby".into()),
                Step::Wait(3),
                Step::ShowSlide { item: 2, slide: 1 },
                Step::Black(true),
                Step::TimerOnScreen(7, true),
                Step::SetVariable("Speaker".into(), "Pastor Ann".into()),
                Step::StartTimer(7),
                Step::WaitForGo,
                Step::Next,
                Step::ClearAll,
            ],
        };
        assert_eq!(from_setting(&to_setting(&sequence)), sequence);
    }
}
