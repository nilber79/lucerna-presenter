//! The show for programs that stay connected: a WebSocket that tells them
//! every change at once, and OSC.

use std::{
    io::ErrorKind,
    net::{TcpListener, TcpStream, UdpSocket},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::Sender,
    },
    thread::JoinHandle,
    time::Duration,
};

use rosc::{OscPacket, OscType};
use serde_json::{Value, json};
use tungstenite::{
    Message, WebSocket, accept_hdr,
    handshake::server::{ErrorResponse, Request, Response},
};

use crate::{Action, Shared, pin_in};

/// How often a connection looks for something to say.
const LOOK: Duration = Duration::from_millis(50);
/// More programs than this at once is a mistake somewhere.
const MOST: usize = 32;

/// A listener on its own thread. Dropping it stops it.
pub(crate) struct Listener {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    fn start(
        name: &str,
        run: impl FnOnce(Arc<AtomicBool>) + Send + 'static,
    ) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn({
                let stop = stop.clone();
                move || run(stop)
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}

/// Listens for WebSocket connections on `port`; 0 picks a free one.
pub(crate) fn websocket(
    port: u16,
    shared: Arc<Mutex<Shared>>,
    send: Sender<Action>,
) -> Result<(Listener, u16), String> {
    let error = |e: std::io::Error| format!("could not listen on port {port}: {e}");
    let listener = TcpListener::bind(("0.0.0.0", port)).map_err(error)?;
    listener.set_nonblocking(true).map_err(error)?;
    let port = listener.local_addr().map_err(error)?.port();
    let started = Listener::start("lucerna-websocket", move |stop| {
        let count = Arc::new(AtomicUsize::new(0));
        while !stop.load(Ordering::SeqCst) {
            let Ok((stream, _)) = listener.accept() else {
                std::thread::sleep(LOOK);
                continue;
            };
            if count.load(Ordering::SeqCst) >= MOST {
                continue;
            }
            let (stop, shared, send) = (stop.clone(), shared.clone(), send.clone());
            let here = count.clone();
            here.fetch_add(1, Ordering::SeqCst);
            let started = std::thread::Builder::new()
                .name("lucerna-connection".into())
                .spawn(move || {
                    converse(stream, &stop, &shared, &send);
                    here.fetch_sub(1, Ordering::SeqCst);
                });
            if started.is_err() {
                count.fetch_sub(1, Ordering::SeqCst);
            }
        }
    })?;
    Ok((started, port))
}

/// One connection, until either side ends it.
fn converse(stream: TcpStream, stop: &AtomicBool, shared: &Mutex<Shared>, send: &Sender<Action>) {
    // The listener's setting carries over on some systems.
    let ready = stream.set_nonblocking(false).is_ok()
        && stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .is_ok()
        && stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .is_ok()
        && stream.set_nodelay(true).is_ok();
    if !ready {
        return;
    }
    let mut pin = String::new();
    let greeting = |request: &Request, response: Response| -> Result<Response, ErrorResponse> {
        pin = pin_in(request.uri().query().unwrap_or_default());
        Ok(response)
    };
    let Ok(mut socket) = accept_hdr(stream, greeting) else {
        return;
    };
    if socket.get_ref().set_read_timeout(Some(LOOK)).is_err() {
        return;
    }
    let mut version = None;
    let mut items = Value::Null;
    while !stop.load(Ordering::SeqCst) {
        let news = shared
            .lock()
            .ok()
            .filter(|s| version != Some(s.version))
            .map(|s| (s.version, s.state.clone()));
        if let Some((new, state)) = news {
            version = Some(new);
            // The whole run of show goes out only when it changed: a
            // running timer changes the state every second.
            let mut state: Value = serde_json::from_str(&state).unwrap_or_default();
            if state["items"] == items {
                if let Some(state) = state.as_object_mut() {
                    state.remove("items");
                }
            } else {
                items = state["items"].clone();
            }
            if say(&mut socket, &state).is_err() {
                return;
            }
        }
        let answer = match socket.read() {
            Ok(Message::Text(text)) => hear(&text, &pin, shared, send),
            Ok(Message::Close(_)) => {
                // Flushing says goodbye properly.
                socket.flush().ok();
                return;
            }
            Ok(_) => continue,
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                continue;
            }
            Err(_) => return,
        };
        if say(&mut socket, &answer).is_err() {
            return;
        }
    }
    socket.close(None).ok();
    socket.flush().ok();
}

fn say(socket: &mut WebSocket<TcpStream>, value: &Value) -> tungstenite::Result<()> {
    socket.send(Message::text(value.to_string()))
}

/// Carries out what a program sent and says what came of it.
fn hear(text: &str, pin: &str, shared: &Mutex<Shared>, send: &Sender<Action>) -> Value {
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(e) => return json!({"ok": false, "error": format!("not JSON: {e}")}),
    };
    let given = match &value["pin"] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => pin.to_string(),
    };
    let right = shared
        .lock()
        .is_ok_and(|s| s.pin.is_empty() || s.pin == given.trim());
    if !right {
        // Slows down anyone trying them all.
        std::thread::sleep(Duration::from_millis(500));
        return json!({"ok": false, "error": "wrong or missing PIN"});
    }
    match Action::from_value(&value) {
        Ok(action) => {
            send.send(action).ok();
            json!({"ok": true})
        }
        Err(error) => json!({"ok": false, "error": error}),
    }
}

/// Listens for OSC messages on `port`; 0 picks a free one. OSC has no way
/// to send a PIN.
pub(crate) fn osc(port: u16, send: Sender<Action>) -> Result<(Listener, u16), String> {
    let error = |e: std::io::Error| format!("could not listen on port {port}: {e}");
    let socket = UdpSocket::bind(("0.0.0.0", port)).map_err(error)?;
    socket.set_read_timeout(Some(LOOK * 4)).map_err(error)?;
    let port = socket.local_addr().map_err(error)?.port();
    let started = Listener::start("lucerna-osc", move |stop| {
        let mut buffer = vec![0; 65_536];
        while !stop.load(Ordering::SeqCst) {
            let Ok((size, _)) = socket.recv_from(&mut buffer) else {
                continue;
            };
            if let Ok((_, packet)) = rosc::decoder::decode_udp(&buffer[..size]) {
                unpack(packet, &send);
            }
        }
    })?;
    Ok((started, port))
}

fn unpack(packet: OscPacket, send: &Sender<Action>) {
    match packet {
        OscPacket::Bundle(bundle) => {
            for packet in bundle.content {
                unpack(packet, send);
            }
        }
        OscPacket::Message(message) => {
            let values = message
                .args
                .into_iter()
                .filter_map(|value| {
                    Some(match value {
                        OscType::Int(n) => json!(n),
                        OscType::Long(n) => json!(n),
                        OscType::Float(n) => json!(n),
                        OscType::Double(n) => json!(n),
                        OscType::String(s) => json!(s),
                        OscType::Bool(b) => json!(b),
                        _ => return None,
                    })
                })
                .collect();
            match Action::from_osc(&message.addr, values) {
                Ok(action) => {
                    send.send(action).ok();
                }
                Err(error) => eprintln!("OSC {}: {error}", message.addr),
            }
        }
    }
}
