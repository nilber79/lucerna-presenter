//! Sequences: a list of steps run with one click, such as "Start the
//! service": stop the lobby loop, clear the background, wait two seconds,
//! show the welcome slide, start the countdown. Steps run one after
//! another; a Wait step holds the rest for a time, and a "Wait for Go" step
//! until the operator clicks Go.
//!
//! A sequence can be set to run strictly in order: then its steps can't be
//! run on their own out of turn, so nothing skips a wait. Otherwise the
//! operator can also click any step to run just that one.
//!
//! Core keeps the order and the waiting; the app carries out the steps.

/// One step of a sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Show a slide (item and slide, both from 0), going live if needed.
    ShowSlide {
        /// The item in the run of show.
        item: usize,
        /// The slide in the item.
        slide: usize,
    },
    /// The next slide.
    Next,
    /// Take the words off the screens.
    ClearSlide,
    /// Clear the background layer.
    ClearBackground,
    /// Clear every layer.
    ClearAll,
    /// Black on or off.
    Black(bool),
    /// Start a media loop of the folder at this path.
    StartLoop(String),
    /// Stop the media loop.
    StopLoop,
    /// Start a timer (by id) from the beginning.
    StartTimer(u32),
    /// Show a timer to the audience, or take it off.
    TimerOnScreen(u32, bool),
    /// Set a variable (name, value).
    SetVariable(String, String),
    /// Hold the next steps for this many seconds.
    Wait(u32),
    /// Hold the next steps until the operator clicks Go.
    WaitForGo,
}

impl Step {
    /// Whether the step only holds the sequence rather than doing
    /// anything.
    pub fn is_wait(&self) -> bool {
        matches!(self, Step::Wait(_) | Step::WaitForGo)
    }
}

/// A named list of steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sequence {
    /// A stable id.
    pub id: u32,
    /// The operator's name for it.
    pub name: String,
    /// Steps can only run in turn, never on their own.
    pub in_order: bool,
    /// The steps.
    pub steps: Vec<Step>,
}

/// Where a running sequence is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    /// Carrying out steps.
    Running,
    /// Holding until this time on the app's clock, in milliseconds.
    WaitingUntil(i64),
    /// Holding until the operator clicks Go.
    WaitingForGo,
    /// All steps done.
    Done,
}

/// A run of a sequence: which step is next and what it waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequenceRun {
    next: usize,
    state: RunState,
}

impl SequenceRun {
    /// A run from the first step.
    pub fn start() -> Self {
        SequenceRun {
            next: 0,
            state: RunState::Running,
        }
    }

    /// The step that runs next, counted from 0.
    pub fn next_step(&self) -> usize {
        self.next
    }

    /// What the run is doing.
    pub fn state(&self) -> RunState {
        self.state
    }

    /// Whether every step has run.
    pub fn is_done(&self) -> bool {
        self.state == RunState::Done
    }

    /// The steps to carry out now, in order, at `now_ms` on the app's
    /// clock: everything up to the next wait that hasn't finished.
    pub fn poll(&mut self, sequence: &Sequence, now_ms: i64) -> Vec<Step> {
        let mut due = Vec::new();
        loop {
            match self.state {
                RunState::Done | RunState::WaitingForGo => return due,
                RunState::WaitingUntil(until) if now_ms < until => return due,
                RunState::WaitingUntil(_) => self.state = RunState::Running,
                RunState::Running => {}
            }
            let Some(step) = sequence.steps.get(self.next) else {
                self.state = RunState::Done;
                return due;
            };
            self.next += 1;
            match step {
                Step::Wait(seconds) => {
                    self.state = RunState::WaitingUntil(now_ms + i64::from(*seconds) * 1000);
                }
                Step::WaitForGo => self.state = RunState::WaitingForGo,
                other => due.push(other.clone()),
            }
        }
    }

    /// Lets the run carry on past a wait (the operator clicked Go).
    pub fn go(&mut self) {
        if matches!(
            self.state,
            RunState::WaitingForGo | RunState::WaitingUntil(_)
        ) {
            self.state = RunState::Running;
        }
    }
}

/// Whether step `index` of `sequence` may be run on its own, by clicking
/// it. A sequence that runs in order never allows it, so no step jumps a
/// wait; waits themselves never run alone.
pub fn may_run_alone(sequence: &Sequence, index: usize) -> bool {
    !sequence.in_order && sequence.steps.get(index).is_some_and(|s| !s.is_wait())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sequence(in_order: bool) -> Sequence {
        Sequence {
            id: 1,
            name: "Start".into(),
            in_order,
            steps: vec![
                Step::StopLoop,
                Step::ClearBackground,
                Step::Wait(2),
                Step::ShowSlide { item: 0, slide: 0 },
                Step::WaitForGo,
                Step::StartTimer(1),
            ],
        }
    }

    #[test]
    fn steps_run_until_each_wait() {
        let s = sequence(true);
        let mut run = SequenceRun::start();
        assert_eq!(run.poll(&s, 0), vec![Step::StopLoop, Step::ClearBackground]);
        assert_eq!(run.state(), RunState::WaitingUntil(2000));
        assert_eq!(run.poll(&s, 1999), vec![]);
        assert_eq!(
            run.poll(&s, 2000),
            vec![Step::ShowSlide { item: 0, slide: 0 }]
        );
        assert_eq!(run.state(), RunState::WaitingForGo);
        assert_eq!(run.poll(&s, 9000), vec![]);
        run.go();
        assert_eq!(run.poll(&s, 9000), vec![Step::StartTimer(1)]);
        assert!(run.is_done());
    }

    #[test]
    fn go_also_cuts_a_timed_wait_short() {
        let s = sequence(false);
        let mut run = SequenceRun::start();
        run.poll(&s, 0);
        run.go();
        assert_eq!(
            run.poll(&s, 10),
            vec![Step::ShowSlide { item: 0, slide: 0 }]
        );
    }

    #[test]
    fn in_order_sequences_refuse_steps_out_of_turn() {
        let strict = sequence(true);
        let free = sequence(false);
        assert!(may_run_alone(&free, 3));
        assert!(!may_run_alone(&strict, 3));
        // Waits are never run alone.
        assert!(!may_run_alone(&free, 2));
        assert!(!may_run_alone(&free, 9));
    }
}
