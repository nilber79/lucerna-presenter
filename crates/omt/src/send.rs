//! Sends pictures to everyone who asks for them.

use std::{
    io::{self, Write},
    net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{SyncSender, sync_channel},
    },
    time::{Duration, Instant},
};

use socket2::{Domain, Protocol, Socket, Type};

use crate::{
    codec::{Codec, Quality},
    discovery::{Told, full_name},
    lock,
    protocol::{self, About, Message},
};

/// OMT sources are at the first of these that is free.
const PORTS: std::ops::RangeInclusive<u16> = 6400..=6600;

/// This many pictures wait for a slow receiver. It misses the ones after.
const WAITING: usize = 3;

/// A receiver that takes nothing for this long is gone.
const PATIENCE: Duration = Duration::from_secs(5);

/// A picture to send.
pub struct Picture<'a> {
    /// Its rows, four bytes per pixel, with nothing between them. Colors are
    /// not multiplied by their alpha.
    pub bytes: &'a [u8],
    /// Pixels across and down, at least 16 each.
    pub size: (u32, u32),
    /// Whether a pixel is red, green, blue, alpha, instead of blue, green,
    /// red, alpha.
    pub is_rgba: bool,
    /// Whether alpha means something.
    pub has_alpha: bool,
    /// Pictures in a number of seconds.
    pub rate: (u32, u32),
}

/// What a receiver asked for.
#[derive(Default)]
struct Wishes {
    pictures: AtomicBool,
    preview: AtomicBool,
    /// The number of a [`Quality`], or 0.
    quality: AtomicU32,
    gone: AtomicBool,
}

/// Someone who connected.
struct Peer {
    wishes: Arc<Wishes>,
    stream: TcpStream,
    frames: SyncSender<Arc<Vec<u8>>>,
}

impl Drop for Peer {
    fn drop(&mut self) {
        // Ends both of its threads.
        self.stream.shutdown(Shutdown::Both).ok();
    }
}

#[derive(Default)]
struct Shared {
    peers: Mutex<Vec<Peer>>,
    stopped: AtomicBool,
}

/// A source on the network, until it is dropped.
pub struct Sender {
    shared: Arc<Shared>,
    port: u16,
    codec: Option<((u32, u32, Quality), Codec)>,
    started: Instant,
    turned: Vec<u8>,
    _told: Told,
}

impl Sender {
    /// Makes a source that others see under this name, behind the name of
    /// the computer.
    pub fn new(name: &str) -> io::Result<Self> {
        if !crate::is_supported() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "the processor of this computer is too old for OMT",
            ));
        }
        let listener = listen()?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let shared = Arc::<Shared>::default();
        let of_thread = shared.clone();
        std::thread::Builder::new()
            .name("omt-door".into())
            .spawn(move || let_in(&listener, &of_thread))?;
        Ok(Self {
            shared,
            port,
            codec: None,
            started: Instant::now(),
            turned: Vec::new(),
            _told: Told::new(&full_name(name), port),
        })
    }

    /// Where it is on this computer.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// How many are watching.
    pub fn watchers(&self) -> u32 {
        let mut peers = lock(&self.shared.peers);
        peers.retain(|p| !p.wishes.gone.load(Ordering::Acquire));
        let watching = |p: &&Peer| p.wishes.pictures.load(Ordering::Acquire);
        peers.iter().filter(watching).count() as u32
    }

    /// Sends a picture to everyone who is watching. Says whether it could be
    /// packed.
    pub fn send(&mut self, picture: &Picture<'_>) -> bool {
        if self.watchers() == 0 {
            return true;
        }
        let wanted = lock(&self.shared.peers)
            .iter()
            .map(|p| p.wishes.quality.load(Ordering::Acquire))
            .max();
        let quality = match wanted {
            Some(n) if n == Quality::High as u32 => Quality::High,
            Some(n) if n == Quality::Low as u32 => Quality::Low,
            _ => Quality::Medium,
        };
        let (across, down) = picture.size;
        // The codec takes pixels in pairs; an odd one at the end is left out.
        let width = across & !1;
        let bytes = if picture.is_rgba || width != across {
            self.turned.clear();
            for row in picture.bytes.chunks_exact(across as usize * 4) {
                self.turned.extend_from_slice(&row[..width as usize * 4]);
            }
            if picture.is_rgba {
                for pixel in self.turned.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
            }
            &self.turned
        } else {
            picture.bytes
        };
        let kind = (width, down, quality);
        if self.codec.as_ref().is_none_or(|(known, _)| *known != kind) {
            self.codec = Codec::new(width, down, quality, 0).map(|codec| (kind, codec));
        }
        let Some((_, codec)) = &mut self.codec else {
            return false;
        };
        let about = About {
            width,
            height: down,
            rate: picture.rate,
            flags: if picture.has_alpha {
                protocol::ALPHA
            } else {
                0
            },
            // What the codec does when it isn't told.
            colors: if down >= 720 { 709 } else { 601 },
        };
        let time = (self.started.elapsed().as_nanos() / 100) as i64;
        let mut frame = protocol::picture_start(&about, time);
        let Some(preview) = codec.pack(bytes, picture.has_alpha, &mut frame) else {
            return false;
        };
        if frame.len() > protocol::LONGEST {
            return false;
        }
        protocol::set_length(&mut frame);
        let frame = Arc::new(frame);
        let mut small = None;
        for peer in &*lock(&self.shared.peers) {
            if !peer.wishes.pictures.load(Ordering::Acquire) {
                continue;
            }
            let frame = if peer.wishes.preview.load(Ordering::Acquire) {
                small.get_or_insert_with(|| Arc::new(protocol::only_preview(&frame, preview)))
            } else {
                &frame
            };
            // One that is too slow misses this picture.
            peer.frames.try_send(frame.clone()).ok();
        }
        true
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
        lock(&self.shared.peers).clear();
    }
}

/// Opens the first free port, for old and new addresses alike.
fn listen() -> io::Result<TcpListener> {
    let mut trouble = None;
    for port in PORTS {
        let both = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP)).and_then(|s| {
            s.set_only_v6(false)?;
            s.bind(&SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)).into())?;
            s.listen(8)?;
            Ok(s.into())
        });
        let opened = match both {
            // The computer may have no new addresses.
            Err(e) if e.kind() != io::ErrorKind::AddrInUse => {
                TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
            }
            opened => opened,
        };
        match opened {
            Ok(listener) => return Ok(listener),
            Err(error) => trouble = Some(error),
        }
    }
    Err(trouble.unwrap_or_else(|| io::ErrorKind::AddrInUse.into()))
}

/// Takes connections until the sender is gone.
fn let_in(listener: &TcpListener, shared: &Shared) {
    while !shared.stopped.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _)) => match welcome(stream) {
                Ok(peer) => {
                    let mut peers = lock(&shared.peers);
                    // The sender clears the list after it says so.
                    if !shared.stopped.load(Ordering::Acquire) {
                        peers.push(peer);
                    }
                }
                Err(error) => eprintln!("an OMT receiver could not connect: {error}"),
            },
            // Nobody is there, or one left again right away.
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Starts to talk with a receiver.
fn welcome(stream: TcpStream) -> io::Result<Peer> {
    stream.set_nonblocking(false)?;
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let wishes = Arc::<Wishes>::default();
    let (frames, to_send) = sync_channel::<Arc<Vec<u8>>>(WAITING);
    let mut writer = stream.try_clone()?;
    let of_writer = wishes.clone();
    std::thread::Builder::new()
        .name("omt-send".into())
        .spawn(move || {
            let version = env!("CARGO_PKG_VERSION");
            let about = format!(
                r#"<OMTInfo ProductName="Lucerna Presenter" Manufacturer="Lucerna Presenter" Version="{version}" />"#
            );
            let hello = [protocol::note(&about), protocol::note(protocol::NOT_LIVE)].concat();
            let mut went = writer.write_all(&hello);
            while went.is_ok() {
                let Ok(frame) = to_send.recv() else { break };
                went = writer.write_all(&frame);
            }
            of_writer.gone.store(true, Ordering::Release);
            writer.shutdown(Shutdown::Both).ok();
        })?;
    let mut reader = stream.try_clone()?;
    let of_reader = wishes.clone();
    std::thread::Builder::new()
        .name("omt-listen".into())
        .spawn(move || {
            while let Ok(message) = protocol::read(&mut reader) {
                if let Message::Note(note) = message {
                    of_reader.hear(&note);
                }
            }
            of_reader.gone.store(true, Ordering::Release);
        })?;
    Ok(Peer {
        wishes,
        stream,
        frames,
    })
}

impl Wishes {
    fn hear(&self, note: &str) {
        match note {
            protocol::WANT_PICTURES => self.pictures.store(true, Ordering::Release),
            protocol::PREVIEW_ON => self.preview.store(true, Ordering::Release),
            protocol::PREVIEW_OFF => self.preview.store(false, Ordering::Release),
            _ => {
                let quality = note
                    .strip_prefix(r#"<OMTSettings Quality=""#)
                    .and_then(|rest| rest.split('"').next());
                let quality = match quality {
                    Some("Low") => Quality::Low as u32,
                    Some("Medium") => Quality::Medium as u32,
                    Some("High") => Quality::High as u32,
                    Some(_) => 0,
                    None => return,
                };
                self.quality.store(quality, Ordering::Release);
            }
        }
    }
}
