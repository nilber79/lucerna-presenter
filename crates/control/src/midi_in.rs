//! MIDI in: listens to the connected devices and says what they send.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use midir::{Ignore, MidiInput, MidiInputConnection};

use crate::MidiKind;

/// How often to look for devices that were plugged in or pulled out.
const LOOK: Duration = Duration::from_secs(2);
/// A controller counts as pressed from here on.
const PRESSED: u8 = 64;

/// A key, button or program on a MIDI device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiPress {
    /// [`MidiKind::NoteOn`], [`MidiKind::Control`] or [`MidiKind::Program`].
    pub kind: MidiKind,
    /// 1 to 16.
    pub channel: u8,
    /// Which key, controller or program, 0 to 127.
    pub number: u8,
    /// How hard, or how far. For a program, the program.
    pub value: u8,
}

/// What happened on the MIDI side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiEvent {
    /// Something was pressed.
    Press(MidiPress),
    /// The devices are not what they were.
    Devices,
}

/// A device MIDI can come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiDevice {
    /// What the system calls it.
    pub name: String,
    /// Why it can't be listened to.
    pub problem: Option<String>,
}

/// Which devices to listen to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Wanted {
    on: bool,
    skip: Vec<String>,
}

/// Listens to MIDI devices on a thread of its own, until it is dropped.
pub struct MidiListener {
    wanted: mpsc::Sender<Wanted>,
    devices: Arc<Mutex<Vec<MidiDevice>>>,
}

impl MidiListener {
    /// Starts looking for devices. None is opened before [`Self::listen`]:
    /// on some systems a device serves one program at a time.
    pub fn start(tell: impl Fn(MidiEvent) + Send + Sync + 'static) -> Self {
        let (wanted, asked) = mpsc::channel();
        let devices = Arc::new(Mutex::new(Vec::new()));
        let found = devices.clone();
        std::thread::spawn(move || run(&asked, &found, &(Arc::new(tell) as Tell)));
        MidiListener { wanted, devices }
    }

    /// Listens to every device but the ones in `skip`, or with `on` false
    /// to none.
    pub fn listen(&self, on: bool, skip: Vec<String>) {
        let _ = self.wanted.send(Wanted { on, skip });
    }

    /// The devices that are connected.
    pub fn devices(&self) -> Vec<MidiDevice> {
        self.devices.lock().map(|d| d.clone()).unwrap_or_default()
    }
}

type Tell = Arc<dyn Fn(MidiEvent) + Send + Sync>;

fn run(asked: &mpsc::Receiver<Wanted>, devices: &Mutex<Vec<MidiDevice>>, tell: &Tell) {
    let mut wanted = Wanted::default();
    let mut open: HashMap<String, MidiInputConnection<Presses>> = HashMap::new();
    let Ok(looker) = MidiInput::new("Lucerna Presenter") else {
        return;
    };
    loop {
        let ports: Vec<_> = looker
            .ports()
            .into_iter()
            .filter_map(|port| Some((looker.port_name(&port).ok()?, port)))
            .filter(|(name, _)| {
                // Linux's own loop, and what Lucerna sends itself.
                !name.starts_with("Midi Through") && !name.starts_with("Lucerna Presenter")
            })
            .collect();
        open.retain(|id, _| {
            wanted.on
                && ports
                    .iter()
                    .any(|(name, port)| port.id() == *id && !wanted.skip.contains(name))
        });
        let mut now = Vec::new();
        for (name, port) in &ports {
            let mut problem = None;
            if wanted.on && !wanted.skip.contains(name) && !open.contains_key(&port.id()) {
                match connect(port, tell.clone()) {
                    Some(connection) => {
                        open.insert(port.id(), connection);
                    }
                    None => {
                        problem =
                            Some("Can't be opened. Another program may be using it".to_string())
                    }
                }
            }
            now.push(MidiDevice {
                name: name.clone(),
                problem,
            });
        }
        let changed = devices.lock().is_ok_and(|mut d| {
            let changed = *d != now;
            *d = now;
            changed
        });
        if changed {
            tell(MidiEvent::Devices);
        }
        match asked.recv_timeout(LOOK) {
            Ok(next) => wanted = asked.try_iter().last().unwrap_or(next),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn connect(port: &midir::MidiInputPort, tell: Tell) -> Option<MidiInputConnection<Presses>> {
    let mut midi = MidiInput::new("Lucerna Presenter").ok()?;
    midi.ignore(Ignore::All);
    midi.connect(
        port,
        "Lucerna Presenter",
        move |_, bytes, presses: &mut Presses| {
            if let Some(press) = presses.read(bytes) {
                tell(MidiEvent::Press(press));
            }
        },
        Presses::default(),
    )
    .ok()
}

/// Tells presses from the rest of what a device sends.
#[derive(Default)]
struct Presses {
    /// The controllers that are held down, by channel and number.
    held: HashMap<(u8, u8), bool>,
}

impl Presses {
    /// The press in a message. Letting go is none, and a controller that is
    /// moved counts once on its way up.
    fn read(&mut self, bytes: &[u8]) -> Option<MidiPress> {
        let (status, number) = (*bytes.first()?, *bytes.get(1)?);
        let channel = (status & 0x0F) + 1;
        let press = |kind, value| {
            Some(MidiPress {
                kind,
                channel,
                number,
                value,
            })
        };
        match status & 0xF0 {
            0x90 => press(MidiKind::NoteOn, *bytes.get(2).filter(|v| **v > 0)?),
            0xB0 => {
                let value = *bytes.get(2)?;
                let held = self.held.insert((channel, number), value >= PRESSED);
                (value >= PRESSED && held != Some(true))
                    .then(|| press(MidiKind::Control, value))
                    .flatten()
            }
            0xC0 => press(MidiKind::Program, number),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_counts_once() {
        let mut presses = Presses::default();
        let mut read = |bytes: &[u8]| {
            presses
                .read(bytes)
                .map(|p| (p.kind, p.channel, p.number, p.value))
        };
        assert_eq!(read(&[0x90, 60, 100]), Some((MidiKind::NoteOn, 1, 60, 100)));
        assert_eq!(read(&[0x90, 60, 0]), None);
        assert_eq!(read(&[0x80, 60, 64]), None);
        assert_eq!(read(&[0xB2, 7, 20]), None);
        assert_eq!(read(&[0xB2, 7, 70]), Some((MidiKind::Control, 3, 7, 70)));
        assert_eq!(read(&[0xB2, 7, 127]), None);
        assert_eq!(read(&[0xB2, 7, 0]), None);
        assert_eq!(read(&[0xB2, 7, 127]), Some((MidiKind::Control, 3, 7, 127)));
        assert_eq!(read(&[0xC0, 5]), Some((MidiKind::Program, 1, 5, 5)));
        assert_eq!(read(&[0xF8]), None);
    }

    /// Goes through the system's own MIDI, with a pretend controller and a
    /// pretend device. Windows has no pretend devices of its own, and a
    /// computer without MIDI has nothing to try.
    #[cfg(unix)]
    #[test]
    fn midi_goes_in_and_out_through_the_system() {
        use midir::{
            MidiOutput,
            os::unix::{VirtualInput, VirtualOutput},
        };
        const WAIT: Duration = Duration::from_secs(10);

        let Ok(from) = MidiOutput::new("Pretend controller") else {
            eprintln!("No MIDI on this computer, so nothing was tried");
            return;
        };
        let Ok(mut from) = from.create_virtual("Pretend controller") else {
            eprintln!("No pretend MIDI devices here, so nothing was tried");
            return;
        };
        let (tell, told) = mpsc::channel();
        let listener = MidiListener::start(move |event| {
            let _ = tell.send(event);
        });
        listener.listen(true, Vec::new());
        // Pressed until it is heard: the listener opens the device in its
        // own time.
        let start = std::time::Instant::now();
        let heard = loop {
            from.send(&[0x92, 60, 100]).unwrap();
            match told.recv_timeout(Duration::from_millis(200)) {
                Ok(MidiEvent::Press(press)) => break Some(press),
                _ if start.elapsed() > WAIT => break None,
                _ => {}
            }
        };
        let press = MidiPress {
            kind: MidiKind::NoteOn,
            channel: 3,
            number: 60,
            value: 100,
        };
        assert_eq!(heard, Some(press), "devices: {:?}", listener.devices());

        let (got, gets) = mpsc::channel();
        let _device = MidiInput::new("Pretend device")
            .unwrap()
            .create_virtual(
                "Pretend device",
                move |_, bytes, _| {
                    let _ = got.send(bytes.to_vec());
                },
                (),
            )
            .unwrap();
        let start = std::time::Instant::now();
        let name = loop {
            let found = crate::midi::outputs()
                .into_iter()
                .find(|name| name.contains("Pretend device"));
            match found {
                Some(name) => break name,
                None if start.elapsed() > WAIT => panic!("the pretend device isn't listed"),
                None => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        crate::midi::send(&name, MidiKind::Control, 2, 7, 90).unwrap();
        assert_eq!(gets.recv_timeout(WAIT), Ok(vec![0xB1, 7, 90]));
    }
}
