//! Windows-only window settings that GPUI 0.3.0 doesn't expose.

use std::ffi::c_void;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::{
            Dwm::{DWMWA_EXCLUDED_FROM_PEEK, DwmSetWindowAttribute},
            Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO, MONITORINFOEXW},
        },
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{
            GetWindowRect, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SetWindowPos,
        },
    },
    core::{BOOL, w},
};

/// Tells the installer that Lucerna is open, for as long as this process
/// lives (see scripts/windows/installer.iss).
pub fn mark_running() {
    // SAFETY: the name is a constant string, and no other memory is passed.
    #[allow(unsafe_code)]
    let mark = unsafe { CreateMutexW(None, false, w!("LucernaPresenterRunning")) };
    // The handle is kept open on purpose; Windows closes it at the end.
    if let Err(error) = mark {
        eprintln!("Could not tell the installer that Lucerna is open: {error}");
    }
}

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

/// What Windows calls a display: its number and its size in real pixels.
/// GPUI gives neither.
pub fn display(id: gpui::DisplayId) -> Option<(u32, (u32, u32))> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: GPUI's display id on Windows is the monitor's handle; a stale
    // one makes the call fail. `info` is a MONITORINFOEXW with its size set,
    // which the call accepts in place of the MONITORINFO it starts with.
    #[allow(unsafe_code)]
    let found = unsafe {
        GetMonitorInfoW(
            HMONITOR(u64::from(id) as *mut c_void),
            (&raw mut info).cast::<MONITORINFO>(),
        )
    };
    if !found.as_bool() {
        return None;
    }
    // Such as \\.\DISPLAY2.
    let end = info
        .szDevice
        .iter()
        .position(|c| *c == 0)
        .unwrap_or(info.szDevice.len());
    let device = String::from_utf16_lossy(&info.szDevice[..end]);
    let number = device.rsplit("DISPLAY").next()?.parse().ok()?;
    let place = info.monitorInfo.rcMonitor;
    Some((
        number,
        (
            place.right.abs_diff(place.left),
            place.bottom.abs_diff(place.top),
        ),
    ))
}

/// A window's handle, to use once GPUI is done with the window.
pub fn handle(window: &gpui::Window) -> Option<HWND> {
    hwnd(window)
}

/// Makes a window cover a display exactly, in real pixels. Returns whether
/// it had to be moved.
pub fn fill_display(window: HWND, display: gpui::DisplayId) -> bool {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut now = RECT::default();
    // SAFETY: GPUI's display id on Windows is the monitor's handle, and a
    // stale monitor or window handle makes these calls fail. Both structs
    // live on this stack frame and `info` has its size set. Moving the
    // window only sends messages to GPUI's own window procedure on this
    // thread.
    #[allow(unsafe_code)]
    unsafe {
        let monitor = HMONITOR(u64::from(display) as *mut c_void);
        if !GetMonitorInfoW(monitor, &raw mut info).as_bool()
            || GetWindowRect(window, &raw mut now).is_err()
            || now == info.rcMonitor
        {
            return false;
        }
        let place = info.rcMonitor;
        SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            place.left,
            place.top,
            place.right - place.left,
            place.bottom - place.top,
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
        .is_ok()
    }
}

fn hwnd(window: &gpui::Window) -> Option<HWND> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(HWND(handle.hwnd.get() as *mut c_void))
}
