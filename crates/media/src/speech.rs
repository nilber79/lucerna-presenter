//! Turns what is said at an audio input into words, on this computer: with
//! sherpa-onnx (<https://github.com/k2-fsa/sherpa-onnx>, Apache License 2.0)
//! and a speech model. Neither comes with Lucerna; they are downloaded when
//! captions are turned on.

#![allow(unsafe_code)]

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::{Path, PathBuf},
    ptr::null,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use gstreamer as gst;
use libloading::Library;

use crate::{
    OpenError,
    sound_in::{Input, Listener},
};

/// The sound that the model wants: this many samples a second, one channel.
const RATE: i32 = 16_000;

/// What a sentence begins with. Without it the model misses the first word,
/// and leaves out capitals and punctuation.
const SILENCE: [f32; RATE as usize / 2] = [0.0; RATE as usize / 2];

/// With more than this many seconds waiting, some are left out: captions
/// that are far behind help nobody.
const FAR_BEHIND: usize = 6;

/// The library's files, in the order they have to be opened.
#[cfg(windows)]
pub const LIBRARY: [&str; 2] = ["onnxruntime.dll", "sherpa-onnx-c-api.dll"];
/// The library's files, in the order they have to be opened.
#[cfg(target_os = "macos")]
pub const LIBRARY: [&str; 2] = ["libonnxruntime.dylib", "libsherpa-onnx-c-api.dylib"];
/// The library's files, in the order they have to be opened.
#[cfg(not(any(windows, target_os = "macos")))]
pub const LIBRARY: [&str; 2] = ["libonnxruntime.so", "libsherpa-onnx-c-api.so"];

/// The model's files.
pub const MODEL: [&str; 4] = [
    "encoder.int8.onnx",
    "decoder.int8.onnx",
    "joiner.int8.onnx",
    "tokens.txt",
];

/// What came of listening.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// The model is loaded. It listens from now on.
    Ready,
    /// What was said since the last sentence ended. The last words may
    /// still change.
    Words(String),
    /// The sentence ended.
    Pause,
    /// This computer is too slow: some of what was said is left out.
    Behind,
    /// Why nothing can be heard, or that it can be again.
    Input(Option<String>),
    /// It can't start, and won't try again.
    Failed(String),
}

/// Listens to someone speaking until it is dropped.
pub struct SpeechListener {
    over: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl SpeechListener {
    /// Listens to the audio input with this id. `folder` has the library and
    /// the model. `language` is a code such as "en", or "auto".
    pub fn start(
        folder: PathBuf,
        input: String,
        language: &str,
        tell: impl Fn(Said) + Send + Sync + 'static,
    ) -> Self {
        let hears = move |hear: Hear| Listener::start(input, speech_sound, hear);
        Self::listen(folder, language, hears, tell)
    }

    fn listen(
        folder: PathBuf,
        language: &str,
        input: impl FnOnce(Hear) -> Listener + Send + 'static,
        tell: impl Fn(Said) + Send + Sync + 'static,
    ) -> Self {
        let over = Arc::new(AtomicBool::new(false));
        let (ends, tell) = (over.clone(), Arc::new(tell));
        let language = language.to_string();
        let thread = std::thread::spawn(move || {
            let recognizer = match Recognizer::open(&folder, &language) {
                Ok(recognizer) => recognizer,
                Err(OpenError(problem)) => return tell(Said::Failed(problem)),
            };
            if ends.load(Ordering::Relaxed) {
                return;
            }
            tell(Said::Ready);
            let (send, sound) = channel();
            let problems = tell.clone();
            let _listener = input(Box::new(move |input| match input {
                Input::Sound(sample) => pass_on(sample, &send),
                Input::Problem(problem) => problems(Said::Input(problem)),
            }));
            recognize(&recognizer, &sound, &ends, &*tell);
        });
        Self { over, thread }
    }

    /// Stops, and waits a moment until nothing works any more. The library
    /// must not be in use when the app ends.
    pub fn finish(self) {
        self.over.store(true, Ordering::Relaxed);
        let start = Instant::now();
        while !self.thread.is_finished() && start.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

type Hear = Box<dyn Fn(Input) + Send + Sync>;

impl Drop for SpeechListener {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
    }
}

fn speech_sound() -> gst::Caps {
    gst::Caps::builder("audio/x-raw")
        .field("format", "F32LE")
        .field("layout", "interleaved")
        .field("rate", RATE)
        .field("channels", 1)
        .build()
}

fn pass_on(sample: &gst::Sample, to: &Sender<Vec<f32>>) {
    if let Some(map) = sample.buffer().and_then(|b| b.map_readable().ok()) {
        let samples = map.as_chunks::<4>().0.iter();
        let _ = to.send(samples.map(|s| f32::from_le_bytes(*s)).collect());
    }
}

fn recognize(
    recognizer: &Recognizer,
    sound: &Receiver<Vec<f32>>,
    ends: &AtomicBool,
    tell: &impl Fn(Said),
) {
    let mut told = String::new();
    while !ends.load(Ordering::Relaxed) {
        let mut waiting = match sound.recv_timeout(Duration::from_millis(200)) {
            Ok(first) => first,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        waiting.extend(sound.try_iter().flatten());
        if waiting.len() > FAR_BEHIND * RATE as usize {
            waiting.drain(..waiting.len() - RATE as usize);
            tell(Said::Behind);
        }
        recognizer.hear(&waiting);
        while recognizer.step() {
            let words = recognizer.words();
            if !words.is_empty() && words != told {
                tell(Said::Words(words.clone()));
                told = words;
            }
            if ends.load(Ordering::Relaxed) {
                return;
            }
        }
        if recognizer.sentence_ended() {
            if !told.is_empty() {
                tell(Said::Pause);
                told.clear();
            }
        }
    }
}

/// The words in `sound`, which has `rate` samples a second. For trying
/// whether everything in `folder` works here.
pub fn words_in(
    folder: &Path,
    (sound, rate): (&[f32], i32),
    language: &str,
) -> Result<String, OpenError> {
    let recognizer = Recognizer::open(folder, language)?;
    recognizer.hear_at(sound, rate);
    recognizer.hear_at(&vec![0.0; rate as usize], rate);
    while recognizer.step() {}
    Ok(recognizer.words())
}

/// The model with one stream of sound.
struct Recognizer {
    api: &'static Api,
    model: *const c_void,
    stream: *const c_void,
}

impl Recognizer {
    fn open(folder: &Path, language: &str) -> Result<Self, OpenError> {
        let api = Api::get(folder)?;
        let text = |text: &str| CString::new(text).map_err(|e| OpenError(e.to_string()));
        let file = |name: &str| {
            let file = folder.join(name);
            if !file.is_file() {
                return Err(OpenError(format!("{name} is missing")));
            }
            text(&file.to_string_lossy())
        };
        let [encoder, decoder, joiner, tokens] = MODEL.map(file);
        let (encoder, decoder, joiner, tokens) = (encoder?, decoder?, joiner?, tokens?);
        let (cpu, greedy) = (c"cpu", c"greedy_search");
        let config = Config {
            rate: RATE,
            features: 80,
            encoder: encoder.as_ptr(),
            decoder: decoder.as_ptr(),
            joiner: joiner.as_ptr(),
            tokens: tokens.as_ptr(),
            threads: threads(),
            provider: cpu.as_ptr(),
            decoding: greedy.as_ptr(),
            active_paths: 4,
            endpoints: 1,
            silence_alone: 2.4,
            silence_after_words: 0.9,
            longest: 120.0,
            ..Config::default()
        };
        let (key, value) = (c"language", text(language)?);
        // SAFETY: The texts live until the calls are over, and the library
        // copies them. `Config` is laid out as in version 2.0.4, the only one
        // Lucerna downloads. A null pointer is an unset text to it.
        unsafe {
            let model = (api.create)(&config);
            if model.is_null() {
                return Err(OpenError("the speech model doesn\u{2019}t open".into()));
            }
            let stream = (api.stream)(model);
            if stream.is_null() {
                (api.destroy)(model);
                return Err(OpenError("the speech model doesn\u{2019}t start".into()));
            }
            if !language.is_empty() {
                (api.option)(stream, key.as_ptr(), value.as_ptr());
            }
            let recognizer = Self { api, model, stream };
            recognizer.hear(&SILENCE);
            Ok(recognizer)
        }
    }

    fn hear(&self, sound: &[f32]) {
        self.hear_at(sound, RATE);
    }

    fn hear_at(&self, sound: &[f32], rate: i32) {
        // SAFETY: The library copies the samples.
        unsafe { (self.api.accept)(self.stream, rate, sound.as_ptr(), sound.len() as c_int) }
    }

    /// Works on the next piece of sound, if there is a whole one.
    fn step(&self) -> bool {
        // SAFETY: Both are alive, and only this thread uses them.
        unsafe {
            if (self.api.ready)(self.model, self.stream) == 0 {
                return false;
            }
            (self.api.decode)(self.model, self.stream);
        }
        true
    }

    /// What was said since the last sentence ended.
    fn words(&self) -> String {
        // SAFETY: The answer is a text that ends with a zero, until it is
        // given back.
        let answer = unsafe {
            let answer = (self.api.result)(self.model, self.stream);
            if answer.is_null() {
                return String::new();
            }
            let text = CStr::from_ptr(answer).to_string_lossy().into_owned();
            (self.api.give_back)(answer);
            text
        };
        words_of(&answer)
    }

    /// Whether there was a pause. If so, a new sentence begins.
    fn sentence_ended(&self) -> bool {
        // SAFETY: As in `step`.
        unsafe {
            let ended = (self.api.endpoint)(self.model, self.stream) != 0;
            if ended {
                (self.api.reset)(self.model, self.stream);
                self.hear(&SILENCE);
            }
            ended
        }
    }
}

impl Drop for Recognizer {
    fn drop(&mut self) {
        // SAFETY: Nothing uses them afterwards.
        unsafe {
            (self.api.destroy_stream)(self.stream);
            (self.api.destroy)(self.model);
        }
    }
}

/// The text in the library's answer, with single spaces.
fn words_of(answer: &str) -> String {
    let answer: serde_json::Value = serde_json::from_str(answer).unwrap_or_default();
    let text = answer["text"].as_str().unwrap_or_default();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Two do well; more only take the processor away from the video.
fn threads() -> i32 {
    let there = std::thread::available_parallelism().map_or(1, usize::from);
    if there >= 4 { 2 } else { 1 }
}

/// `SherpaOnnxOnlineRecognizerConfig` of version 2.0.4.
#[repr(C)]
struct Config {
    rate: i32,
    features: i32,
    encoder: *const c_char,
    decoder: *const c_char,
    joiner: *const c_char,
    paraformer: [*const c_char; 2],
    zipformer: *const c_char,
    tokens: *const c_char,
    threads: i32,
    provider: *const c_char,
    debug: i32,
    model_type: *const c_char,
    modeling_unit: *const c_char,
    bpe_vocab: *const c_char,
    tokens_buf: *const c_char,
    tokens_buf_size: i32,
    nemo_ctc: *const c_char,
    tone_ctc: *const c_char,
    kaldi: *const c_char,
    decoding: *const c_char,
    active_paths: i32,
    endpoints: i32,
    silence_alone: f32,
    silence_after_words: f32,
    longest: f32,
    hotwords_file: *const c_char,
    hotwords_score: f32,
    graph: *const c_char,
    graph_active: i32,
    rule_fsts: *const c_char,
    rule_fars: *const c_char,
    blank_penalty: f32,
    hotwords_buf: *const c_char,
    hotwords_buf_size: i32,
    homophones: [*const c_char; 3],
}

impl Default for Config {
    fn default() -> Self {
        Self {
            rate: 0,
            features: 0,
            encoder: null(),
            decoder: null(),
            joiner: null(),
            paraformer: [null(); 2],
            zipformer: null(),
            tokens: null(),
            threads: 1,
            provider: null(),
            debug: 0,
            model_type: null(),
            modeling_unit: null(),
            bpe_vocab: null(),
            tokens_buf: null(),
            tokens_buf_size: 0,
            nemo_ctc: null(),
            tone_ctc: null(),
            kaldi: null(),
            decoding: null(),
            active_paths: 0,
            endpoints: 0,
            silence_alone: 0.0,
            silence_after_words: 0.0,
            longest: 0.0,
            hotwords_file: null(),
            hotwords_score: 0.0,
            graph: null(),
            graph_active: 0,
            rule_fsts: null(),
            rule_fars: null(),
            blank_penalty: 0.0,
            hotwords_buf: null(),
            hotwords_buf_size: 0,
            homophones: [null(); 3],
        }
    }
}

/// The functions of the library that are used.
struct Api {
    create: unsafe extern "C" fn(*const Config) -> *const c_void,
    destroy: unsafe extern "C" fn(*const c_void),
    stream: unsafe extern "C" fn(*const c_void) -> *const c_void,
    destroy_stream: unsafe extern "C" fn(*const c_void),
    option: unsafe extern "C" fn(*const c_void, *const c_char, *const c_char),
    accept: unsafe extern "C" fn(*const c_void, c_int, *const f32, c_int),
    ready: unsafe extern "C" fn(*const c_void, *const c_void) -> c_int,
    decode: unsafe extern "C" fn(*const c_void, *const c_void),
    result: unsafe extern "C" fn(*const c_void, *const c_void) -> *const c_char,
    give_back: unsafe extern "C" fn(*const c_char),
    endpoint: unsafe extern "C" fn(*const c_void, *const c_void) -> c_int,
    reset: unsafe extern "C" fn(*const c_void, *const c_void),
}

impl Api {
    /// The library in `folder`, or the one that is open already.
    fn get(folder: &Path) -> Result<&'static Self, OpenError> {
        static OPEN: OnceLock<Api> = OnceLock::new();
        if let Some(api) = OPEN.get() {
            return Ok(api);
        }
        let api = Self::open(folder)?;
        Ok(OPEN.get_or_init(|| api))
    }

    fn open(folder: &Path) -> Result<Self, OpenError> {
        let fail = |error| OpenError(format!("The speech program doesn\u{2019}t open: {error}"));
        // SAFETY: These are sherpa-onnx's own files, checked when they were
        // downloaded. The functions are declared as in its header file, and
        // the library is never unloaded, so they stay valid.
        unsafe {
            // Windows has an `onnxruntime.dll` of its own, an older one. With
            // ours open first, the second file takes that.
            let runtime = open_file(&folder.join(LIBRARY[0])).map_err(fail)?;
            std::mem::forget(runtime);
            let library = open_file(&folder.join(LIBRARY[1])).map_err(fail)?;
            let api = Self {
                create: *library
                    .get(b"SherpaOnnxCreateOnlineRecognizer\0")
                    .map_err(fail)?,
                destroy: *library
                    .get(b"SherpaOnnxDestroyOnlineRecognizer\0")
                    .map_err(fail)?,
                stream: *library
                    .get(b"SherpaOnnxCreateOnlineStream\0")
                    .map_err(fail)?,
                destroy_stream: *library
                    .get(b"SherpaOnnxDestroyOnlineStream\0")
                    .map_err(fail)?,
                option: *library
                    .get(b"SherpaOnnxOnlineStreamSetOption\0")
                    .map_err(fail)?,
                accept: *library
                    .get(b"SherpaOnnxOnlineStreamAcceptWaveform\0")
                    .map_err(fail)?,
                ready: *library
                    .get(b"SherpaOnnxIsOnlineStreamReady\0")
                    .map_err(fail)?,
                decode: *library
                    .get(b"SherpaOnnxDecodeOnlineStream\0")
                    .map_err(fail)?,
                result: *library
                    .get(b"SherpaOnnxGetOnlineStreamResultAsJson\0")
                    .map_err(fail)?,
                give_back: *library
                    .get(b"SherpaOnnxDestroyOnlineStreamResultJson\0")
                    .map_err(fail)?,
                endpoint: *library
                    .get(b"SherpaOnnxOnlineStreamIsEndpoint\0")
                    .map_err(fail)?,
                reset: *library
                    .get(b"SherpaOnnxOnlineStreamReset\0")
                    .map_err(fail)?,
            };
            std::mem::forget(library);
            Ok(api)
        }
    }
}

#[cfg(windows)]
unsafe fn open_file(file: &Path) -> Result<Library, libloading::Error> {
    use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library as Dll};
    // SAFETY: As the caller says. What the file needs is looked for beside it.
    unsafe { Dll::load_with_flags(file, LOAD_WITH_ALTERED_SEARCH_PATH) }.map(Library::from)
}

#[cfg(not(windows))]
unsafe fn open_file(file: &Path) -> Result<Library, libloading::Error> {
    // SAFETY: As the caller says.
    unsafe { Library::new(file) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gstreamer::prelude::*;

    #[test]
    fn the_config_is_laid_out_as_in_the_header() {
        // Measured with version 2.0.4 on a 64-bit computer.
        assert_eq!(size_of::<Config>(), 280);
        assert_eq!(std::mem::offset_of!(Config, decoding), 152);
        assert_eq!(std::mem::offset_of!(Config, silence_alone), 168);
    }

    #[test]
    fn words_come_out_of_the_answer() {
        let answer = r#"{ "text": " Good  morning.", "tokens": [] }"#;
        assert_eq!(words_of(answer), "Good morning.");
        assert_eq!(words_of("no"), "");
    }

    #[test]
    fn it_says_what_is_missing() {
        let (tell, told) = channel();
        let folder = std::env::temp_dir().join("lucerna no speech here");
        let _listener = SpeechListener::start(folder, "none".into(), "en", move |said| {
            let _ = tell.send(said);
        });
        let first = told.recv_timeout(Duration::from_secs(10)).expect("told");
        assert!(matches!(first, Said::Failed(_)), "{first:?}");
    }

    /// Needs the library and the model in the folder `LUCERNA_SPEECH`, and a
    /// sound file in `LUCERNA_SPOKEN`. Run it with `--ignored --nocapture`.
    #[test]
    #[ignore = "needs the speech model"]
    fn a_recording_becomes_words() {
        crate::gst::init().expect("GStreamer starts");
        let folder = std::env::var_os("LUCERNA_SPEECH").expect("a folder");
        let file = std::env::var("LUCERNA_SPOKEN").expect("a file");
        let source = move || {
            gst::parse::bin_from_description(
                &format!("filesrc location=\"{file}\" ! wavparse ! identity sync=true"),
                true,
            )
            .map(|bin| bin.upcast())
            .map_err(|e| OpenError(e.to_string()))
        };
        let (tell, told) = channel();
        let hears = move |hear: Hear| Listener::listen(source, speech_sound, hear);
        let language = std::env::var("LUCERNA_LANGUAGE").unwrap_or("en".into());
        let _listener = SpeechListener::listen(folder.into(), &language, hears, move |said| {
            let _ = tell.send((said, std::time::Instant::now()));
        });
        let start = std::time::Instant::now();
        let mut words = 0;
        loop {
            let (said, at) = told.recv_timeout(Duration::from_secs(30)).expect("told");
            println!("{:6.2} {said:?}", (at - start).as_secs_f32());
            match said {
                Said::Words(_) => words += 1,
                Said::Input(Some(_)) => break,
                Said::Failed(problem) => panic!("{problem}"),
                _ => {}
            }
        }
        assert!(words > 3);
    }
}
