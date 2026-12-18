//! Windows-only window settings that GPUI 0.3.0 doesn't expose.

use std::ffi::c_void;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DWMWA_EXCLUDED_FROM_PEEK, DwmSetWindowAttribute},
    },
    core::BOOL,
};

/// Keeps an output window visible while Windows "peeks" at another window,
/// for example when the operator hovers over a taskbar thumbnail. Without
/// this, Windows fades every other window away, including the audience
/// output.
pub fn exclude_from_peek(window: &gpui::Window) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut c_void);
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
