//! Watches a source.

use std::{
    io::{self, BufReader, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use crate::{
    codec::{Codec, Quality},
    discovery, lock,
    protocol::{self, About, Message},
};

/// How long to wait before looking for a source again.
const AGAIN: Duration = Duration::from_millis(500);

/// How long a computer may take to answer.
const PATIENCE: Duration = Duration::from_secs(2);

/// A source that says nothing for this long is asked again.
const SILENCE: Duration = Duration::from_secs(10);

/// How the pixels of a picture are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pixels {
    /// Two pixels in four bytes.
    Uyvy,
    /// Blue, green, red, alpha. Colors aren't multiplied by their alpha.
    Bgra,
}

/// A picture that came in.
#[derive(Debug)]
pub struct Frame {
    /// Its rows, with nothing between them.
    pub bytes: Vec<u8>,
    /// How its pixels are written.
    pub pixels: Pixels,
    /// Pixels across and down.
    pub size: (u32, u32),
    /// Pictures in a number of seconds.
    pub rate: (u32, u32),
    /// Whether every second row is from a moment later.
    pub has_fields: bool,
    /// Whether the colors are those of high definition (BT.709) and not
    /// those of older television (BT.601).
    pub is_709: bool,
}

#[derive(Default)]
struct Shared {
    stopped: AtomicBool,
    stream: Mutex<Option<TcpStream>>,
}

/// Watches a source until it is dropped.
pub struct Receiver {
    shared: Arc<Shared>,
}

impl Receiver {
    /// Watches the source with this name, and gives its pictures to `take`
    /// on a thread of its own until that says no. The source needn't be
    /// there yet, and may come back.
    pub fn new(name: &str, take: impl FnMut(Frame) -> bool + Send + 'static) -> io::Result<Self> {
        let name = name.to_owned();
        Self::start(move || discovery::places(&name), take)
    }

    /// The same for a source at a known place.
    pub fn at(
        place: SocketAddr,
        take: impl FnMut(Frame) -> bool + Send + 'static,
    ) -> io::Result<Self> {
        Self::start(move || vec![place], take)
    }

    fn start(
        places: impl Fn() -> Vec<SocketAddr> + Send + 'static,
        mut take: impl FnMut(Frame) -> bool + Send + 'static,
    ) -> io::Result<Self> {
        if !crate::is_supported() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "the processor of this computer is too old for OMT",
            ));
        }
        let shared = Arc::<Shared>::default();
        let of_thread = shared.clone();
        std::thread::Builder::new()
            .name("omt-watch".into())
            .spawn(move || {
                let is_stopped = || of_thread.stopped.load(Ordering::Acquire);
                while !is_stopped() {
                    let stream = places()
                        .into_iter()
                        .find_map(|p| TcpStream::connect_timeout(&p, PATIENCE).ok());
                    if let Some(stream) = stream {
                        *lock(&of_thread.stream) = stream.try_clone().ok();
                        if !is_stopped() && watch(stream, &mut take).is_ok() {
                            return;
                        }
                        lock(&of_thread.stream).take();
                    }
                    if !is_stopped() {
                        std::thread::sleep(AGAIN);
                    }
                }
            })?;
        Ok(Self { shared })
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
        if let Some(stream) = lock(&self.shared.stream).take() {
            stream.shutdown(Shutdown::Both).ok();
        }
    }
}

/// Watches until the connection ends, which is an error, or `take` has
/// enough.
fn watch(mut stream: TcpStream, take: &mut impl FnMut(Frame) -> bool) -> io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(SILENCE))?;
    let hello = [protocol::WANT_NOTES, protocol::WANT_PICTURES].map(protocol::note);
    stream.write_all(&hello.concat())?;
    let mut from = BufReader::with_capacity(256 * 1024, stream);
    let mut codec: Option<((u32, u32, u32), Codec)> = None;
    loop {
        let Message::Picture(about, mut packed) = protocol::read(&mut from)? else {
            continue;
        };
        let kind = (about.width, about.height, about.colors);
        if codec.as_ref().is_none_or(|(known, _)| *known != kind) {
            codec = Codec::new(about.width, about.height, Quality::default(), about.colors)
                .map(|codec| (kind, codec));
        }
        let Some((_, codec)) = &mut codec else {
            continue;
        };
        if let Some(frame) = unpack(codec, &about, &mut packed)
            && !take(frame)
        {
            return Ok(());
        }
    }
}

fn unpack(codec: &mut Codec, about: &About, packed: &mut [u8]) -> Option<Frame> {
    if about.flags & protocol::PREVIEW != 0 {
        // Not asked for.
        return None;
    }
    let pixels = if about.flags & protocol::ALPHA != 0 {
        Pixels::Bgra
    } else {
        Pixels::Uyvy
    };
    let bytes = match pixels {
        Pixels::Bgra => codec.unpack_bgra(packed),
        Pixels::Uyvy => codec.unpack_uyvy(packed),
    }?;
    Some(Frame {
        bytes,
        pixels,
        size: (about.width, about.height),
        rate: about.rate,
        has_fields: about.flags & protocol::FIELDS != 0,
        is_709: match about.colors {
            601 => false,
            709 => true,
            _ => about.height >= 720,
        },
    })
}
