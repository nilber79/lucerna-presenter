//! What Lucerna sends to other equipment: [`Message`]s of the operator's
//! own, and the power and input of TVs and projectors ([`screen`]).
//!
//! Everything here waits for the network, so none of it belongs on the
//! thread that draws. Problems come back as words for the operator.

mod companion;
pub mod dmx;
mod midi;
mod midi_in;
mod obs;
pub mod screen;

use std::{
    io::Write as _,
    net::{TcpStream, ToSocketAddrs as _, UdpSocket},
    time::Duration,
};

use rosc::{OscMessage, OscPacket, OscType};

pub use companion::{Press, companion_variable};
pub use midi::{MidiKind, outputs as midi_outputs};
pub use midi_in::{MidiDevice, MidiEvent, MidiListener, MidiPress, MidiTimecode};
pub use obs::ObsRequest;

/// How long equipment gets to answer.
const PATIENCE: Duration = Duration::from_secs(4);

/// How a web request is made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Method {
    /// Asks for a page.
    Get,
    /// Sends something.
    #[default]
    Post,
    /// Puts something in place.
    Put,
}

/// One thing to send.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// A web request.
    Web {
        /// GET, POST or PUT.
        method: Method,
        /// The whole address. Without `http://` that is meant.
        address: String,
        /// A header, such as `Authorization: Bearer abc`. Empty for none.
        header: String,
        /// What is sent along. JSON is marked as that.
        body: String,
    },
    /// Custom variables and a button in Bitfocus Companion.
    Companion {
        /// The computer, with a port if it isn't Companion's usual one.
        to: String,
        /// The variables it sets first, by name, with their values.
        variables: Vec<(String, String)>,
        /// The button's page, row and column, such as `1/0/3`. Empty to
        /// only set variables.
        button: String,
        /// What happens to it.
        press: Press,
    },
    /// Something for OBS to do, through its WebSocket server.
    Obs {
        /// The computer, with a port if it isn't OBS's usual one.
        to: String,
        /// The password set in OBS. Empty if there is none.
        password: String,
        /// What it shall do.
        request: ObsRequest,
    },
    /// An OSC message over UDP.
    Osc {
        /// The computer and port, such as `192.168.1.20:8000`.
        to: String,
        /// The OSC address, such as `/cue/1/go`.
        path: String,
        /// The values, separated by spaces: see [`osc_values`].
        values: String,
    },
    /// Text over TCP or UDP.
    Text {
        /// The computer and port.
        to: String,
        /// Over UDP instead of TCP.
        udp: bool,
        /// The text, with `\r`, `\n`, `\t`, `\\` and bytes as `\x1B`.
        text: String,
    },
    /// A MIDI message.
    Midi {
        /// The device's name, as [`midi_outputs`] gives it.
        device: String,
        /// What it says.
        kind: MidiKind,
        /// The channel, 1 to 16.
        channel: u8,
        /// The note, controller or program, 0 to 127.
        number: u8,
        /// The velocity or value, 0 to 127.
        value: u8,
    },
}

/// Sends `message` and waits until it is out.
pub fn send(message: &Message) -> Result<(), String> {
    match message {
        Message::Web {
            method,
            address,
            header,
            body,
        } => web(*method, address, header, body).map(|_| ()),
        Message::Companion {
            to,
            variables,
            button,
            press,
        } => companion::send(to, variables, button, *press),
        Message::Obs {
            to,
            password,
            request,
        } => obs::send(to, password, request),
        Message::Osc { to, path, values } => osc(to, path, values),
        Message::Text { to, udp, text } => words(to, *udp, &bytes(text)?),
        Message::Midi {
            device,
            kind,
            channel,
            number,
            value,
        } => midi::send(device, *kind, *channel, *number, *value),
    }
}

/// Makes a web request and gives back what came.
fn web(method: Method, address: &str, header: &str, body: &str) -> Result<String, String> {
    let address = address.trim();
    if address.is_empty() {
        return Err("It has no address yet".into());
    }
    let address = if address.contains("://") {
        address.to_string()
    } else {
        format!("http://{address}")
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(PATIENCE))
        .build()
        .into();
    let header = match header.trim() {
        "" => None,
        header => Some(
            header
                .split_once(':')
                .map(|(name, value)| (name.trim(), value.trim()))
                .ok_or("The header needs a name, a colon and a value")?,
        ),
    };
    let answer = if method == Method::Get {
        let mut request = agent.get(&address);
        if let Some((name, value)) = header {
            request = request.header(name, value);
        }
        request.call()
    } else {
        let mut request = match method {
            Method::Put => agent.put(&address),
            _ => agent.post(&address),
        };
        let named = header.is_some_and(|(name, _)| name.eq_ignore_ascii_case("content-type"));
        if !named {
            let json = body.trim_start().starts_with(['{', '[']);
            request = request.header(
                "Content-Type",
                if json {
                    "application/json"
                } else {
                    "text/plain; charset=utf-8"
                },
            );
        }
        if let Some((name, value)) = header {
            request = request.header(name, value);
        }
        request.send(body)
    };
    match answer {
        Ok(mut answer) => Ok(answer.body_mut().read_to_string().unwrap_or_default()),
        Err(ureq::Error::StatusCode(code)) => Err(match code {
            401 | 403 => format!("It refused the request ({code}). Check the key or password"),
            404 => "There is nothing at that address (404)".into(),
            code => format!("It answered with error {code}"),
        }),
        Err(ureq::Error::BadUri(_)) => Err("That isn't an address".into()),
        Err(_) => Err("No answer".into()),
    }
}

/// The first address `to` stands for.
fn resolve(to: &str) -> Result<std::net::SocketAddr, String> {
    let to = to.trim();
    if to.is_empty() {
        return Err("It has no address yet".into());
    }
    if !to.contains(':') {
        return Err("The address needs a port, such as 192.168.1.20:8000".into());
    }
    let mut found: Vec<_> = to
        .to_socket_addrs()
        .map_err(|_| format!("{to} can't be found"))?
        .collect();
    // Equipment mostly listens on IPv4 only.
    found.sort_by_key(|a| a.is_ipv6());
    found
        .first()
        .copied()
        .ok_or_else(|| format!("{to} can't be found"))
}

fn connect(to: &str) -> Result<TcpStream, String> {
    let stream =
        TcpStream::connect_timeout(&resolve(to)?, PATIENCE).map_err(|_| "No answer".to_string())?;
    stream
        .set_read_timeout(Some(PATIENCE))
        .and_then(|()| stream.set_write_timeout(Some(PATIENCE)))
        .map_err(|e| e.to_string())?;
    Ok(stream)
}

fn words(to: &str, udp: bool, text: &[u8]) -> Result<(), String> {
    if udp {
        return datagram(to, text);
    }
    connect(to)?
        .write_all(text)
        .map_err(|_| "The connection broke off".into())
}

fn datagram(to: &str, what: &[u8]) -> Result<(), String> {
    let to = resolve(to)?;
    let from = if to.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" };
    let socket = UdpSocket::bind(from).map_err(|e| e.to_string())?;
    // Refused by the system unless asked for.
    let _ = socket.set_broadcast(true);
    socket.send_to(what, to).map_err(|e| e.to_string())?;
    Ok(())
}

fn osc(to: &str, path: &str, values: &str) -> Result<(), String> {
    let path = path.trim();
    if !path.starts_with('/') {
        return Err("The OSC address has to start with /".into());
    }
    let packet = OscPacket::Message(OscMessage {
        addr: path.into(),
        args: osc_values(values),
    });
    let packet = rosc::encoder::encode(&packet).map_err(|e| e.to_string())?;
    datagram(to, &packet)
}

/// Reads OSC values: whole numbers, numbers with a point, `true`, `false`,
/// and words. Words with spaces, or numbers meant as words, go in quotes.
pub fn osc_values(text: &str) -> Vec<OscType> {
    let mut values = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        if let Some(quoted) = rest.strip_prefix('"') {
            let (word, after) = quoted.split_once('"').unwrap_or((quoted, ""));
            values.push(OscType::String(word.into()));
            rest = after.trim_start();
            continue;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let word = &rest[..end];
        values.push(if let Ok(whole) = word.parse::<i32>() {
            OscType::Int(whole)
        } else if let (true, Ok(number)) = (
            word.contains(|c: char| c.is_ascii_digit()),
            word.parse::<f32>(),
        ) {
            OscType::Float(number)
        } else {
            match word {
                "true" => OscType::Bool(true),
                "false" => OscType::Bool(false),
                word => OscType::String(word.into()),
            }
        });
        rest = rest[end..].trim_start();
    }
    values
}

/// The bytes `text` stands for, its `\` codes read.
fn bytes(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            out.extend(letter.encode_utf8(&mut [0; 4]).bytes());
            continue;
        }
        match letters.next() {
            Some('r') => out.push(b'\r'),
            Some('n') => out.push(b'\n'),
            Some('t') => out.push(b'\t'),
            Some('0') => out.push(0),
            Some('\\') => out.push(b'\\'),
            Some('x') => {
                let code: String = letters.by_ref().take(2).collect();
                let whole = code.len() == 2 && code.chars().all(|c| c.is_ascii_hexdigit());
                let byte = whole.then(|| u8::from_str_radix(&code, 16).ok()).flatten();
                out.push(byte.ok_or("\\x needs two digits after it, such as \\x0D")?);
            }
            _ => return Err("A \\ needs r, n, t, 0, x or another \\ after it".into()),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc_values_keep_their_kind() {
        assert_eq!(
            osc_values(r#"1 -0.5 true go "two words" "7""#),
            vec![
                OscType::Int(1),
                OscType::Float(-0.5),
                OscType::Bool(true),
                OscType::String("go".into()),
                OscType::String("two words".into()),
                OscType::String("7".into()),
            ]
        );
        assert_eq!(osc_values("nan"), vec![OscType::String("nan".into())]);
        assert!(osc_values("  ").is_empty());
    }

    #[test]
    fn text_codes_become_bytes() {
        assert_eq!(
            bytes(r"PWR\x1B on\\\r\n").unwrap(),
            b"PWR\x1B on\\\r\n".to_vec()
        );
        assert!(bytes(r"\x1").is_err());
        assert!(bytes(r"\q").is_err());
    }

    #[test]
    fn a_missing_port_is_said() {
        let problem = words("192.168.1.20", true, b"x").unwrap_err();
        assert!(problem.contains("port"), "{problem}");
    }
}
