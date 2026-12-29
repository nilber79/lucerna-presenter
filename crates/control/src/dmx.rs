//! Lights over the network: DMX as Art-Net or sACN (E1.31).

use std::{
    collections::BTreeMap,
    net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs as _, UdpSocket},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

/// The channels of a universe.
pub const CHANNELS: usize = 512;

/// How often values are sent while they change.
const STEP: Duration = Duration::from_millis(25);
/// How often they are repeated otherwise. sACN gives a sender up after 2.5
/// seconds of silence.
const REPEAT: Duration = Duration::from_millis(800);
/// How many times the last packets say that this was all.
const GOODBYES: usize = 3;

/// The language spoken.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DmxKind {
    /// Streaming ACN, or E1.31. Universes from 1 to 63999.
    #[default]
    Sacn,
    /// Art-Net. Universes from 0 to 32767.
    ArtNet,
}

/// Where the values go.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DmxTo {
    /// The language.
    pub kind: DmxKind,
    /// The address of the node or program. Empty for everyone who listens.
    pub address: String,
}

/// The values of each universe's channels.
pub type Universes = BTreeMap<u16, [u8; CHANNELS]>;

enum Order {
    /// Fade to these values, and leave out the universes that aren't there.
    Go(Universes, Duration),
    To(DmxTo),
    /// Stop sending, so another desk can take over.
    Release,
}

/// Sends DMX on a thread of its own, until it is dropped.
pub struct DmxSender {
    orders: mpsc::Sender<Order>,
    problem: Arc<Mutex<Option<String>>>,
}

impl DmxSender {
    /// Starts it. Nothing is sent before [`Self::go`].
    pub fn start(to: DmxTo) -> Self {
        let (orders, asked) = mpsc::channel();
        let problem = Arc::new(Mutex::new(None));
        let told = problem.clone();
        std::thread::spawn(move || {
            let tell = |now: Option<String>| {
                if let Ok(mut problem) = told.lock() {
                    *problem = now;
                }
            };
            Line::new(to).run(&asked, &tell);
        });
        Self { orders, problem }
    }

    /// Fades to these values.
    pub fn go(&self, values: Universes, fade: Duration) {
        let _ = self.orders.send(Order::Go(values, fade));
    }

    /// Sends to another place from now on.
    pub fn send_to(&self, to: DmxTo) {
        let _ = self.orders.send(Order::To(to));
    }

    /// Stops sending, so another desk can take over.
    pub fn release(&self) {
        let _ = self.orders.send(Order::Release);
    }

    /// Why nothing gets out, if so.
    pub fn problem(&self) -> Option<String> {
        self.problem.lock().ok().and_then(|p| p.clone())
    }
}

/// A universe on its way to new values.
struct Universe {
    from: [u8; CHANNELS],
    to: [u8; CHANNELS],
    now: [u8; CHANNELS],
    sequence: u8,
}

struct Line {
    to: DmxTo,
    socket: Option<UdpSocket>,
    /// Tells this sender from others.
    id: [u8; 16],
    universes: BTreeMap<u16, Universe>,
    began: Instant,
    fade: Duration,
    sent: Instant,
}

impl Line {
    fn new(to: DmxTo) -> Self {
        let mut id = [0; 16];
        // Zeros would only matter with two Lucernas on one network.
        let _ = getrandom::fill(&mut id);
        Self {
            to,
            socket: None,
            id,
            universes: BTreeMap::new(),
            began: Instant::now(),
            fade: Duration::ZERO,
            sent: Instant::now(),
        }
    }

    fn run(mut self, asked: &mpsc::Receiver<Order>, tell: &impl Fn(Option<String>)) {
        loop {
            let moving = !self.universes.is_empty() && self.began.elapsed() < self.fade + STEP;
            let wait = if self.universes.is_empty() {
                Duration::from_secs(3600)
            } else if moving {
                STEP
            } else {
                REPEAT.saturating_sub(self.sent.elapsed())
            };
            match asked.recv_timeout(wait) {
                Ok(Order::Go(values, fade)) => self.go(values, fade),
                Ok(Order::To(to)) if to != self.to => {
                    self.goodbye();
                    self.to = to;
                    self.socket = None;
                    tell(None);
                }
                Ok(Order::To(_)) => continue,
                Ok(Order::Release) => {
                    self.goodbye();
                    self.universes.clear();
                    tell(None);
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return self.goodbye(),
            }
            self.fade_on();
            tell(self.send(false).err());
        }
    }

    fn go(&mut self, values: Universes, fade: Duration) {
        self.fade_on();
        for (number, to) in values {
            let universe = self.universes.entry(number).or_insert(Universe {
                from: [0; CHANNELS],
                to,
                now: [0; CHANNELS],
                sequence: 0,
            });
            universe.from = universe.now;
            universe.to = to;
        }
        (self.began, self.fade) = (Instant::now(), fade);
    }

    /// Moves every channel to where it is by now.
    fn fade_on(&mut self) {
        let part = if self.fade.is_zero() {
            1.0
        } else {
            (self.began.elapsed().as_secs_f32() / self.fade.as_secs_f32()).min(1.0)
        };
        for universe in self.universes.values_mut() {
            for i in 0..CHANNELS {
                let (from, to) = (f32::from(universe.from[i]), f32::from(universe.to[i]));
                universe.now[i] = (from + (to - from) * part).round() as u8;
            }
        }
    }

    fn goodbye(&mut self) {
        // Art-Net has no word for it.
        if self.to.kind == DmxKind::Sacn {
            for _ in 0..GOODBYES {
                let _ = self.send(true);
            }
        }
    }

    fn send(&mut self, last: bool) -> Result<(), String> {
        self.sent = Instant::now();
        if self.universes.is_empty() {
            return Ok(());
        }
        if self.socket.is_none() {
            let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
            socket.set_broadcast(true).map_err(|e| e.to_string())?;
            // Programs on this computer hear it too.
            let _ = socket.set_multicast_loop_v4(true);
            self.socket = Some(socket);
        }
        let Some(socket) = &self.socket else {
            return Ok(());
        };
        for (number, universe) in &mut self.universes {
            // 0 would say that nobody counts.
            universe.sequence = universe.sequence.checked_add(1).unwrap_or(1);
            let (packet, port, everyone) = match self.to.kind {
                DmxKind::Sacn => (
                    sacn(*number, universe.sequence, &self.id, &universe.now, last),
                    5568,
                    Ipv4Addr::new(239, 255, (number >> 8) as u8, *number as u8),
                ),
                DmxKind::ArtNet => (
                    art_net(*number, universe.sequence, &universe.now),
                    6454,
                    Ipv4Addr::BROADCAST,
                ),
            };
            let to = place(&self.to.address, port, everyone)?;
            let sent = socket.send_to(&packet, to);
            sent.map_err(|e| format!("Can't send to {to}: {e}"))?;
        }
        Ok(())
    }
}

/// Where `address` is; `everyone` if it is empty.
fn place(address: &str, port: u16, everyone: Ipv4Addr) -> Result<SocketAddr, String> {
    let address = address.trim();
    if address.is_empty() {
        return Ok((everyone, port).into());
    }
    if let Ok(ip) = address.parse::<IpAddr>() {
        return Ok((ip, port).into());
    }
    let found = if address.contains(':') {
        address.to_socket_addrs()
    } else {
        (address, port).to_socket_addrs()
    };
    let mut found = found.map_err(|_| format!("{address} can't be found"))?;
    let v4 = found.find(SocketAddr::is_ipv4);
    v4.ok_or_else(|| format!("{address} can't be found"))
}

/// An ArtDmx packet.
fn art_net(universe: u16, sequence: u8, values: &[u8; CHANNELS]) -> Vec<u8> {
    let mut packet = b"Art-Net\0".to_vec();
    packet.extend(0x5000u16.to_le_bytes());
    packet.extend(14u16.to_be_bytes());
    packet.extend([sequence, 0]);
    packet.extend((universe & 0x7FFF).to_le_bytes());
    packet.extend((CHANNELS as u16).to_be_bytes());
    packet.extend(values);
    packet
}

/// An E1.31 data packet; the last ones say that the stream ends.
fn sacn(
    universe: u16,
    sequence: u8,
    id: &[u8; 16],
    values: &[u8; CHANNELS],
    last: bool,
) -> Vec<u8> {
    const WHOLE: u16 = 638;
    // Each layer says how long it is from there on.
    let length = |from: u16| (0x7000 | (WHOLE - from)).to_be_bytes();
    let mut packet = Vec::with_capacity(WHOLE.into());
    packet.extend([0x00, 0x10, 0x00, 0x00]);
    packet.extend(b"ASC-E1.17\0\0\0");
    packet.extend(length(16));
    packet.extend(4u32.to_be_bytes());
    packet.extend(id);
    // What is framed.
    packet.extend(length(38));
    packet.extend(2u32.to_be_bytes());
    let mut name = [0; 64];
    name[..17].copy_from_slice(b"Lucerna Presenter");
    packet.extend(name);
    // The usual priority, and no synchronizing.
    packet.extend([100, 0, 0, sequence, if last { 0x40 } else { 0 }]);
    packet.extend(universe.to_be_bytes());
    // The values, after a zero that says they are for dimmers.
    packet.extend(length(115));
    packet.extend([0x02, 0xA1, 0x00, 0x00, 0x00, 0x01]);
    packet.extend((CHANNELS as u16 + 1).to_be_bytes());
    packet.push(0);
    packet.extend(values);
    packet
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(some: &[(usize, u8)]) -> [u8; CHANNELS] {
        let mut all = [0; CHANNELS];
        for (channel, value) in some {
            all[channel - 1] = *value;
        }
        all
    }

    #[test]
    fn packets_are_as_the_standards_say() {
        let own = values(&[(1, 255), (512, 7)]);
        let packet = art_net(0x0123, 9, &own);
        assert_eq!(packet.len(), 530);
        assert_eq!(&packet[..8], b"Art-Net\0");
        assert_eq!(packet[8..18], [0x00, 0x50, 0, 14, 9, 0, 0x23, 0x01, 2, 0]);
        assert_eq!((packet[18], packet[529]), (255, 7));

        let packet = sacn(258, 3, &[0xAB; 16], &own, false);
        assert_eq!(packet.len(), 638);
        assert_eq!(packet[16..22], [0x72, 0x6E, 0, 0, 0, 4]);
        assert_eq!(packet[38..44], [0x72, 0x58, 0, 0, 0, 2]);
        assert_eq!(packet[108..115], [100, 0, 0, 3, 0, 1, 2]);
        assert_eq!(packet[115..126], [0x72, 0x0B, 2, 0xA1, 0, 0, 0, 1, 2, 1, 0]);
        assert_eq!((packet[126], packet[637]), (255, 7));
        assert_eq!(sacn(258, 3, &[0; 16], &own, true)[112], 0x40);
    }

    #[test]
    fn fades_go_out_and_end_where_they_should() {
        let node = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        node.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let address = node.local_addr().unwrap().to_string();
        let sender = DmxSender::start(DmxTo {
            kind: DmxKind::Sacn,
            address,
        });
        let mut packet = [0; 700];
        let mut next = || {
            let (length, _) = node.recv_from(&mut packet).expect("a packet");
            assert_eq!(length, 638);
            (packet[111], packet[112], packet[126], packet[127])
        };
        // Long enough for several steps on a computer with a lot to do.
        let fade = Duration::from_millis(1500);
        sender.go([(1, values(&[(1, 200), (2, 100)]))].into(), fade);
        let mut steps = vec![next()];
        while steps.last().unwrap().2 != 200 {
            steps.push(next());
        }
        assert!(steps.len() > 5, "{steps:?}");
        assert!(steps[0].2 < 60, "{steps:?}");
        assert!(steps.windows(2).all(|s| s[0].2 <= s[1].2));
        assert!(steps.windows(2).all(|s| s[0].0 + 1 == s[1].0));
        assert_eq!(steps.last().unwrap().3, 100);
        // At once, from there.
        sender.go([(1, values(&[(2, 50)]))].into(), Duration::ZERO);
        while next().2 != 0 {}
        // It is repeated.
        let (_, _, one, two) = next();
        assert_eq!((one, two), (0, 50));
        sender.release();
        while next().1 != 0x40 {}
        assert_eq!(sender.problem(), None);
    }

    #[test]
    fn addresses_are_found() {
        let all = Ipv4Addr::BROADCAST;
        let at = |a: &str| place(a, 6454, all).map(|a| a.to_string());
        assert_eq!(at(" ").unwrap(), "255.255.255.255:6454");
        assert_eq!(at("10.0.0.5").unwrap(), "10.0.0.5:6454");
        assert_eq!(at("10.0.0.5:7000").unwrap(), "10.0.0.5:7000");
        assert!(at("no.such.name.invalid").is_err());
    }
}
