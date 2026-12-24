//! MIDI out.

use std::time::Duration;

use midir::{MidiOutput, MidiOutputPort};

/// What a MIDI message says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MidiKind {
    /// A key pressed and let go of.
    #[default]
    Note,
    /// A key pressed.
    NoteOn,
    /// A key let go of.
    NoteOff,
    /// A controller moved.
    Control,
    /// A program chosen. It has no value.
    Program,
}

/// How long [`MidiKind::Note`] holds the key.
const HOLD: Duration = Duration::from_millis(100);

fn open() -> Result<MidiOutput, String> {
    MidiOutput::new("Lucerna Presenter").map_err(|_| "This computer has no MIDI".to_string())
}

/// The devices MIDI can go to, by name.
pub fn outputs() -> Vec<String> {
    let Ok(midi) = open() else { return Vec::new() };
    let ports = midi.ports();
    ports
        .iter()
        .filter_map(|p| midi.port_name(p).ok())
        .collect()
}

/// The bytes of a message, and of the one that follows it.
fn bytes(kind: MidiKind, channel: u8, number: u8, value: u8) -> (Vec<u8>, Option<Vec<u8>>) {
    let channel = channel.clamp(1, 16) - 1;
    let (number, value) = (number.min(127), value.min(127));
    let on = vec![0x90 | channel, number, value];
    let off = vec![0x80 | channel, number, 0];
    match kind {
        MidiKind::Note => (on, Some(off)),
        MidiKind::NoteOn => (on, None),
        MidiKind::NoteOff => (off, None),
        MidiKind::Control => (vec![0xB0 | channel, number, value], None),
        MidiKind::Program => (vec![0xC0 | channel, number], None),
    }
}

pub(crate) fn send(
    device: &str,
    kind: MidiKind,
    channel: u8,
    number: u8,
    value: u8,
) -> Result<(), String> {
    if device.is_empty() {
        return Err("Choose a MIDI device".into());
    }
    let midi = open()?;
    let port: Option<MidiOutputPort> = midi
        .ports()
        .into_iter()
        .find(|p| midi.port_name(p).is_ok_and(|name| name == device));
    let port = port.ok_or_else(|| format!("{device} isn't connected"))?;
    let mut to = midi
        .connect(&port, "Lucerna Presenter")
        .map_err(|_| format!("{device} can't be opened. Another program may be using it"))?;
    let (first, then) = bytes(kind, channel, number, value);
    to.send(&first).map_err(|e| e.to_string())?;
    if let Some(then) = then {
        std::thread::sleep(HOLD);
        to.send(&then).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_midi() {
        assert_eq!(
            bytes(MidiKind::Note, 1, 60, 100),
            (vec![0x90, 60, 100], Some(vec![0x80, 60, 0]))
        );
        assert_eq!(bytes(MidiKind::Control, 16, 7, 200).0, vec![0xBF, 7, 127]);
        assert_eq!(bytes(MidiKind::Program, 3, 5, 9).0, vec![0xC2, 5]);
    }
}
