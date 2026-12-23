//! SongSelect as a page to use inside Lucerna: drawn like any web page,
//! with the operator's mouse and keys passed on to it. What is typed goes
//! to the page and nowhere else.

use super::*;
use crate::{PageEdit, PageInput};

/// The page the operator signs in on. Dropping it closes it.
pub(crate) struct SignInPage {
    shared: Arc<Shared>,
}

impl SignInPage {
    /// Opens SongSelect at this size, for a screen with this many pixels
    /// to a unit.
    pub(crate) fn open(size: (u32, u32), scale: f32) -> Result<Self, OpenError> {
        start()?;
        let lyric = Lyric {
            url: lyric::SONGSELECT.to_string(),
            doing: Mutex::new((Driver::new(Goal::Ready, Instant::now()), Page::default())),
            watching: Mutex::default(),
            check: Mutex::new(Some(Check::new(Instant::now()))),
        };
        let shared = Arc::new(Shared {
            lyric: Some(lyric),
            used: Some((size, scale)),
            ..Shared::default()
        });
        create(lyric::SONGSELECT, &shared)?;
        locked(&LYRICS).push(shared.clone());
        keep_looking();
        Ok(Self { shared })
    }

    pub(crate) fn frame(&self) -> Option<Arc<VideoFrame>> {
        locked(&self.shared.latest).clone()
    }

    /// Passes on what the operator did.
    pub(crate) fn send(&self, input: PageInput) {
        let shared = self.shared.clone();
        on_ui(move || {
            if let Some(browser) = shared.browser() {
                pass_on(&browser, &input);
            }
        });
    }
}

impl Drop for SignInPage {
    fn drop(&mut self) {
        locked(&LYRICS).retain(|p| !Arc::ptr_eq(p, &self.shared));
        self.shared.close();
        after_sign_in();
    }
}

fn pass_on(browser: &Browser, input: &PageInput) {
    let Some(host) = browser.host() else {
        return;
    };
    let at = |x: f32, y: f32, held: bool| MouseEvent {
        x: x as _,
        y: y as _,
        modifiers: if held { LEFT_HELD } else { 0 },
    };
    match input {
        PageInput::Moved { x, y, held } => {
            host.send_mouse_move_event(Some(&at(*x, *y, *held)), 0);
        }
        PageInput::Button { x, y, down, clicks } => {
            host.set_focus(1);
            host.send_mouse_click_event(
                Some(&at(*x, *y, *down)),
                MouseButtonType::LEFT,
                (!down).into(),
                *clicks as _,
            );
        }
        PageInput::Wheel { x, y, by } => {
            host.send_mouse_wheel_event(Some(&at(*x, *y, false)), by.0 as _, by.1 as _);
        }
        PageInput::Text(text) => {
            for unit in text.encode_utf16() {
                host.send_key_event(Some(&KeyEvent {
                    type_: KeyEventType::CHAR,
                    windows_key_code: unit.into(),
                    character: unit,
                    unmodified_character: unit,
                    ..Default::default()
                }));
            }
        }
        PageInput::Key { code, shift } => {
            let event = |type_| KeyEvent {
                type_,
                windows_key_code: *code as _,
                modifiers: if *shift { SHIFT_HELD } else { 0 },
                ..Default::default()
            };
            host.send_key_event(Some(&event(KeyEventType::RAWKEYDOWN)));
            // Forms are sent by the character of Enter, not by its key.
            if *code == ENTER {
                host.send_key_event(Some(&KeyEvent {
                    character: ENTER,
                    unmodified_character: ENTER,
                    ..event(KeyEventType::CHAR)
                }));
            }
            host.send_key_event(Some(&event(KeyEventType::KEYUP)));
        }
        PageInput::Edit(edit) => {
            let Some(frame) = browser.focused_frame() else {
                return;
            };
            match edit {
                PageEdit::SelectAll => frame.select_all(),
                PageEdit::Copy => frame.copy(),
                PageEdit::Cut => frame.cut(),
                PageEdit::Paste => frame.paste(),
                PageEdit::Undo => frame.undo(),
            }
        }
        PageInput::Back => browser.go_back(),
    }
}

const ENTER: u16 = 13;
/// CEF's flags for a held left button and a held Shift.
const LEFT_HELD: u32 = 16;
const SHIFT_HELD: u32 = 2;
