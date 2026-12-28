//! What goes over the wire.

use std::io::{self, Read};

/// What a frame starts with.
const HEADER: usize = 16;
/// What follows that in a frame with a picture.
const PICTURE_HEADER: usize = 32;
/// Nothing is longer than this: OMT's library takes no more, and a wrong
/// number must not fill the memory.
pub const LONGEST: usize = 10 * 1024 * 1024;

const NOTE: u8 = 1;
const PICTURE: u8 = 2;

/// OMT's codec.
const VMX: [u8; 4] = *b"VMX1";

/// Something is in every second row first, then in the others.
pub const FIELDS: u32 = 1;
/// The picture has an alpha channel.
pub const ALPHA: u32 = 2;
/// Only the small preview was sent.
pub const PREVIEW: u32 = 8;

// The library compares these letter by letter, so also the one with the
// wrong `==` stays as it is.
pub const WANT_PICTURES: &str = r#"<OMTSubscribe Video="true" />"#;
pub const WANT_NOTES: &str = r#"<OMTSubscribe Metadata="true" />"#;
pub const PREVIEW_ON: &str = r#"<OMTSettings Preview="true" />"#;
pub const PREVIEW_OFF: &str = r#"<OMTSettings Preview="false" />"#;
pub const NOT_LIVE: &str = r#"<OMTTally Preview="false" Program=="false" />"#;

/// What is known about a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct About {
    pub width: u32,
    pub height: u32,
    /// Pictures in a number of seconds.
    pub rate: (u32, u32),
    pub flags: u32,
    /// 601, 709 or 0.
    pub colors: u32,
}

/// Something that came in.
#[derive(Debug, PartialEq)]
pub enum Message {
    /// A command or information, as XML.
    Note(String),
    /// A packed picture.
    Picture(About, Vec<u8>),
    /// Something this doesn't use, such as sound.
    Other,
}

/// A note, ready to send.
pub fn note(text: &str) -> Vec<u8> {
    let mut frame = Vec::with_capacity(HEADER + text.len());
    header(&mut frame, NOTE, 0, text.len());
    frame.extend_from_slice(text.as_bytes());
    frame
}

fn header(frame: &mut Vec<u8>, kind: u8, time: i64, length: usize) {
    frame.extend_from_slice(&[1, kind]);
    frame.extend_from_slice(&time.to_le_bytes());
    // Nothing is added to pictures.
    frame.extend_from_slice(&0u16.to_le_bytes());
    frame.extend_from_slice(&(length as u32).to_le_bytes());
}

/// The start of a frame with a picture, with room for its length. The
/// packed picture goes behind it. `time` is in ten millionths of a second.
pub fn picture_start(about: &About, time: i64) -> Vec<u8> {
    let mut frame = Vec::new();
    header(&mut frame, PICTURE, time, 0);
    frame.extend_from_slice(&VMX);
    for number in [about.width, about.height, about.rate.0, about.rate.1] {
        frame.extend_from_slice(&number.to_le_bytes());
    }
    let shape = about.width as f32 / about.height as f32;
    frame.extend_from_slice(&shape.to_le_bytes());
    frame.extend_from_slice(&about.flags.to_le_bytes());
    frame.extend_from_slice(&about.colors.to_le_bytes());
    frame
}

/// Writes how long a frame is into its start.
pub fn set_length(frame: &mut [u8]) {
    let length = (frame.len() - HEADER) as u32;
    frame[12..16].copy_from_slice(&length.to_le_bytes());
}

/// The part of a frame with a picture that shows the small preview.
pub fn only_preview(frame: &[u8], preview: usize) -> Vec<u8> {
    let start = HEADER + PICTURE_HEADER;
    let mut frame = frame[..(start + preview).min(frame.len())].to_vec();
    let flags = number(&frame, HEADER + 24) | PREVIEW;
    frame[HEADER + 24..HEADER + 28].copy_from_slice(&flags.to_le_bytes());
    set_length(&mut frame);
    frame
}

fn number(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Waits for the next frame.
pub fn read(from: &mut impl Read) -> io::Result<Message> {
    let mut start = [0; HEADER];
    from.read_exact(&mut start)?;
    let added = usize::from(u16::from_le_bytes([start[10], start[11]]));
    let length = number(&start, 12) as usize;
    if start[0] != 1 || length > LONGEST {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not OMT"));
    }
    let mut body = Vec::new();
    // Grows as it comes in, whatever length was promised.
    from.take(length as u64).read_to_end(&mut body)?;
    if body.len() < length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(match start[1] {
        NOTE => {
            let text = String::from_utf8_lossy(&body);
            Message::Note(text.trim_end_matches('\0').to_owned())
        }
        PICTURE if length >= PICTURE_HEADER + added && body.starts_with(&VMX) => {
            let about = About {
                width: number(&body, 4),
                height: number(&body, 8),
                rate: (number(&body, 12), number(&body, 16)),
                flags: number(&body, 24),
                colors: number(&body, 28),
            };
            body.truncate(length - added);
            body.drain(..PICTURE_HEADER);
            Message::Picture(about, body)
        }
        _ => Message::Other,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABOUT: About = About {
        width: 1920,
        height: 1080,
        rate: (30_000, 1001),
        flags: ALPHA,
        colors: 709,
    };

    #[test]
    fn frames_are_as_described() {
        let mut frame = picture_start(&ABOUT, 10_000_000);
        frame.extend_from_slice(&[1, 2, 3, 4]);
        set_length(&mut frame);
        assert_eq!(frame[..2], [1, 2]);
        assert_eq!(frame[2..10], 10_000_000i64.to_le_bytes());
        assert_eq!(frame[10..16], [0, 0, 36, 0, 0, 0]);
        assert_eq!(&frame[16..20], b"VMX1");
        assert_eq!(frame[36..40], (16.0f32 / 9.0).to_le_bytes());
        assert_eq!(
            read(&mut &frame[..]).unwrap(),
            Message::Picture(ABOUT, vec![1, 2, 3, 4])
        );
        let small = only_preview(&frame, 2);
        let flags = ALPHA | PREVIEW;
        assert_eq!(
            read(&mut &small[..]).unwrap(),
            Message::Picture(About { flags, ..ABOUT }, vec![1, 2])
        );
    }

    #[test]
    fn notes_have_nothing_behind_them() {
        // The library compares whole texts, and doesn't expect a zero.
        let frame = note(WANT_PICTURES);
        assert_eq!(frame.len(), 16 + WANT_PICTURES.len());
        assert_eq!(
            read(&mut &frame[..]).unwrap(),
            Message::Note(WANT_PICTURES.into())
        );
        // Its description says there is one, so others may send it.
        let frame = note("<a />\0");
        assert_eq!(
            read(&mut &frame[..]).unwrap(),
            Message::Note("<a />".into())
        );
    }

    #[test]
    fn nonsense_is_refused() {
        assert!(read(&mut &b"GET / HTTP/1.1\r\n\r\n"[..]).is_err());
        let mut long = note("");
        long[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(read(&mut &long[..]).is_err());
        let mut short = note("abc");
        short.pop();
        assert!(read(&mut &short[..]).is_err());
        // A picture without room for its description.
        let mut odd = note("abc");
        odd[1] = PICTURE;
        assert_eq!(read(&mut &odd[..]).unwrap(), Message::Other);
    }
}
