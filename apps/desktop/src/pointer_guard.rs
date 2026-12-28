//! Keeps the mouse off displays that show an output, so the pointer never
//! turns up in front of the audience.
//!
//! Windows asks a hook before each move of the mouse. macOS has no such
//! question without a special permission, so there the pointer is looked at
//! often and put back. On Linux nothing of the kind exists (Wayland doesn't
//! let programs move the pointer), and the switch for it isn't shown.

/// Whether this system lets Lucerna do it.
pub const POSSIBLE: bool = cfg!(any(windows, target_os = "macos"));

/// A place on the desktop, in the units the system moves the mouse in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    fn has(&self, (x, y): (i32, i32)) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    fn center(&self) -> (i32, i32) {
        (
            self.left + (self.right - self.left) / 2,
            self.top + (self.bottom - self.top) / 2,
        )
    }
}

/// Where a display is, in the units the system moves the mouse in. (On
/// Windows, `platform_windows` tells.)
#[cfg(not(windows))]
pub fn place(display: &dyn gpui::PlatformDisplay) -> Area {
    // GPUI's own place for a display always starts at 0 on macOS.
    #[cfg(target_os = "macos")]
    let (left, top, width, height) = {
        let at = core_graphics::display::CGDisplay::new(u64::from(display.id()) as u32).bounds();
        (at.origin.x, at.origin.y, at.size.width, at.size.height)
    };
    #[cfg(not(target_os = "macos"))]
    let (left, top, width, height) = {
        let at = display.bounds();
        let number = |v: gpui::Pixels| f64::from(f32::from(v));
        (
            number(at.left()),
            number(at.top()),
            number(at.size.width),
            number(at.size.height),
        )
    };
    Area {
        left: left.round() as i32,
        top: top.round() as i32,
        right: (left + width).round() as i32,
        bottom: (top + height).round() as i32,
    }
}

/// Where the mouse can't go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    /// The displays to stay off.
    pub off: Vec<Area>,
    /// All displays.
    pub displays: Vec<Area>,
    /// The display with Lucerna's own window.
    pub home: Area,
}

impl Rules {
    fn allows(&self, at: (i32, i32)) -> bool {
        self.displays.iter().any(|d| d.has(at)) && !self.off.iter().any(|d| d.has(at))
    }

    /// Where the mouse goes instead when it moves between two places, or
    /// `None` when it can go there. It stops at the edge it came to, and
    /// moves along it.
    fn instead(&self, from: (i32, i32), to: (i32, i32)) -> Option<(i32, i32)> {
        let area = self.off.iter().find(|a| a.has(to))?;
        if !self.allows(from) {
            return Some(self.home.center());
        }
        let beside = if from.0 < area.left {
            Some((area.left - 1, to.1))
        } else if from.0 >= area.right {
            Some((area.right, to.1))
        } else {
            None
        };
        let above = if from.1 < area.top {
            Some((to.0, area.top - 1))
        } else if from.1 >= area.bottom {
            Some((to.0, area.bottom))
        } else {
            None
        };
        let edge = [beside, above]
            .into_iter()
            .flatten()
            .find(|at| self.allows(*at));
        Some(edge.unwrap_or(from))
    }
}

/// How far from an output the pointer stays while it moves a window. It is
/// drawn to the right of and below its place, and over the output then.
#[cfg(any(windows, test))]
const ARROW: i32 = 48;

#[cfg(any(windows, test))]
impl Rules {
    /// The same as [`Self::instead`], for a pointer that moves a window.
    fn instead_with_window(&self, from: (i32, i32), to: (i32, i32)) -> Option<(i32, i32)> {
        let kept = self.instead(from, to);
        let (x, y) = kept.unwrap_or(to);
        let along = |at: i32, start: i32, end: i32| (start - ARROW..end).contains(&at);
        for area in &self.off {
            let away = if along(x, area.left, area.left) && along(y, area.top, area.bottom) {
                (area.left - ARROW - 1, y)
            } else if along(y, area.top, area.top) && along(x, area.left, area.right) {
                (x, area.top - ARROW - 1)
            } else {
                continue;
            };
            if self.allows(away) {
                return Some(away);
            }
        }
        kept
    }
}

/// Watches the mouse by the rules given last.
#[derive(Default)]
pub struct Guard {
    rules: Option<Rules>,
    #[cfg(any(windows, target_os = "macos"))]
    watch: Option<system::Watch>,
}

impl Guard {
    /// Changes the rules; with `None`, the mouse goes anywhere.
    pub fn follow(&mut self, rules: Option<Rules>) {
        let rules = rules.filter(|r| !r.off.is_empty());
        if rules == self.rules {
            return;
        }
        #[cfg(any(windows, target_os = "macos"))]
        match &rules {
            Some(rules) => {
                system::set(rules.clone());
                if self.watch.is_none() {
                    self.watch = system::Watch::start();
                }
            }
            None => self.watch = None,
        }
        self.rules = rules;
    }
}

#[cfg(windows)]
mod system {
    use std::sync::{Mutex, mpsc};

    use windows::Win32::{
        Foundation::{LPARAM, LRESULT, POINT, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
            WindowsAndMessaging::{
                CallNextHookEx, GUI_INMOVESIZE, GUITHREADINFO, GetCursorPos, GetGUIThreadInfo,
                GetMessageW, HC_ACTION, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW,
                PostThreadMessageW, SetCursorPos, SetWindowsHookExW, UnhookWindowsHookEx,
                WH_MOUSE_LL, WM_MOUSEMOVE, WM_QUIT,
            },
        },
    };

    use super::Rules;

    static RULES: Mutex<Option<Rules>> = Mutex::new(None);

    fn pointer() -> Option<(i32, i32)> {
        let mut at = POINT::default();
        // SAFETY: `at` lives on this stack frame for the call.
        #[allow(unsafe_code)]
        let known = unsafe { GetCursorPos(&raw mut at) };
        known.ok().map(|()| (at.x, at.y))
    }

    fn put(at: (i32, i32)) {
        // SAFETY: takes two numbers. It fails while Windows shows a secure
        // screen, when there is nothing to keep off either.
        #[allow(unsafe_code)]
        let _ = unsafe { SetCursorPos(at.0, at.1) };
    }

    /// What to do instead of a move to `to`, by the rules.
    fn instead(to: (i32, i32)) -> Option<(i32, i32)> {
        let rules = RULES.lock().ok()?;
        let rules = rules.as_ref()?;
        let from = pointer()?;
        if moves_a_window() {
            rules.instead_with_window(from, to)
        } else {
            rules.instead(from, to)
        }
    }

    /// Whether a window, of any program, is being moved or resized.
    fn moves_a_window() -> bool {
        let mut about = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `about` lives on this stack frame and says its size; 0 asks
        // for the thread of the window in front.
        #[allow(unsafe_code)]
        let known = unsafe { GetGUIThreadInfo(0, &raw mut about) };
        known.is_ok() && about.flags.contains(GUI_INMOVESIZE)
    }

    pub fn set(rules: Rules) {
        if let Ok(mut now) = RULES.lock() {
            *now = Some(rules);
        }
        leave();
    }

    /// Takes the pointer off a display it is on already.
    fn leave() {
        if let Some(home) = pointer().and_then(instead) {
            put(home);
        }
    }

    /// Windows calls this before each move of the mouse, on the thread
    /// below.
    #[allow(unsafe_code)]
    unsafe extern "system" fn moved(code: i32, message: WPARAM, about: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 && message.0 == WM_MOUSEMOVE as usize {
            // SAFETY: for this code, Windows passes a MSLLHOOKSTRUCT that is
            // good for as long as the call lasts.
            let to = unsafe { (*(about.0 as *const MSLLHOOKSTRUCT)).pt };
            if let Some(at) = instead((to.x, to.y)) {
                put(at);
                // Handled: the pointer doesn't go there.
                return LRESULT(1);
            }
        }
        // SAFETY: passes on what Windows gave.
        unsafe { CallNextHookEx(None, code, message, about) }
    }

    /// The thread Windows asks, until this is dropped.
    pub struct Watch(u32);

    impl Watch {
        pub fn start() -> Option<Self> {
            let (tell, told) = mpsc::channel();
            std::thread::Builder::new()
                .name("pointer guard".into())
                .spawn(move || run(&tell))
                .ok()?;
            told.recv().ok().map(Watch)
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            if let Ok(mut rules) = RULES.lock() {
                *rules = None;
            }
            // SAFETY: the thread has a message queue since before it told
            // its id; if it ended already, the call fails.
            #[allow(unsafe_code)]
            let _ = unsafe { PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
    }

    fn run(tell: &mpsc::Sender<u32>) {
        let mut message = MSG::default();
        // SAFETY: `message` lives on this stack frame, `moved` has the form
        // Windows asks of such a hook and lives as long as the program, and
        // the hook is taken away before its thread ends.
        #[allow(unsafe_code)]
        unsafe {
            // Places in real pixels, whatever each display's scaling is.
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            // Makes the queue that the end of the watch is posted to.
            let _ = PeekMessageW(&raw mut message, None, 0, 0, PM_NOREMOVE);
            let hook = match SetWindowsHookExW(WH_MOUSE_LL, Some(moved), None, 0) {
                Ok(hook) => hook,
                Err(error) => {
                    eprintln!("Could not keep the mouse off the outputs: {error}");
                    return;
                }
            };
            let _ = tell.send(GetCurrentThreadId());
            leave();
            while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {}
            let _ = UnhookWindowsHookEx(hook);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::super::{Area, Guard};
        use super::*;
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput,
        };

        /// Moves like a hand on the mouse does.
        fn nudge(dx: i32) {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx,
                        dwFlags: MOUSEEVENTF_MOVE,
                        ..Default::default()
                    },
                },
            };
            // SAFETY: one whole INPUT of the size given.
            #[allow(unsafe_code)]
            unsafe {
                SendInput(&[input], size_of::<INPUT>() as i32)
            };
            std::thread::sleep(std::time::Duration::from_millis(60));
        }

        #[test]
        fn the_real_mouse_stops_at_the_edge() {
            put((200, 200));
            nudge(20);
            if pointer().is_none_or(|(x, _)| x <= 200) {
                eprintln!("No mouse to move here; not tried.");
                return;
            }
            let part = |left, right| Area {
                left,
                top: 0,
                right,
                bottom: 600,
            };
            // One display, taken as two.
            let rules = Rules {
                off: vec![part(400, 800)],
                displays: vec![part(0, 400), part(400, 800)],
                home: part(0, 400),
            };
            put((390, 200));
            let mut guard = Guard::default();
            guard.follow(Some(rules));
            for _ in 0..10 {
                nudge(30);
            }
            assert_eq!(pointer(), Some((399, 200)));
            guard.follow(None);
            std::thread::sleep(std::time::Duration::from_millis(100));
            for _ in 0..5 {
                nudge(30);
            }
            assert!(pointer().is_some_and(|(x, _)| x > 400));
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::{
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };

    use core_graphics::{
        display::CGDisplay,
        event::CGEvent,
        event_source::{CGEventSource, CGEventSourceStateID},
        geometry::CGPoint,
    };

    use super::Rules;

    /// How often the pointer is looked at.
    const EVERY: Duration = Duration::from_millis(8);

    static RULES: Mutex<Option<Rules>> = Mutex::new(None);

    pub fn set(rules: Rules) {
        if let Ok(mut now) = RULES.lock() {
            *now = Some(rules);
        }
    }

    fn pointer() -> Option<(i32, i32)> {
        let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState).ok()?;
        let at = CGEvent::new(source).ok()?.location();
        Some((at.x.floor() as i32, at.y.floor() as i32))
    }

    /// The thread that looks, until this is dropped.
    pub struct Watch(Arc<AtomicBool>);

    impl Watch {
        pub fn start() -> Option<Self> {
            let over = Arc::new(AtomicBool::new(false));
            let stop = over.clone();
            std::thread::Builder::new()
                .name("pointer guard".into())
                .spawn(move || run(&stop))
                .ok()?;
            Some(Watch(over))
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    fn run(stop: &AtomicBool) {
        // Nowhere yet: a pointer on an output goes to Lucerna's display.
        let mut last = (i32::MIN, i32::MIN);
        while !stop.load(Ordering::Relaxed) {
            if let Some(at) = pointer() {
                let instead = RULES
                    .lock()
                    .ok()
                    .and_then(|r| r.as_ref()?.instead(last, at));
                last = instead.unwrap_or(at);
                if let Some((x, y)) = instead {
                    let _ = CGDisplay::warp_mouse_cursor_position(CGPoint::new(x.into(), y.into()));
                    // Without this, the mouse is stuck for a moment.
                    let _ = CGDisplay::associate_mouse_and_mouse_cursor_position(true);
                }
            }
            std::thread::sleep(EVERY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(left: i32, top: i32) -> Area {
        Area {
            left,
            top,
            right: left + 100,
            bottom: top + 100,
        }
    }

    /// Lucerna's display, an output at its right, and a display above it.
    fn rules() -> Rules {
        Rules {
            off: vec![screen(100, 0)],
            displays: vec![screen(0, 0), screen(100, 0), screen(0, -100)],
            home: screen(0, 0),
        }
    }

    #[test]
    fn stops_at_the_edge_and_moves_along_it() {
        assert_eq!(rules().instead((50, 50), (90, 60)), None);
        assert_eq!(rules().instead((90, 50), (130, 60)), Some((99, 60)));
        assert_eq!(rules().instead((99, 60), (101, 70)), Some((99, 70)));
        // To a display that isn't kept free.
        assert_eq!(rules().instead((50, 5), (50, -5)), None);
    }

    #[test]
    fn a_window_is_moved_no_closer_than_the_pointer_is_wide() {
        let rules = rules();
        // Its arrow would be drawn over the output's left side.
        assert_eq!(
            rules.instead_with_window((40, 50), (90, 60)),
            Some((51, 60))
        );
        assert_eq!(
            rules.instead_with_window((51, 60), (130, 60)),
            Some((51, 60))
        );
        assert_eq!(rules.instead_with_window((20, 50), (40, 60)), None);
        // At the display above, which ends beside the output.
        assert_eq!(rules.instead_with_window((20, -90), (90, -90)), None);
    }

    #[test]
    fn a_pointer_already_there_goes_home() {
        assert_eq!(rules().instead((150, 50), (151, 50)), Some((50, 50)));
    }

    #[test]
    fn stays_put_when_the_edge_leads_nowhere() {
        // From above and left into the corner of the output.
        assert_eq!(rules().instead((90, -10), (120, 5)), Some((99, 5)));
        let mut alone = rules();
        alone.displays.truncate(2);
        alone.off.push(screen(0, 0));
        alone.displays.push(screen(100, 100));
        // Below the output, going up into it.
        assert_eq!(alone.instead((150, 110), (150, 90)), Some((150, 100)));
    }
}
