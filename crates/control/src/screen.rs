//! The power and input of TVs and projectors over the network.
//!
//! There is no way that works for every make. These cover much: LG's IP
//! control, Sony's Bravia REST API, Roku's external control, and PJLink,
//! which projectors of most makes speak.

use std::{
    io::{Read as _, Write as _},
    net::{TcpStream, UdpSocket},
    time::{Duration, Instant},
};

use aes::{
    Aes128, Block,
    cipher::{BlockDecrypt as _, BlockEncrypt as _, KeyInit as _},
};
use md5::{Digest as _, Md5};
use serde_json::{Value, json};

use crate::{Method, connect, web};

/// How a screen is controlled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// LG webOS TVs with "Network IP Control" on.
    Lg,
    /// Sony Bravia with a pre-shared key.
    Sony,
    /// TVs with Roku built in.
    Roku,
    /// Projectors and displays that speak PJLink.
    PjLink,
}

/// A TV or projector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// How it is controlled.
    pub kind: Kind,
    /// Its IP address or name.
    pub address: String,
    /// Its network card's address, to wake it. Empty if not known.
    pub mac: String,
    /// LG's keycode, Sony's pre-shared key or PJLink's password.
    pub code: String,
    /// The HDMI input it shall be on, from 1. 0 leaves the input alone.
    pub input: u8,
}

/// What a screen says about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// On, and on this HDMI input. 0 is anything else.
    On(u8),
    /// Off, and answering.
    Off,
    /// Starting or cooling down.
    Busy,
    /// Not answering: off all the way, or not on this network.
    Silent,
}

/// How long a screen gets to start.
const START: Duration = Duration::from_secs(90);

impl Screen {
    /// What it is doing. An error is something to set right, such as a wrong
    /// code.
    pub fn state(&self) -> Result<State, String> {
        match self.kind {
            Kind::Lg => match self.lg("CURRENT_APP") {
                Err(Problem::Silent) => Ok(State::Silent),
                Err(Problem::Said(problem)) => Err(problem),
                Ok(app) => lg_state(&app),
            },
            Kind::Sony => self.sony_state(),
            Kind::Roku => self.roku_state(),
            Kind::PjLink => self.pjlink_state(),
        }
    }

    /// Turns it on, waits until it is, and puts it on its input. Gives up
    /// early when `stop` says so.
    pub fn turn_on(&self, stop: &dyn Fn() -> bool) -> Result<(), String> {
        let from = Instant::now();
        let mut asked = false;
        loop {
            if stop() {
                return Ok(());
            }
            self.wake();
            let state = self.state()?;
            if matches!(state, State::On(_)) {
                break;
            }
            // One that answers can be told; one that is silent is waking.
            if state == State::Off && !asked {
                match self.kind {
                    Kind::Lg => {}
                    Kind::Sony => self.sony_power(true)?,
                    Kind::Roku => self.roku_key("PowerOn")?,
                    Kind::PjLink => self.pjlink_do("POWR", "1")?,
                }
                asked = true;
            }
            if from.elapsed() > START {
                return Err(if state == State::Silent {
                    "It didn't answer. Check its address, and that it may be woken over the network"
                        .into()
                } else {
                    "It didn't turn on".into()
                });
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        // Just started, most don't take an input yet.
        if self.input > 0 && self.state()? != State::On(self.input) {
            if from.elapsed() > Duration::from_secs(1) {
                std::thread::sleep(Duration::from_secs(3));
            }
            self.set_input(self.input)?;
        }
        Ok(())
    }

    /// Turns it off.
    pub fn turn_off(&self) -> Result<(), String> {
        match self.kind {
            Kind::Lg => match self.lg("POWER off") {
                Ok(answer) if answer.starts_with("ERR") => Err("It didn't turn off".into()),
                Ok(_) => Ok(()),
                // Off already, or gone before it answered.
                Err(Problem::Silent) => Ok(()),
                Err(Problem::Said(problem)) => Err(problem),
            },
            Kind::Sony => self.sony_power(false),
            Kind::Roku => self.roku_key("PowerOff"),
            Kind::PjLink => self.pjlink_do("POWR", "0"),
        }
    }

    /// Puts it on an HDMI input, from 1.
    pub fn set_input(&self, hdmi: u8) -> Result<(), String> {
        match self.kind {
            Kind::Lg => {
                let ok = |answer: Result<String, Problem>| match answer {
                    Ok(answer) => Ok(answer == "OK"),
                    Err(Problem::Silent) => Err("No answer".to_string()),
                    Err(Problem::Said(problem)) => Err(problem),
                };
                // Older models only know the second.
                if ok(self.lg(&format!("INPUT_SELECT hdmi{hdmi}")))?
                    || ok(self.lg(&format!("APP_LAUNCH com.webos.app.hdmi{hdmi}")))?
                {
                    Ok(())
                } else {
                    Err(format!("It didn't take HDMI {hdmi}"))
                }
            }
            Kind::Sony => self
                .sony(
                    "avContent",
                    "setPlayContent",
                    json!([{ "uri": format!("extInput:hdmi?port={hdmi}") }]),
                )
                .map(|_| ()),
            Kind::Roku => self.roku_key(&format!("InputHDMI{hdmi}")),
            // 3x are the digital inputs.
            Kind::PjLink => self.pjlink_do("INPT", &format!("3{hdmi}")),
        }
    }

    /// Sends the packet that wakes a network card, if its address is known.
    fn wake(&self) {
        let Some(packet) = wake_packet(&self.mac) else {
            return;
        };
        let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else {
            return;
        };
        let _ = socket.set_broadcast(true);
        let host = self.address.trim();
        let mut to = vec!["255.255.255.255".to_string(), host.to_string()];
        if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
            let [a, b, c, _] = ip.octets();
            // A computer on two networks sends the first only to one.
            to.push(format!("{a}.{b}.{c}.255"));
        }
        for to in to {
            for port in [9, 4343] {
                let _ = socket.send_to(&packet, (to.as_str(), port));
            }
        }
    }

    // LG

    fn lg(&self, command: &str) -> Result<String, Problem> {
        if self.code.trim().is_empty() {
            return Err(Problem::Said(
                "It needs the keycode from the TV's IP control menu".into(),
            ));
        }
        let mut stream =
            connect(&format!("{}:9761", self.address.trim())).map_err(|_| Problem::Silent)?;
        let cipher = lg_cipher(self.code.trim());
        let mut iv = [0; 16];
        getrandom::fill(&mut iv).map_err(|e| Problem::Said(e.to_string()))?;
        stream
            .write_all(&lg_lock(&cipher, iv, command))
            .map_err(|_| Problem::Silent)?;
        let mut answer = Vec::new();
        let mut part = [0; 1024];
        while answer.len() < 32 || !answer.len().is_multiple_of(16) {
            match stream.read(&mut part) {
                Ok(0) | Err(_) => break,
                Ok(count) => answer.extend(&part[..count]),
            }
        }
        if answer.is_empty() {
            return Err(Problem::Silent);
        }
        lg_open(&cipher, &answer).ok_or_else(|| {
            Problem::Said(
                "Wrong keycode. It can still be turned on, which needs none, but not off or to \
                 another input"
                    .into(),
            )
        })
    }

    // Sony

    fn sony(&self, service: &str, method: &str, params: Value) -> Result<Value, String> {
        let body = json!({ "method": method, "id": 1, "params": params, "version": "1.0" });
        let answer = web(
            Method::Post,
            &format!("{}/sony/{service}", self.address.trim()),
            &if self.code.trim().is_empty() {
                String::new()
            } else {
                format!("X-Auth-PSK: {}", self.code.trim())
            },
            &body.to_string(),
        )?;
        let answer: Value =
            serde_json::from_str(&answer).map_err(|_| "It didn't answer as a Bravia does")?;
        match answer["error"][1].as_str() {
            Some(problem) => Err(format!("It said: {problem}")),
            None => Ok(answer["result"][0].clone()),
        }
    }

    fn sony_power(&self, on: bool) -> Result<(), String> {
        self.sony("system", "setPowerStatus", json!([{ "status": on }]))
            .map(|_| ())
    }

    fn sony_state(&self) -> Result<State, String> {
        let power = match self.sony("system", "getPowerStatus", json!([])) {
            Err(problem) if problem == "No answer" => return Ok(State::Silent),
            other => other?,
        };
        if power["status"] != "active" {
            return Ok(State::Off);
        }
        // An error means nothing plays that has an address: not an input.
        let input = self
            .sony("avContent", "getPlayingContentInfo", json!([]))
            .ok()
            .and_then(|now| {
                let uri = now["uri"].as_str()?.to_string();
                uri.strip_prefix("extInput:hdmi?port=")?.parse().ok()
            });
        Ok(State::On(input.unwrap_or(0)))
    }

    // Roku

    fn roku(&self, method: Method, path: &str) -> Result<String, String> {
        web(
            method,
            &format!("{}:8060/{path}", self.address.trim()),
            "",
            "",
        )
    }

    fn roku_key(&self, key: &str) -> Result<(), String> {
        self.roku(Method::Post, &format!("keypress/{key}"))
            .map(|_| ())
            .map_err(|problem| {
                if problem.contains("403") {
                    "It refused. Turn on \u{201c}Control by mobile apps\u{201d} in its settings"
                        .into()
                } else {
                    problem
                }
            })
    }

    fn roku_state(&self) -> Result<State, String> {
        let about = match self.roku(Method::Get, "query/device-info") {
            Err(problem) if problem == "No answer" => return Ok(State::Silent),
            other => other?,
        };
        if between(&about, "<power-mode>", "</power-mode>").is_some_and(|mode| mode != "PowerOn") {
            return Ok(State::Off);
        }
        let app = self
            .roku(Method::Get, "query/active-app")
            .unwrap_or_default();
        let input = between(&app, "tvinput.hdmi", "\"").and_then(|n| n.parse().ok());
        Ok(State::On(input.unwrap_or(0)))
    }

    // PJLink

    /// Sends one command and gives back what follows the `=`.
    fn pjlink(&self, command: &str, value: &str) -> Result<String, Problem> {
        let mut stream =
            connect(&format!("{}:4352", self.address.trim())).map_err(|_| Problem::Silent)?;
        let hello = line(&mut stream).ok_or(Problem::Silent)?;
        let lock = match hello.strip_prefix("PJLINK 1 ") {
            Some(salt) => pjlink_lock(salt.trim(), self.code.trim()),
            None => String::new(),
        };
        stream
            .write_all(format!("{lock}%1{command} {value}\r").as_bytes())
            .map_err(|_| Problem::Silent)?;
        let answer = line(&mut stream).ok_or(Problem::Silent)?;
        if answer.contains("ERRA") {
            return Err(Problem::Said("It refused the password".into()));
        }
        let answer = answer
            .split_once('=')
            .map(|(_, answer)| answer.trim().to_string())
            .ok_or_else(|| Problem::Said("It didn't answer as PJLink does".into()))?;
        match answer.as_str() {
            "ERR1" | "ERR2" => Err(Problem::Said("It doesn't have that".into())),
            "ERR3" => Err(Problem::Said(
                "It can't do that now. It may be starting or cooling down".into(),
            )),
            "ERR4" => Err(Problem::Said("It reports a fault of its own".into())),
            _ => Ok(answer),
        }
    }

    fn pjlink_do(&self, command: &str, value: &str) -> Result<(), String> {
        match self.pjlink(command, value) {
            Ok(_) => Ok(()),
            Err(Problem::Silent) => Err("No answer".into()),
            Err(Problem::Said(problem)) => Err(problem),
        }
    }

    fn pjlink_state(&self) -> Result<State, String> {
        Ok(match self.pjlink("POWR", "?") {
            Err(Problem::Silent) => State::Silent,
            Err(Problem::Said(problem)) => return Err(problem),
            Ok(power) => match power.as_str() {
                "0" => State::Off,
                "1" => {
                    let input = self.pjlink("INPT", "?").ok();
                    let hdmi = input.and_then(|i| i.strip_prefix('3')?.parse().ok());
                    State::On(hdmi.unwrap_or(0))
                }
                _ => State::Busy,
            },
        })
    }
}

/// Why there is no answer to work with.
#[derive(Debug)]
enum Problem {
    Silent,
    Said(String),
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let start = text.find(from)? + from.len();
    let end = text[start..].find(to)?;
    Some(&text[start..start + end])
}

/// Reads up to the end of a line, which PJLink marks with a `\r`.
fn line(stream: &mut TcpStream) -> Option<String> {
    let mut text = Vec::new();
    let mut byte = [0];
    while text.len() < 256 {
        match stream.read(&mut byte) {
            Ok(1) if byte[0] == b'\r' => break,
            Ok(1) => text.push(byte[0]),
            _ => break,
        }
    }
    (!text.is_empty()).then(|| String::from_utf8_lossy(&text).trim().to_string())
}

fn pjlink_lock(salt: &str, password: &str) -> String {
    let sum = Md5::digest(format!("{salt}{password}"));
    sum.iter().map(|b| format!("{b:02x}")).collect()
}

/// The packet that wakes a network card: six times 255, then the address
/// sixteen times.
fn wake_packet(mac: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = mac
        .chars()
        .filter_map(|c| c.to_digit(16))
        .map(|d| d as u8)
        .collect();
    if digits.len() != 12 {
        return None;
    }
    let mac: Vec<u8> = digits.chunks(2).map(|d| d[0] << 4 | d[1]).collect();
    let mut packet = vec![0xFF; 6];
    for _ in 0..16 {
        packet.extend(&mac);
    }
    Some(packet)
}

fn lg_state(app: &str) -> Result<State, String> {
    let Some(app) = app.strip_prefix("APP:") else {
        return Err(format!("It said: {app}"));
    };
    Ok(match app.trim() {
        "" => State::Off,
        app => State::On(
            app.strip_prefix("com.webos.app.hdmi")
                .and_then(|n| n.parse().ok())
                .unwrap_or(0),
        ),
    })
}

/// LG's key is made of the keycode the TV shows.
fn lg_cipher(code: &str) -> Aes128 {
    const SALT: [u8; 16] = [
        0x63, 0x61, 0xb8, 0x0e, 0x9b, 0xdc, 0xa6, 0x63, 0x8d, 0x07, 0x20, 0xf2, 0xcc, 0x56, 0x8f,
        0xb9,
    ];
    let mut key = [0; 16];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(code.as_bytes(), &SALT, 16384, &mut key);
    Aes128::new(&key.into())
}

/// The start value on its own, then the command chained block to block.
fn lg_lock(cipher: &Aes128, iv: [u8; 16], command: &str) -> Vec<u8> {
    let mut text = format!("{command}\r").into_bytes();
    if text.len().is_multiple_of(16) {
        text.push(b' ');
    }
    let fill = 16 - text.len() % 16;
    text.extend(std::iter::repeat_n(fill as u8, fill));
    let mut first = Block::from(iv);
    cipher.encrypt_block(&mut first);
    let mut out = first.to_vec();
    let mut before = iv;
    for part in text.chunks(16) {
        let mut block = Block::default();
        for (n, b) in block.iter_mut().enumerate() {
            *b = part[n] ^ before[n];
        }
        cipher.encrypt_block(&mut block);
        before = block.into();
        out.extend(before);
    }
    out
}

/// The answer's first line, or `None` if it isn't one.
fn lg_open(cipher: &Aes128, answer: &[u8]) -> Option<String> {
    if answer.len() < 32 || !answer.len().is_multiple_of(16) {
        return None;
    }
    let mut blocks = answer.chunks(16);
    let mut iv = Block::clone_from_slice(blocks.next()?);
    cipher.decrypt_block(&mut iv);
    let mut before: [u8; 16] = iv.into();
    let mut text = Vec::new();
    for part in blocks {
        let mut block = Block::clone_from_slice(part);
        cipher.decrypt_block(&mut block);
        text.extend(block.iter().zip(before).map(|(b, x)| b ^ x));
        before.copy_from_slice(part);
    }
    let end = text.iter().position(|b| *b == b'\n')?;
    let line = std::str::from_utf8(&text[..end]).ok()?;
    let line = line.trim_matches(['\0', '\r', ' ']);
    // What another keycode locked can end in a line by chance.
    let words = !line.is_empty() && line.chars().all(|c| c == ' ' || c.is_ascii_graphic());
    words.then(|| line.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lg_commands_open_with_the_same_code_only() {
        let cipher = lg_cipher("ABCD1234");
        // Fifteen letters and the end of the line fill a block: the odd case.
        for command in ["POWER off", "INPUT_SELECT hd", "CURRENT_APP\n"] {
            let mut iv = [7; 16];
            iv[0] = command.len() as u8;
            let locked = lg_lock(&cipher, iv, command);
            assert!(locked.len().is_multiple_of(16));
            assert_eq!(
                lg_open(&cipher, &locked).as_deref(),
                command.strip_suffix('\n'),
            );
        }
        let locked = lg_lock(&cipher, [1; 16], "CURRENT_APP\n");
        assert_eq!(lg_open(&lg_cipher("WRONG000"), &locked), None);
    }

    #[test]
    fn lg_tells_its_input() {
        assert_eq!(lg_state("APP:com.webos.app.hdmi2").unwrap(), State::On(2));
        assert_eq!(lg_state("APP:netflix").unwrap(), State::On(0));
        assert_eq!(lg_state("APP:").unwrap(), State::Off);
        assert!(lg_state("ERR").is_err());
    }

    #[test]
    fn a_wake_packet_holds_the_address_sixteen_times() {
        let packet = wake_packet("a0:B1:c2-d3-e4-f5").unwrap();
        assert_eq!(packet.len(), 102);
        assert_eq!(packet[6..12], [0xA0, 0xB1, 0xC2, 0xD3, 0xE4, 0xF5]);
        assert_eq!(wake_packet("a0:b1"), None);
    }

    #[test]
    fn pjlink_hashes_the_salt_and_the_password() {
        // The example in the PJLink specification.
        assert_eq!(
            pjlink_lock("498e4a67", "JBMIAProjectorLink"),
            "5d8409bc1c3fa39749434aa3a5c38682"
        );
    }

    fn screen(kind: Kind, code: &str) -> Screen {
        Screen {
            kind,
            address: "127.0.0.1".into(),
            mac: String::new(),
            code: code.into(),
            input: 2,
        }
    }

    /// Answers each connection to `port` with what `answer` makes of it.
    fn pretend(port: u16, mut answer: impl FnMut(&mut TcpStream) + Send + 'static) {
        let listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                answer(&mut stream.unwrap());
            }
        });
    }

    #[test]
    fn a_projector_turns_on_and_takes_its_input() {
        let (mut power, mut input) = ('0', "31".to_string());
        pretend(4352, move |stream| {
            stream.write_all(b"PJLINK 1 498e4a67\r").unwrap();
            let said = line(stream).unwrap();
            let Some(said) = said.strip_prefix(&pjlink_lock("498e4a67", "secret")) else {
                stream.write_all(b"PJLINK ERRA\r").unwrap();
                return;
            };
            let answer = match said {
                "%1POWR ?" => format!("%1POWR={power}"),
                "%1POWR 1" => {
                    power = '1';
                    "%1POWR=OK".into()
                }
                "%1POWR 0" => {
                    power = '0';
                    "%1POWR=OK".into()
                }
                "%1INPT ?" => format!("%1INPT={input}"),
                "%1INPT 32" => {
                    input = "32".into();
                    "%1INPT=OK".into()
                }
                other => panic!("{other}"),
            };
            stream.write_all(format!("{answer}\r").as_bytes()).unwrap();
        });
        let wrong = screen(Kind::PjLink, "wrong").state();
        assert_eq!(wrong, Err("It refused the password".into()));
        let projector = screen(Kind::PjLink, "secret");
        assert_eq!(projector.state(), Ok(State::Off));
        projector.turn_on(&|| false).unwrap();
        assert_eq!(projector.state(), Ok(State::On(2)));
        projector.turn_off().unwrap();
        assert_eq!(projector.state(), Ok(State::Off));
    }

    #[test]
    fn an_lg_takes_its_input_the_older_way() {
        let mut app = "hdmi1".to_string();
        pretend(9761, move |stream| {
            let cipher = lg_cipher("ABCD1234");
            let mut said = [0; 1024];
            let count = stream.read(&mut said).unwrap();
            // Commands end in \r, answers in \n.
            let mut said = said[..count].to_vec();
            let answer = {
                let mut before = Block::clone_from_slice(&said[..16]);
                cipher.decrypt_block(&mut before);
                let mut before: [u8; 16] = before.into();
                let mut text = String::new();
                for part in said.split_off(16).chunks(16) {
                    let mut block = Block::clone_from_slice(part);
                    cipher.decrypt_block(&mut block);
                    text.extend(block.iter().zip(before).map(|(b, x)| char::from(b ^ x)));
                    before.copy_from_slice(part);
                }
                match text.split('\r').next().unwrap() {
                    "CURRENT_APP" => format!("APP:com.webos.app.{app}"),
                    "INPUT_SELECT hdmi2" => "ERROR".into(),
                    "APP_LAUNCH com.webos.app.hdmi2" => {
                        app = "hdmi2".into();
                        "OK".into()
                    }
                    other => panic!("{other}"),
                }
            };
            stream
                .write_all(&lg_lock(&cipher, [3; 16], &format!("{answer}\n")))
                .unwrap();
        });
        let tv = screen(Kind::Lg, "ABCD1234");
        assert_eq!(tv.state(), Ok(State::On(1)));
        tv.turn_on(&|| false).unwrap();
        assert_eq!(tv.state(), Ok(State::On(2)));
        let wrong = screen(Kind::Lg, "").state().unwrap_err();
        assert!(wrong.contains("keycode"));
    }

    #[test]
    fn a_roku_says_when_it_may_not_be_controlled() {
        pretend(8060, move |stream| {
            let mut said = [0; 2048];
            let count = stream.read(&mut said).unwrap();
            let said = String::from_utf8_lossy(&said[..count]).to_string();
            let (code, body) = if said.starts_with("GET /query/device-info") {
                (
                    "200 OK",
                    "<device-info><power-mode>PowerOn</power-mode></device-info>",
                )
            } else if said.starts_with("GET /query/active-app") {
                (
                    "200 OK",
                    "<active-app><app id=\"tvinput.hdmi1\">HDMI</app></active-app>",
                )
            } else {
                assert!(said.starts_with("POST /keypress/InputHDMI2"), "{said}");
                ("403 Forbidden", "")
            };
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 {code}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).unwrap();
        });
        let tv = screen(Kind::Roku, "");
        assert_eq!(tv.state(), Ok(State::On(1)));
        let problem = tv.set_input(2).unwrap_err();
        assert!(problem.contains("mobile apps"), "{problem}");
    }

    #[test]
    fn lg_locks_as_another_program_does() {
        // Made with Python's hashlib and OpenSSL.
        let locked = lg_lock(&lg_cipher("ABCD1234"), [9; 16], "POWER off");
        let locked: String = locked.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            locked,
            "0d5d5faf32afb1bc1730714206f6cacbda392c2974077481a9abfe1f3fd35e8e"
        );
    }
}
