//! OBS through its own WebSocket server (obs-websocket 5, in OBS since
//! version 28), as its published protocol describes it.

use std::net::TcpStream;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tungstenite::{Message, WebSocket};

use crate::connect;

/// The port OBS listens on unless it was changed there.
const PORT: u16 = 4455;

/// The version of the protocol this speaks.
const RPC_VERSION: u32 = 1;

// What OBS answers when something is already the way it was asked to be, or
// isn't there.
const ALREADY_RUNNING: u64 = 500;
const NOT_RUNNING: u64 = 501;
const NOT_FOUND: u64 = 600;

/// What OBS shall do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObsRequest {
    /// Go to the scene with this name.
    Scene(String),
    /// Start (true) or stop recording.
    Record(bool),
    /// Start or stop streaming.
    Stream(bool),
    /// Start or stop the virtual camera.
    VirtualCamera(bool),
    /// Save the replay buffer.
    SaveReplay,
    /// Mute (true) or unmute the audio source with this name.
    Mute(String, bool),
}

impl ObsRequest {
    /// The request's name in the protocol and what goes with it.
    fn parts(&self) -> (&'static str, Value) {
        match self {
            Self::Scene(name) => ("SetCurrentProgramScene", json!({ "sceneName": name })),
            Self::Record(true) => ("StartRecord", Value::Null),
            Self::Record(false) => ("StopRecord", Value::Null),
            Self::Stream(true) => ("StartStream", Value::Null),
            Self::Stream(false) => ("StopStream", Value::Null),
            Self::VirtualCamera(true) => ("StartVirtualCam", Value::Null),
            Self::VirtualCamera(false) => ("StopVirtualCam", Value::Null),
            Self::SaveReplay => ("SaveReplayBuffer", Value::Null),
            Self::Mute(name, on) => (
                "SetInputMute",
                json!({ "inputName": name, "inputMuted": on }),
            ),
        }
    }

    /// What OBS's refusal means to the operator. It is none if things are
    /// already as they were asked to be.
    fn refused(&self, code: u64, comment: &str) -> Result<(), String> {
        match (self, code) {
            (
                Self::Record(true) | Self::Stream(true) | Self::VirtualCamera(true),
                ALREADY_RUNNING,
            )
            | (
                Self::Record(false) | Self::Stream(false) | Self::VirtualCamera(false),
                NOT_RUNNING,
            ) => Ok(()),
            (Self::SaveReplay, NOT_RUNNING) => Err("The replay buffer isn't running in OBS".into()),
            (Self::Scene(name), NOT_FOUND) => Err(format!("OBS has no scene called {name}")),
            (Self::Mute(name, _), NOT_FOUND) => {
                Err(format!("OBS has no audio source called {name}"))
            }
            _ if comment.is_empty() => Err(format!("OBS refused it ({code})")),
            _ => Err(format!("OBS refused it ({code}): {comment}")),
        }
    }
}

/// Connects to the OBS at `to`, has it do `request` and waits for its word
/// that it did.
pub(crate) fn send(to: &str, password: &str, request: &ObsRequest) -> Result<(), String> {
    if let ObsRequest::Scene(name) | ObsRequest::Mute(name, _) = request
        && name.trim().is_empty()
    {
        return Err("It has no name yet".into());
    }
    let to = to.trim().trim_start_matches("ws://").trim_end_matches('/');
    let to = if to.is_empty() || to.contains(':') {
        to.to_string()
    } else {
        format!("{to}:{PORT}")
    };
    let stream = connect(&to)?;
    let (mut socket, _) = tungstenite::client(format!("ws://{to}/"), stream)
        .map_err(|_| "It didn't answer as OBS does".to_string())?;

    let hello = wait_for(&mut socket, 0)?;
    let mut identify = json!({ "rpcVersion": RPC_VERSION, "eventSubscriptions": 0 });
    let asks = &hello["authentication"];
    if let (Some(salt), Some(challenge)) = (asks["salt"].as_str(), asks["challenge"].as_str()) {
        if password.is_empty() {
            return Err("OBS asks for its WebSocket password".into());
        }
        identify["authentication"] = proof(password, salt, challenge).into();
    }
    say(&mut socket, 1, identify)?;
    wait_for(&mut socket, 2)?;

    let (name, data) = request.parts();
    let mut ask = json!({ "requestType": name, "requestId": "lucerna" });
    if !data.is_null() {
        ask["requestData"] = data;
    }
    say(&mut socket, 6, ask)?;
    let answer = wait_for(&mut socket, 7)?;
    let _ = socket.close(None);
    let status = &answer["requestStatus"];
    if status["result"] == true {
        return Ok(());
    }
    request.refused(
        status["code"].as_u64().unwrap_or(0),
        status["comment"].as_str().unwrap_or_default(),
    )
}

/// Shows that the password is known without sending it.
fn proof(password: &str, salt: &str, challenge: &str) -> String {
    let hash = |text: String| STANDARD.encode(Sha256::digest(text));
    hash(hash(format!("{password}{salt}")) + challenge)
}

fn say(socket: &mut WebSocket<TcpStream>, op: u8, data: Value) -> Result<(), String> {
    let text = json!({ "op": op, "d": data }).to_string();
    socket
        .send(Message::text(text))
        .map_err(|_| "The connection broke off".to_string())
}

/// The next message of the kind `op`. Others are passed over.
fn wait_for(socket: &mut WebSocket<TcpStream>, op: u64) -> Result<Value, String> {
    loop {
        match socket.read() {
            Ok(Message::Text(text)) => {
                let mut message: Value = serde_json::from_str(&text)
                    .map_err(|_| "It didn't answer as OBS does".to_string())?;
                if message["op"] == op {
                    return Ok(message["d"].take());
                }
            }
            Ok(Message::Close(why)) => {
                return Err(match why.map(|w| u16::from(w.code)) {
                    Some(4009) => "OBS refused the password".into(),
                    Some(4010) => "This version of OBS speaks another protocol".into(),
                    _ => "OBS closed the connection".into(),
                });
            }
            Ok(_) => {}
            Err(_) => return Err("OBS stopped answering".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use tungstenite::protocol::{CloseFrame, frame::coding::CloseCode};

    use super::*;

    const SALT: &str = "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=";
    const CHALLENGE: &str = "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=";

    #[test]
    fn the_password_is_proven_as_the_protocol_says() {
        // The protocol's own salt, challenge and password, worked out with
        // Python's hashlib.
        assert_eq!(
            proof("supersecretpassword", SALT, CHALLENGE),
            "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4="
        );
    }

    /// Answers one connection as the protocol describes, and gives what was
    /// asked.
    fn answered(code: u64) -> (String, std::thread::JoinHandle<Option<Value>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = listener.local_addr().unwrap().to_string();
        let work = std::thread::spawn(move || {
            let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
            let asks = json!({ "salt": SALT, "challenge": CHALLENGE });
            say(
                &mut socket,
                0,
                json!({ "rpcVersion": 1, "authentication": asks }),
            )
            .unwrap();
            let who = wait_for(&mut socket, 1).ok()?;
            if who["authentication"] != proof("secret", SALT, CHALLENGE) {
                let frame = CloseFrame {
                    code: CloseCode::from(4009),
                    reason: "Authentication failed.".into(),
                };
                socket.close(Some(frame)).unwrap();
                while socket.read().is_ok() {}
                return None;
            }
            say(&mut socket, 2, json!({ "negotiatedRpcVersion": 1 })).unwrap();
            let asked = wait_for(&mut socket, 6).unwrap();
            // Something else in between is passed over.
            say(&mut socket, 5, json!({ "eventType": "Other" })).unwrap();
            let status = json!({ "result": code == 100, "code": code });
            say(&mut socket, 7, json!({ "requestStatus": status })).unwrap();
            while socket.read().is_ok() {}
            Some(asked)
        });
        (to, work)
    }

    #[test]
    fn obs_is_asked_and_its_answer_is_told() {
        let scene = ObsRequest::Scene("Camera".into());
        let (to, work) = answered(100);
        send(&to, "secret", &scene).unwrap();
        let asked = work.join().unwrap().unwrap();
        assert_eq!(asked["requestType"], "SetCurrentProgramScene");
        assert_eq!(asked["requestData"]["sceneName"], "Camera");

        let (to, _) = answered(NOT_FOUND);
        let problem = send(&to, "secret", &scene).unwrap_err();
        assert!(problem.contains("no scene called Camera"), "{problem}");

        // Recording already: what was asked for is so.
        let (to, _) = answered(ALREADY_RUNNING);
        send(&to, "secret", &ObsRequest::Record(true)).unwrap();
        let (to, _) = answered(NOT_RUNNING);
        assert!(send(&to, "secret", &ObsRequest::SaveReplay).is_err());
    }

    #[test]
    fn a_wrong_or_missing_password_is_told() {
        let (to, _) = answered(100);
        let problem = send(&to, "wrong", &ObsRequest::Record(true)).unwrap_err();
        assert_eq!(problem, "OBS refused the password");
        let (to, _) = answered(100);
        let problem = send(&to, "", &ObsRequest::Record(true)).unwrap_err();
        assert!(problem.contains("asks for"), "{problem}");
    }
}
