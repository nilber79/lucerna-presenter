//! Sends outputs over the network with NDI, through the library NDI's own
//! installer puts on the computer. Lucerna doesn't come with it: its license
//! doesn't go together with that of a free program.
//!
//! NDI® is a registered trademark of Vizrt NDI AB.

#![expect(unsafe_code, reason = "calls NDI's library, which is written in C")]

use std::{
    env,
    ffi::{CString, c_char, c_float, c_int, c_void},
    path::{Path, PathBuf},
    ptr,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use libloading::Library;

use crate::feed::{Format, Picture, Receiver};

/// About NDI; its terms ask for this link wherever it can be chosen.
pub const PAGE: &str = "https://ndi.video";

/// Where the installer is.
pub const INSTALLER: &str = if cfg!(windows) {
    "http://ndi.link/NDIRedistV6"
} else if cfg!(target_os = "macos") {
    "http://ndi.link/NDIRedistV6Apple"
} else {
    PAGE
};

const LIBRARIES: &[&str] = if cfg!(windows) {
    &["Processing.NDI.Lib.x64.dll"]
} else if cfg!(target_os = "macos") {
    &["libndi.dylib"]
} else {
    &["libndi.so.6", "libndi.so.5", "libndi.so"]
};

/// What NDI calls the order of the bytes in a picture.
const fn four_letters(letters: [u8; 4]) -> u32 {
    u32::from_le_bytes(letters)
}

/// Lets NDI work out the time of a picture itself.
const TIME_BY_NDI: i64 = i64::MAX;

/// A whole picture at once, not every other line.
const PROGRESSIVE: c_int = 1;

/// `NDIlib_send_create_t`
#[repr(C)]
struct CreateSender {
    name: *const c_char,
    groups: *const c_char,
    clock_video: bool,
    clock_audio: bool,
}

/// `NDIlib_video_frame_v2_t`
#[repr(C)]
struct VideoFrame {
    width: c_int,
    height: c_int,
    kind: u32,
    rate: c_int,
    per: c_int,
    aspect: c_float,
    lines: c_int,
    timecode: i64,
    data: *const u8,
    stride: c_int,
    metadata: *const c_char,
    timestamp: i64,
}

/// The functions of the library that Lucerna uses.
#[derive(Clone, Copy)]
struct Ndi {
    create: unsafe extern "C" fn(*const CreateSender) -> *mut c_void,
    destroy: unsafe extern "C" fn(*mut c_void),
    send: unsafe extern "C" fn(*mut c_void, *const VideoFrame),
    connections: unsafe extern "C" fn(*mut c_void, u32) -> c_int,
}

/// Found once, it stays loaded.
static LOADED: Mutex<Option<Ndi>> = Mutex::new(None);

/// Whether NDI is on this computer. While it isn't, looks again every other
/// second at most.
pub fn is_there() -> bool {
    static MISSED: Mutex<Option<Instant>> = Mutex::new(None);
    let mut missed = MISSED.lock().unwrap_or_else(PoisonError::into_inner);
    if missed.is_some_and(|at| at.elapsed() < Duration::from_secs(2)) {
        return false;
    }
    let there = load().is_ok();
    *missed = (!there).then(Instant::now);
    there
}

/// The folders NDI's installers use, best first. Its variables tell for
/// certain, but a program that was already running doesn't see them yet.
fn folders() -> Vec<PathBuf> {
    let told = ["NDI_RUNTIME_DIR_V6", "NDI_RUNTIME_DIR_V5"];
    let mut folders: Vec<PathBuf> = told
        .iter()
        .filter_map(env::var_os)
        .map(PathBuf::from)
        .filter(|f| f.is_absolute())
        .collect();
    if cfg!(windows) {
        if let Some(programs) = env::var_os("ProgramFiles").map(PathBuf::from) {
            folders.push(programs.join(r"NDI\NDI 6 Runtime\v6"));
            folders.push(programs.join(r"NDI\NDI 5 Runtime\v5"));
        }
    } else {
        folders.extend(["/usr/local/lib", "/usr/lib"].map(PathBuf::from));
    }
    folders
}

fn load() -> Result<Ndi> {
    let mut loaded = LOADED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(ndi) = *loaded {
        return Ok(ndi);
    }
    let folders = folders();
    let mut places: Vec<PathBuf> = folders
        .iter()
        .flat_map(|folder| LIBRARIES.iter().map(|name| folder.join(name)))
        .filter(|place| place.is_file())
        .collect();
    if cfg!(target_os = "linux") {
        // By name alone, the system looks in the folders it knows.
        places.extend(LIBRARIES.iter().map(PathBuf::from));
    }
    let mut trouble = None;
    for place in places {
        match open(&place) {
            Ok(ndi) => {
                *loaded = Some(ndi);
                return Ok(ndi);
            }
            Err(error) => trouble = Some(error),
        }
    }
    Err(trouble.unwrap_or_else(|| anyhow::anyhow!("NDI isn't installed")))
}

fn open(place: &Path) -> Result<Ndi> {
    // SAFETY: This is NDI's own library, from the folder its installer uses.
    // The functions are declared as in its header files, version 5 and 6
    // alike, and it is never unloaded, so they stay valid.
    unsafe {
        let library = Library::new(place)?;
        let start: unsafe extern "C" fn() -> bool = *library.get(b"NDIlib_initialize\0")?;
        let ndi = Ndi {
            create: *library.get(b"NDIlib_send_create\0")?,
            destroy: *library.get(b"NDIlib_send_destroy\0")?,
            send: *library.get(b"NDIlib_send_send_video_v2\0")?,
            connections: *library.get(b"NDIlib_send_get_no_connections\0")?,
        };
        std::mem::forget(library);
        if !start() {
            bail!("NDI doesn't work with this computer's processor");
        }
        Ok(ndi)
    }
}

/// An output other computers can find on the network.
struct Sender {
    ndi: Ndi,
    sender: *mut c_void,
    format: Format,
}

/// Puts an output on the network.
pub fn sender(format: &Format) -> Result<Box<dyn Receiver>> {
    let ndi = load()?;
    let name = CString::new(format.name.replace('\0', "")).context("the output's name")?;
    let create = CreateSender {
        name: name.as_ptr(),
        groups: ptr::null(),
        // The thread that sends keeps the time.
        clock_video: false,
        clock_audio: false,
    };
    // SAFETY: NDI copies what it needs from the description.
    let sender = unsafe { (ndi.create)(&create) };
    if sender.is_null() {
        bail!("NDI couldn't start sending");
    }
    Ok(Box::new(Sender {
        ndi,
        sender,
        format: format.clone(),
    }))
}

impl Receiver for Sender {
    fn send(&mut self, picture: &Picture) -> Result<()> {
        let (width, height) = self.format.size;
        if picture.bytes.len() != width as usize * height as usize * 4 {
            return Ok(());
        }
        let frame = VideoFrame {
            width: width as c_int,
            height: height as c_int,
            kind: four_letters(match (picture.is_rgba, self.format.clear) {
                (false, false) => *b"BGRX",
                (false, true) => *b"BGRA",
                (true, false) => *b"RGBX",
                (true, true) => *b"RGBA",
            }),
            rate: self.format.rate.0 as c_int,
            per: self.format.rate.1 as c_int,
            aspect: 0.0,
            lines: PROGRESSIVE,
            timecode: TIME_BY_NDI,
            data: picture.bytes.as_ptr(),
            stride: width as c_int * 4,
            metadata: ptr::null(),
            timestamp: 0,
        };
        // SAFETY: The bytes are as many as the frame says, and this call is
        // done with them when it returns.
        unsafe { (self.ndi.send)(self.sender, &frame) }
        Ok(())
    }

    fn watchers(&mut self) -> u32 {
        // SAFETY: The sender lives until this is dropped.
        let count = unsafe { (self.ndi.connections)(self.sender, 0) };
        count.max(0) as u32
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        // SAFETY: Nothing uses the sender afterwards.
        unsafe { (self.ndi.destroy)(self.sender) }
    }
}
