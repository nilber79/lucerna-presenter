//! Pictures over the network with NDI, both ways, through the library NDI's
//! own installer puts on the computer. Lucerna doesn't come with it: its
//! license doesn't go together with that of a free program.
//!
//! NDI® is a registered trademark of Vizrt NDI AB.

#![allow(unsafe_code)]

use std::{
    env,
    ffi::{CStr, CString, c_char, c_float, c_int, c_void},
    path::{Path, PathBuf},
    ptr, slice,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app::{AppSrc, AppStreamType};
use libloading::Library;

use crate::OpenError;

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

/// `NDIlib_source_t`
#[repr(C)]
struct Source {
    name: *const c_char,
    address: *const c_char,
}

/// `NDIlib_recv_create_v3_t`
#[repr(C)]
struct CreateWatcher {
    source: Source,
    colors: c_int,
    bandwidth: c_int,
    halves: bool,
    own_name: *const c_char,
}

/// Pictures come as UYVY, or as BGRA if they have see-through parts.
const UYVY_OR_BGRA: c_int = 1;

/// Not the small version meant for previews.
const FULL_SIZE: c_int = 100;

/// `NDIlib_frame_type_video`
const GOT_PICTURE: c_int = 1;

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

impl Default for VideoFrame {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            kind: 0,
            rate: 0,
            per: 1,
            aspect: 0.0,
            lines: PROGRESSIVE,
            timecode: 0,
            data: ptr::null(),
            stride: 0,
            metadata: ptr::null(),
            timestamp: 0,
        }
    }
}

/// The functions of the library that Lucerna uses.
#[derive(Clone, Copy)]
struct Ndi {
    create: unsafe extern "C" fn(*const CreateSender) -> *mut c_void,
    destroy: unsafe extern "C" fn(*mut c_void),
    send: unsafe extern "C" fn(*mut c_void, *const VideoFrame),
    connections: unsafe extern "C" fn(*mut c_void, u32) -> c_int,
    find: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    found: unsafe extern "C" fn(*mut c_void, *mut u32) -> *const Source,
    watch: unsafe extern "C" fn(*const CreateWatcher) -> *mut c_void,
    stop_watching: unsafe extern "C" fn(*mut c_void),
    next:
        unsafe extern "C" fn(*mut c_void, *mut VideoFrame, *mut c_void, *mut c_void, u32) -> c_int,
    give_back: unsafe extern "C" fn(*mut c_void, *const VideoFrame),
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

fn load() -> Result<Ndi, OpenError> {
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
    Err(trouble.unwrap_or_else(missing))
}

fn open(place: &Path) -> Result<Ndi, OpenError> {
    let fail = |error| OpenError(format!("NDI doesn\u{2019}t open: {error}"));
    // SAFETY: This is NDI's own library, from the folder its installer uses.
    // The functions are declared as in its header files, version 5 and 6
    // alike, and it is never unloaded, so they stay valid.
    unsafe {
        let library = Library::new(place).map_err(fail)?;
        let start: unsafe extern "C" fn() -> bool =
            *library.get(b"NDIlib_initialize\0").map_err(fail)?;
        let ndi = Ndi {
            create: *library.get(b"NDIlib_send_create\0").map_err(fail)?,
            destroy: *library.get(b"NDIlib_send_destroy\0").map_err(fail)?,
            send: *library.get(b"NDIlib_send_send_video_v2\0").map_err(fail)?,
            connections: *library
                .get(b"NDIlib_send_get_no_connections\0")
                .map_err(fail)?,
            find: *library.get(b"NDIlib_find_create_v2\0").map_err(fail)?,
            found: *library
                .get(b"NDIlib_find_get_current_sources\0")
                .map_err(fail)?,
            watch: *library.get(b"NDIlib_recv_create_v3\0").map_err(fail)?,
            stop_watching: *library.get(b"NDIlib_recv_destroy\0").map_err(fail)?,
            next: *library.get(b"NDIlib_recv_capture_v2\0").map_err(fail)?,
            give_back: *library.get(b"NDIlib_recv_free_video_v2\0").map_err(fail)?,
        };
        std::mem::forget(library);
        if !start() {
            return Err(OpenError(
                "NDI doesn\u{2019}t work with this computer\u{2019}s processor".into(),
            ));
        }
        Ok(ndi)
    }
}

/// A picture to send, four bytes per pixel, with nothing between the rows.
pub struct Picture<'a> {
    /// The rows.
    pub bytes: &'a [u8],
    /// Pixels across and down.
    pub size: (u32, u32),
    /// Whether red comes first, not blue.
    pub is_rgba: bool,
    /// Whether the fourth byte says how solid a pixel is. Colors are not
    /// multiplied by it.
    pub has_alpha: bool,
    /// Pictures in a number of seconds.
    pub rate: (u32, u32),
}

/// A source other computers can find on the network.
pub struct Sender {
    ndi: Ndi,
    sender: *mut c_void,
}

impl Sender {
    /// Puts a source called `name` on the network.
    pub fn new(name: &str) -> Result<Self, OpenError> {
        let ndi = load()?;
        let name = c_name(name);
        let create = CreateSender {
            name: name.as_ptr(),
            groups: ptr::null(),
            // Whoever sends keeps the time.
            clock_video: false,
            clock_audio: false,
        };
        // SAFETY: NDI copies what it needs from the description.
        let sender = unsafe { (ndi.create)(&create) };
        if sender.is_null() {
            return Err(OpenError("NDI couldn\u{2019}t start sending".into()));
        }
        Ok(Self { ndi, sender })
    }

    /// Sends a picture.
    pub fn send(&mut self, picture: &Picture<'_>) {
        let (width, height) = picture.size;
        if picture.bytes.len() != width as usize * height as usize * 4 {
            return;
        }
        let frame = VideoFrame {
            width: width as c_int,
            height: height as c_int,
            kind: four_letters(match (picture.is_rgba, picture.has_alpha) {
                (false, false) => *b"BGRX",
                (false, true) => *b"BGRA",
                (true, false) => *b"RGBX",
                (true, true) => *b"RGBA",
            }),
            rate: picture.rate.0 as c_int,
            per: picture.rate.1 as c_int,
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
    }

    /// How many are watching.
    pub fn watchers(&mut self) -> u32 {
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

/// How the names of sources start among the cameras.
const SOURCE: &str = "NDI: ";

/// Whether sources are listed among the cameras.
static LISTED: AtomicBool = AtomicBool::new(false);

/// Lists the sources on the network among the cameras, or not.
pub fn list_sources(on: bool) {
    LISTED.store(on, Ordering::Release);
}

/// What looks for sources. It keeps looking while the program runs, so the
/// list is whole the next time.
struct Finder(*mut c_void);

// SAFETY: NDI's finders can be used from any thread; the mutex around this
// one keeps them from using it at once, which its answers don't survive.
unsafe impl Send for Finder {}

/// The names of the sources on the network, for the list of cameras. Takes
/// up to a second and a half.
pub(crate) fn sources() -> Vec<String> {
    static FINDER: Mutex<Option<Finder>> = Mutex::new(None);
    if !LISTED.load(Ordering::Acquire) {
        return Vec::new();
    }
    let Ok(ndi) = load() else {
        return Vec::new();
    };
    let mut finder = FINDER.lock().unwrap_or_else(PoisonError::into_inner);
    let is_new = finder.is_none();
    // SAFETY: Without a description it finds what everyone sees.
    let Finder(looking) = finder.get_or_insert_with(|| Finder(unsafe { (ndi.find)(ptr::null()) }));
    if looking.is_null() {
        *finder = None;
        return Vec::new();
    }
    if is_new {
        // Computers answer one after another.
        std::thread::sleep(Duration::from_millis(1500));
    }
    let mut count = 0;
    // SAFETY: The finder is alive. What it gives stays valid until the next
    // question, which has to wait for the lock.
    let mut names: Vec<String> = unsafe {
        let found = (ndi.found)(*looking, &mut count);
        if found.is_null() {
            return Vec::new();
        }
        slice::from_raw_parts(found, count as usize)
            .iter()
            .filter(|s| !s.name.is_null())
            .map(|s| format!("{SOURCE}{}", CStr::from_ptr(s.name).to_string_lossy()))
            .collect()
    };
    names.sort();
    names
}

/// Something that watches a source.
struct Watcher {
    ndi: Ndi,
    watcher: *mut c_void,
}

// SAFETY: It is made on one thread and used on another, never on both.
unsafe impl Send for Watcher {}

impl Drop for Watcher {
    fn drop(&mut self) {
        // SAFETY: Nothing uses it afterwards.
        unsafe { (self.ndi.stop_watching)(self.watcher) }
    }
}

/// If `camera` is a source on the network, a pipeline element with its
/// pictures. It needn't be there yet: NDI waits for it.
pub(crate) fn source(camera: &str) -> Option<Result<gst::Element, OpenError>> {
    camera.strip_prefix(SOURCE).map(watch)
}

fn watch(name: &str) -> Result<gst::Element, OpenError> {
    crate::gst::init()?;
    let ndi = load()?;
    let name = c_name(name);
    let create = CreateWatcher {
        source: Source {
            name: name.as_ptr(),
            address: ptr::null(),
        },
        colors: UYVY_OR_BGRA,
        bandwidth: FULL_SIZE,
        halves: false,
        own_name: ptr::null(),
    };
    // SAFETY: NDI copies what it needs from the description.
    let watcher = unsafe { (ndi.watch)(&create) };
    if watcher.is_null() {
        return Err(OpenError("NDI couldn\u{2019}t watch this source".into()));
    }
    let watcher = Watcher { ndi, watcher };
    let to = AppSrc::builder()
        .is_live(true)
        .do_timestamp(true)
        .format(gst::Format::Time)
        .stream_type(AppStreamType::Stream)
        .build();
    // The newest picture matters most.
    to.set_property("max-buffers", 2u64);
    to.set_property_from_str("leaky-type", "downstream");
    let element = to.clone().upcast();
    let to = to.downgrade();
    std::thread::Builder::new()
        .name("ndi".into())
        .spawn(move || {
            let mut size = None;
            // Ends once the pipeline is gone.
            while let Some(to) = to.upgrade() {
                pass_on(&watcher, &to, &mut size);
            }
        })
        .map_err(|error| OpenError(format!("could not start a thread: {error}")))?;
    Ok(element)
}

/// What a stream of pictures is like: across, down, kind and rate.
type Shape = (c_int, c_int, u32, c_int, c_int);

/// Waits a moment for a picture and hands it to the pipeline.
fn pass_on(watcher: &Watcher, to: &AppSrc, known: &mut Option<Shape>) {
    let mut frame = VideoFrame::default();
    // SAFETY: The frame is there to be filled, and NULL says that sound and
    // notes aren't wanted.
    let got = unsafe {
        (watcher.ndi.next)(
            watcher.watcher,
            &mut frame,
            ptr::null_mut(),
            ptr::null_mut(),
            250,
        )
    };
    if got != GOT_PICTURE {
        return;
    }
    let format = match frame.kind.to_le_bytes() {
        [b'U', b'Y', b'V', b'Y'] => Some(("UYVY", 2)),
        [b'B', b'G', b'R', b'A'] => Some(("BGRA", 4)),
        [b'B', b'G', b'R', b'X'] => Some(("BGRx", 4)),
        _ => None,
    };
    if let Some((format, per_pixel)) = format
        && !frame.data.is_null()
        && frame.width > 0
        && frame.height > 0
        && frame.stride >= frame.width * per_pixel
    {
        let shape = (frame.width, frame.height, frame.kind, frame.rate, frame.per);
        if *known != Some(shape) {
            *known = Some(shape);
            let caps = gst::Caps::builder("video/x-raw")
                .field("format", format)
                .field("width", frame.width)
                .field("height", frame.height)
                .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                .field(
                    "framerate",
                    gst::Fraction::new(frame.rate.max(0), frame.per.max(1)),
                )
                .build();
            to.set_caps(Some(&caps));
        }
        let row = (frame.width * per_pixel) as usize;
        let stride = frame.stride as usize;
        // GStreamer's rows end on every fourth byte.
        let padded = row.next_multiple_of(4);
        let height = frame.height as usize;
        // SAFETY: NDI says so many rows of so many bytes are there, until
        // the frame is given back below. Of the last one only what is seen.
        let bytes = unsafe { slice::from_raw_parts(frame.data, stride * (height - 1) + row) };
        let mut picture = Vec::with_capacity(padded * height);
        for line in bytes.chunks(stride) {
            picture.extend_from_slice(&line[..row]);
            picture.resize(picture.len().next_multiple_of(padded), 0);
        }
        // While the pipeline starts or stops there is nowhere to put it.
        to.push_buffer(gst::Buffer::from_slice(picture)).ok();
    }
    // SAFETY: The frame came from this watcher and isn't used anymore.
    unsafe { (watcher.ndi.give_back)(watcher.watcher, &frame) }
}

fn c_name(name: &str) -> CString {
    CString::new(name.replace('\0', "")).unwrap_or_default()
}

fn missing() -> OpenError {
    OpenError("NDI isn\u{2019}t installed".into())
}
