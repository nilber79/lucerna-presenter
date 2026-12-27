//! What Chromium needs from an app on macOS: to be loaded from the app's
//! bundle, a turn on the main thread's event loop, and two methods on the
//! application object. On Windows and Linux it is linked with the app and
//! runs an event loop of its own.

use std::{
    ffi::{CString, c_void},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicUsize},
};

use objc2::{
    class,
    encode::{Encode, RefEncode},
    ffi, msg_send,
    runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
    sel,
};
use objc2_core_foundation::{
    CFAbsoluteTimeGetCurrent, CFRunLoop, CFRunLoopTimer, kCFRunLoopCommonModes,
    kCFRunLoopDefaultMode,
};

use super::*;

const FRAMEWORK: &str = "Chromium Embedded Framework.framework";
const HELPER: &str = "Lucerna Helper.app/Contents/MacOS/Lucerna Helper";

/// Where Chromium is: in the bundle, or for programs that Cargo runs where
/// the build put it.
pub(super) fn framework() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    let bundled = program
        .parent()?
        .parent()?
        .join("Frameworks")
        .join(FRAMEWORK);
    if bundled.is_dir() {
        return Some(bundled);
    }
    let built = sys::get_cef_dir()?.join(FRAMEWORK);
    built.is_dir().then_some(built)
}

/// The program for helper processes: the small app beside Chromium in the
/// bundle, or else this program itself.
pub(super) fn helper(framework: &Path) -> PathBuf {
    let own = framework.with_file_name(HELPER);
    if own.is_file() {
        own
    } else {
        std::env::current_exe().unwrap_or_default()
    }
}

/// Loads Chromium once. Nothing of it may be called before.
pub(super) fn load() -> bool {
    static LOADED: OnceLock<bool> = OnceLock::new();
    *LOADED.get_or_init(|| {
        let path = framework().map(|f| f.join("Chromium Embedded Framework"));
        let Some(path) = path.and_then(|p| CString::new(p.as_os_str().as_bytes()).ok()) else {
            return false;
        };
        // SAFETY: a string that ends with a zero.
        let loaded = unsafe { load_library(Some(&*path.as_ptr().cast())) == 1 };
        if loaded {
            let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
        }
        loaded
    })
}

// --- The application object -----------------------------------------------

/// Whether the application object is passing on an event, as Chromium says.
static HANDLING: AtomicBool = AtomicBool::new(false);

extern "C-unwind" fn is_handling(_: &AnyObject, _: Sel) -> Bool {
    Bool::new(HANDLING.load(Ordering::Relaxed))
}

extern "C-unwind" fn set_handling(_: &AnyObject, _: Sel, on: Bool) {
    HANDLING.store(on.as_bool(), Ordering::Relaxed);
}

/// Gives the application object the methods of Chromium's
/// `CrAppControlProtocol`. GPUI makes the object, so its class gets them
/// afterwards.
pub(super) fn get_application_ready() {
    type Get = extern "C-unwind" fn(&AnyObject, Sel) -> Bool;
    type Set = extern "C-unwind" fn(&AnyObject, Sel, Bool);
    let kind = Bool::ENCODING;
    let object = AnyObject::ENCODING_REF;
    let get_types = CString::new(format!("{kind}{object}{}", Sel::ENCODING));
    let set_types = CString::new(format!("v{object}{}{kind}", Sel::ENCODING));
    let (Ok(get_types), Ok(set_types)) = (get_types, set_types) else {
        return;
    };
    // SAFETY: the functions have the types that are given with them, and
    // class_addMethod leaves methods alone that are already there.
    unsafe {
        let application: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let class = ffi::object_getClass(application)
            .cast::<AnyClass>()
            .cast_mut();
        ffi::class_addMethod(
            class,
            sel!(isHandlingSendEvent),
            std::mem::transmute::<Get, Imp>(is_handling),
            get_types.as_ptr(),
        );
        ffi::class_addMethod(
            class,
            sel!(setHandlingSendEvent:),
            std::mem::transmute::<Set, Imp>(set_handling),
            set_types.as_ptr(),
        );
        for name in [c"CrAppProtocol", c"CrAppControlProtocol", c"CefAppProtocol"] {
            let protocol = ffi::objc_getProtocol(name.as_ptr());
            if !protocol.is_null() {
                ffi::class_addProtocol(class, protocol);
            }
        }
    }
}

// --- Turns on the event loop ----------------------------------------------

/// Chromium gets a turn at least this often, in seconds.
const TURN: f64 = 1.0 / 30.0;
/// The timer that gives it one; a `CFRunLoopTimer` that is never let go.
static TIMER: AtomicUsize = AtomicUsize::new(0);
/// When it goes off next, if Chromium asked for that.
static ASKED: Mutex<Option<f64>> = Mutex::new(None);

unsafe extern "C-unwind" fn turn(_: *mut CFRunLoopTimer, _: *mut c_void) {
    locked(&ASKED).take();
    do_message_loop_work();
}

/// Starts giving Chromium its turns. Must run on the main thread.
pub(super) fn start_turns() {
    // SAFETY: the timer calls `turn` on the main thread and has no context.
    let timer = unsafe {
        CFRunLoopTimer::new(
            None,
            CFAbsoluteTimeGetCurrent(),
            TURN,
            0,
            0,
            Some(turn),
            std::ptr::null_mut(),
        )
    };
    let (Some(timer), Some(main)) = (timer, CFRunLoop::main()) else {
        return;
    };
    // SAFETY: a constant of the system.
    main.add_timer(Some(&timer), unsafe { kCFRunLoopCommonModes });
    let timer = objc2_core_foundation::CFRetained::into_raw(timer);
    TIMER.store(timer.as_ptr() as usize, Ordering::SeqCst);
}

/// Chromium wants a turn in this many milliseconds. Comes from any thread.
fn ask_for_turn(delay: i64) {
    let timer = TIMER.load(Ordering::SeqCst) as *const CFRunLoopTimer;
    // SAFETY: null, or the timer above, which stays.
    let Some(timer) = (unsafe { timer.as_ref() }) else {
        return;
    };
    let at = CFAbsoluteTimeGetCurrent() + (delay.max(0) as f64 / 1000.0).min(TURN);
    let mut asked = locked(&ASKED);
    if asked.is_none_or(|before| at < before) {
        *asked = Some(at);
        timer.set_next_fire_date(at);
    }
}

wrap_browser_process_handler! {
    pub(super) struct Turns {
        nothing: (),
    }

    impl BrowserProcessHandler {
        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            ask_for_turn(delay_ms);
        }
    }
}

/// Lets the main thread's event loop run for a while, for programs without
/// an app that does.
pub(super) fn run_loop(time: Duration) {
    // SAFETY: a constant of the system.
    let mode = unsafe { kCFRunLoopDefaultMode };
    CFRunLoop::run_in_mode(mode, time.as_secs_f64(), false);
}

// --- Keys -------------------------------------------------------------------

/// macOS's own code for a key, and the character that comes with it.
pub(super) fn key(windows: u16) -> Option<(i32, u16)> {
    Some(match windows {
        8 => (51, 0x7F),
        9 => (48, 9),
        13 => (36, 13),
        27 => (53, 27),
        33 => (116, 0xF72C),
        34 => (121, 0xF72D),
        35 => (119, 0xF72B),
        36 => (115, 0xF729),
        37 => (123, 0xF702),
        38 => (126, 0xF700),
        39 => (124, 0xF703),
        40 => (125, 0xF701),
        46 => (117, 0xF728),
        // The keys of SongSelect's player: 0, F and K.
        48 => (29, u16::from(b'0')),
        70 => (3, u16::from(b'f')),
        75 => (40, u16::from(b'k')),
        _ => return None,
    })
}
