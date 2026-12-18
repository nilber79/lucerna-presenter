//! Windows-only window settings that GPUI 0.3.0 doesn't expose.

use std::ffi::c_void;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DWMWA_EXCLUDED_FROM_PEEK, DwmSetWindowAttribute},
        UI::WindowsAndMessaging::{
            HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
        },
    },
    core::BOOL,
};

/// Keeps an output window visible while Windows "peeks" at another window,
/// for example when the operator hovers over a taskbar thumbnail. Without
/// this, Windows fades every other window away, including the audience
/// output.
pub fn exclude_from_peek(window: &gpui::Window) {
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    let exclude = BOOL::from(true);
    // SAFETY: `hwnd` is the live window GPUI just created, and the pointer
    // and size describe a BOOL on this stack frame, as the attribute expects.
    #[allow(unsafe_code)]
    let result = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_EXCLUDED_FROM_PEEK,
            (&raw const exclude).cast::<c_void>(),
            size_of::<BOOL>() as u32,
        )
    };
    if let Err(error) = result {
        eprintln!("Could not exclude an output window from peek: {error}");
    }
}

/// Keeps an output window above ordinary windows, so Alt+Tab or a window
/// restored onto the output's display can't cover what the audience sees.
/// It never takes focus from the operator.
pub fn keep_on_top(window: &gpui::Window) {
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    // SAFETY: `hwnd` is the live window GPUI just created; the call only
    // changes its z-order (no move, resize or activation).
    #[allow(unsafe_code)]
    let result = unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
    if let Err(error) = result {
        eprintln!("Could not keep an output window on top: {error}");
    }
}

fn hwnd(window: &gpui::Window) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(HWND(handle.hwnd.get() as *mut c_void))
}
