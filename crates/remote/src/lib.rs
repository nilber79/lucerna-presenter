//! Browser access to a running show, over the local network:
//!
//! - `/` is a remote for a phone or tablet: the run of show, the slides,
//!   next and previous, clear and black.
//! - `/stage` is a stage screen for any browser: current and next words
//!   and a clock, or any of the operator's stage layouts.
//! - `/api/state` gives the show's state as JSON, and `/api/action` takes
//!   commands, for other programs (a Stream Deck, Companion, a script).
//! - A WebSocket on the next port tells programs every change at once, and
//!   OSC on the one after takes commands; see `socket.rs`.
//!
//! Reading needs nothing; anything that changes the show needs the PIN the
//! operator sees, so a phone on the church Wi-Fi can't take over by
//! accident. The server runs on its own thread and never touches the show
//! directly: actions go to the app through a channel, and the app publishes
//! the state after every change.

use std::{
    io::Read,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender, channel},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

mod action;
pub mod audience;
mod draw;
mod socket;
mod stage;

pub use action::{Action, Which};
pub use draw::{DrawStep, Drawn};
use lucerna_core::{BoxContent, Layout, LiveSnapshot, layout::slide_text};
use serde_json::{Value, json};
use socket::Listener;
pub use stage::StageTimer;

/// The port Lucerna listens on unless the operator picks another.
pub const DEFAULT_PORT: u16 = 7380;

/// Extra things the app knows that the snapshot doesn't.
#[derive(Debug, Clone, Default)]
pub struct Extra {
    /// The background layer, by file name, if anything is on it.
    pub background: Option<String>,
    /// The media loop, as the operator sees it ("Looping clips · 2 of 4"),
    /// if one runs.
    pub media_loop: Option<String>,
    /// Running timers: name, time ("4:59") and whether past their end.
    pub timers: Vec<(String, String, bool)>,
    /// Everything actions can name.
    pub lists: Lists,
    /// The layouts a browser's stage screen can show.
    pub stage_layouts: Vec<Layout>,
    /// Every timer, for those layouts.
    pub stage_timers: Vec<StageTimer>,
    /// The color of the chords over the words, while there are any.
    pub chord_color: Option<String>,
}

/// The operator's things, by id and name.
#[derive(Debug, Clone, Default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Lists {
    pub actions: Vec<(u32, String)>,
    pub timers: Vec<(u32, String)>,
    pub playlists: Vec<(u32, String)>,
    pub messages: Vec<(u32, String)>,
    pub overlays: Vec<(u32, String)>,
    /// Whether there is a Bible to show passages from.
    pub scripture: bool,
    pub looks: Vec<(u32, String)>,
    /// What can be sent to other equipment.
    pub commands: Vec<(u32, String)>,
    /// TVs and projectors.
    pub tvs: Vec<(u32, String)>,
    /// And whether each is on.
    pub outputs: Vec<(u32, String, bool)>,
}

impl Lists {
    fn json(&self) -> Value {
        let named = |list: &[(u32, String)]| {
            list.iter()
                .map(|(id, name)| json!({"id": id, "name": name}))
                .collect::<Vec<_>>()
        };
        json!({
            "actions": named(&self.actions),
            "timers": named(&self.timers),
            "playlists": named(&self.playlists),
            "messages": named(&self.messages),
            "overlays": named(&self.overlays),
            "scripture": self.scripture,
            "looks": named(&self.looks),
            "commands": named(&self.commands),
            "tvs": named(&self.tvs),
            "outputs": self
                .outputs
                .iter()
                .map(|(id, name, on)| json!({"id": id, "name": name, "on": on}))
                .collect::<Vec<_>>(),
        })
    }
}

/// The show's state as JSON, for `/api/state` and the pages.
pub fn state_json(snapshot: &LiveSnapshot, extra: &Extra, version: u64) -> String {
    let presentation = snapshot.presentation.as_deref();
    let items: Vec<Value> = presentation
        .map(|p| {
            p.items
                .iter()
                .map(|item| {
                    json!({
                        "name": item.name,
                        "kind": if item.song.is_some() { "song" } else { "presentation" },
                        "slides": item
                            .slides
                            .iter()
                            .map(|s| slide_text(s, None))
                            .collect::<Vec<_>>(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let cursor = snapshot
        .shown_cursor()
        .map(|c| json!({"item": c.item, "slide": c.slide}));
    let next = snapshot
        .next_cursor()
        .filter(|_| snapshot.aside.is_none())
        .map(|c| json!({"item": c.item, "slide": c.slide}));
    json!({
        "version": version,
        "live": snapshot.is_live() || snapshot.aside.is_some(),
        "aside": snapshot.aside.as_ref().map(|a| a.item.name.clone()),
        "black": snapshot.blanked,
        "slide_cleared": snapshot.slide_cleared,
        "cursor": cursor,
        "next": next,
        "current_text": BoxContent::CurrentText { text_box: None }.text(snapshot),
        "next_text": BoxContent::NextText { text_box: None }.text(snapshot),
        "notes": BoxContent::Notes.text(snapshot),
        "background": extra.background,
        "media_loop": extra.media_loop,
        "variables": snapshot.variables,
        "timers": extra
            .timers
            .iter()
            .map(|(name, time, overtime)| json!({"name": name, "time": time, "overtime": overtime}))
            .collect::<Vec<_>>(),
        "run_of_show": presentation.map(|p| p.name.clone()),
        "items": items,
        "lists": extra.lists.json(),
        "stage_message": stage::stage_messages(snapshot),
        "stage_layouts": stage::layouts_json(snapshot, extra),
    })
    .to_string()
}

/// The addresses other devices on the network can use to reach this
/// computer on `port`, best guess first.
pub fn addresses(port: u16) -> Vec<String> {
    let mut list = Vec::new();
    if let Some(ip) = lan() {
        list.push(format!("http://{ip}:{port}"));
    }
    list.push(format!("http://localhost:{port}"));
    list
}

/// This computer's address on the local network. Kept for a few seconds,
/// since a screen asks for it on every redraw.
fn lan() -> Option<Ipv4Addr> {
    static LAST: Mutex<Option<(Instant, Option<Ipv4Addr>)>> = Mutex::new(None);
    let mut last = LAST.lock().ok()?;
    if let Some((at, ip)) = *last
        && at.elapsed() < Duration::from_secs(5)
    {
        return ip;
    }
    // Connecting a UDP socket sends nothing; it only makes the system pick
    // the network interface it would use for the internet.
    let route = UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("192.0.2.1:9").map(|_| s))
        .and_then(|s| s.local_addr())
        .ok()
        .and_then(|a| v4(a.ip()));
    let all: Vec<(String, Ipv4Addr)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| Some((i.name.clone(), v4(i.ip())?)))
        .collect();
    let found = best(route, &all);
    *last = Some((Instant::now(), found));
    found
}

fn v4(ip: IpAddr) -> Option<Ipv4Addr> {
    match ip {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
}

/// The address phones in the building can reach: the one used for the
/// internet, unless that is a VPN's (such as Tailscale's) or a virtual
/// machine's and there is a real one.
fn best(route: Option<Ipv4Addr>, all: &[(String, Ipv4Addr)]) -> Option<Ipv4Addr> {
    const NOT_REAL: [&str; 15] = [
        "tailscale",
        "zerotier",
        "wireguard",
        "vpn",
        "tun",
        "tap",
        "wg",
        "docker",
        "veth",
        "virtual",
        "vmware",
        "vmnet",
        "wsl",
        "hyper-v",
        "br-",
    ];
    let real = |ip: &Ipv4Addr| {
        ip.is_private()
            && !all.iter().any(|(name, a)| {
                let name = name.to_lowercase();
                a == ip && NOT_REAL.iter().any(|word| name.contains(word))
            })
    };
    let usable = |ip: &Ipv4Addr| !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local();
    route
        .filter(real)
        .or_else(|| all.iter().map(|(_, ip)| *ip).find(real))
        .or(route.filter(usable))
        .or_else(|| all.iter().map(|(_, ip)| *ip).find(usable))
}

struct Shared {
    state: String,
    /// Changes with every state.
    version: u64,
    pin: String,
    picture: draw::Picture,
}

/// The running server. Dropping it stops it.
pub struct Server {
    server: Arc<tiny_http::Server>,
    shared: Arc<Mutex<Shared>>,
    actions: Receiver<Action>,
    send: Sender<Action>,
    drawn: Receiver<Drawn>,
    port: u16,
    socket: Option<(Listener, u16)>,
    osc: Option<(Listener, u16)>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    /// Starts listening on every network interface at `port` (0 picks a
    /// free one). `pin` guards actions.
    pub fn start(port: u16, pin: &str) -> Result<Server, String> {
        let any = port == 0;
        let server = tiny_http::Server::http(("0.0.0.0", port))
            .map_err(|e| format!("could not listen on port {port}: {e}"))?;
        let port = match server.server_addr() {
            tiny_http::ListenAddr::IP(SocketAddr::V4(a)) => a.port(),
            tiny_http::ListenAddr::IP(SocketAddr::V6(a)) => a.port(),
            #[allow(unreachable_patterns)]
            _ => port,
        };
        let server = Arc::new(server);
        let shared = Arc::new(Mutex::new(Shared {
            state: "{}".into(),
            version: 0,
            pin: pin.to_string(),
            picture: draw::Picture::default(),
        }));
        let (send, actions) = channel();
        let (draw, drawn) = channel();
        let thread = {
            let server = server.clone();
            let shared = shared.clone();
            let send = send.clone();
            std::thread::Builder::new()
                .name("lucerna-remote".into())
                .spawn(move || serve(&server, &shared, &send, &draw))
                .map_err(|e| e.to_string())?
        };
        // Without the WebSocket, phones and the web requests still work.
        let socket_port = if any { 0 } else { port.saturating_add(1) };
        let socket = socket::websocket(socket_port, shared.clone(), send.clone())
            .map_err(|error| eprintln!("No WebSocket: {error}"))
            .ok();
        Ok(Server {
            server,
            shared,
            actions,
            send,
            drawn,
            port,
            socket,
            osc: None,
            thread: Some(thread),
        })
    }

    /// The port it listens on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The port programs can stay connected to, if it is free.
    pub fn socket_port(&self) -> Option<u16> {
        self.socket.as_ref().map(|(_, port)| *port)
    }

    /// Starts or stops taking OSC, two ports after the web one.
    pub fn set_osc(&mut self, on: bool) -> Result<(), String> {
        if !on {
            self.osc = None;
        } else if self.osc.is_none() {
            let port = self.port.saturating_add(2);
            self.osc = Some(socket::osc(port, self.send.clone())?);
        }
        Ok(())
    }

    /// The port OSC comes in on, while it is on.
    pub fn osc_port(&self) -> Option<u16> {
        self.osc.as_ref().map(|(_, port)| *port)
    }

    /// Replaces the state browsers see.
    pub fn publish(&self, state: String) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.state = state;
            shared.version += 1;
        }
    }

    /// Changes the PIN.
    pub fn set_pin(&self, pin: &str) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.pin = pin.to_string();
        }
    }

    /// Whether someone looks at the picture of the screens, to draw on it.
    pub fn wants_picture(&self) -> bool {
        self.shared.lock().is_ok_and(|s| s.picture.wanted())
    }

    /// Replaces that picture, a JPEG file.
    pub fn show_picture(&self, file: Vec<u8>) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.picture.file = file;
            shared.picture.version += 1;
        }
    }

    /// What was drawn next on a phone, if anything.
    pub fn try_drawn(&self) -> Option<Drawn> {
        self.drawn.try_recv().ok()
    }

    /// The next action asked for, if any.
    pub fn try_recv(&self) -> Option<Action> {
        self.actions.try_recv().ok()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}

const REMOTE_PAGE: &str = include_str!("pages/remote.html");
const STAGE_PAGE: &str = include_str!("pages/stage.html");
const DRAW_PAGE: &str = include_str!("pages/draw.html");
const API_HELP: &str = include_str!("pages/api.txt");

fn serve(
    server: &tiny_http::Server,
    shared: &Mutex<Shared>,
    send: &Sender<Action>,
    draw: &Sender<Drawn>,
) {
    for mut request in server.incoming_requests() {
        let url = request.url().to_string();
        let (path, query) = url.split_once('?').unwrap_or((&url, ""));
        let method = request.method().clone();
        let response = match (&method, path) {
            (tiny_http::Method::Get, "/") => page(REMOTE_PAGE, "text/html; charset=utf-8"),
            (tiny_http::Method::Get, "/stage") => page(STAGE_PAGE, "text/html; charset=utf-8"),
            (tiny_http::Method::Get, "/draw") => page(DRAW_PAGE, "text/html; charset=utf-8"),
            (tiny_http::Method::Get, "/api") => page(API_HELP, "text/plain; charset=utf-8"),
            (tiny_http::Method::Get, "/api/state") => {
                let state = shared.lock().map(|s| s.state.clone()).unwrap_or_default();
                page(&state, "application/json")
            }
            (tiny_http::Method::Post | tiny_http::Method::Get, "/api/action") => {
                if !knows_pin(&request, query, shared) {
                    reply(403, "Wrong or missing PIN")
                } else {
                    let action = if method == tiny_http::Method::Get {
                        Action::from_query(query)
                    } else {
                        let mut body = String::new();
                        request
                            .as_reader()
                            .take(4096)
                            .read_to_string(&mut body)
                            .map_err(|e| e.to_string())
                            .and_then(|_| Action::from_json(&body))
                    };
                    match action {
                        Ok(action) => {
                            send.send(action).ok();
                            reply(200, "{\"ok\":true}")
                        }
                        Err(error) => reply(400, &error),
                    }
                }
            }
            (tiny_http::Method::Get, "/api/picture") => {
                if knows_pin(&request, query, shared) {
                    let seen = query.strip_prefix("seen=").and_then(|n| n.parse().ok());
                    picture(shared, seen.unwrap_or(0))
                } else {
                    reply(403, "Wrong or missing PIN")
                }
            }
            (tiny_http::Method::Post, "/api/draw") => {
                let mut body = String::new();
                let read = request
                    .as_reader()
                    .take(256 * 1024)
                    .read_to_string(&mut body);
                if !knows_pin(&request, query, shared) {
                    reply(403, "Wrong or missing PIN")
                } else if let Some(drawn) = read.ok().and_then(|_| draw::read(&body)) {
                    draw.send(drawn).ok();
                    reply(200, "{\"ok\":true}")
                } else {
                    reply(400, "Not a drawing")
                }
            }
            _ => reply(404, "Not found"),
        };
        request.respond(response).ok();
    }
}

/// Whether a request brings the PIN, or none is needed.
fn knows_pin(request: &tiny_http::Request, query: &str, shared: &Mutex<Shared>) -> bool {
    let expected = shared.lock().map(|s| s.pin.clone()).unwrap_or_default();
    let given = request
        .headers()
        .iter()
        .find(|h| h.field.equiv("X-Pin"))
        .map(|h| h.value.as_str().to_string())
        .unwrap_or_else(|| pin_in(query));
    expected.is_empty() || given.trim() == expected
}

/// The newest picture of the screens, if there is one after `seen`.
fn picture(shared: &Mutex<Shared>, seen: u64) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    let Ok(mut shared) = shared.lock() else {
        return reply(204, "");
    };
    shared.picture.asked = Some(Instant::now());
    if [0, seen].contains(&shared.picture.version) {
        return reply(204, "");
    }
    let version = shared.picture.version.to_string();
    let header = |name: &str, value: &str| {
        tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid header")
    };
    tiny_http::Response::from_data(shared.picture.file.clone())
        .with_header(header("Content-Type", "image/jpeg"))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("X-Version", &version))
}

/// The PIN in the part of a web address after the "?".
fn pin_in(query: &str) -> String {
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix("pin="))
        .unwrap_or_default()
        .to_string()
}

fn page(body: &str, kind: &str) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    let header =
        tiny_http::Header::from_bytes(&b"Content-Type"[..], kind.as_bytes()).expect("valid header");
    let no_cache = tiny_http::Header::from_bytes(&b"Cache-Control"[..], &b"no-store"[..])
        .expect("valid header");
    tiny_http::Response::from_string(body)
        .with_header(header)
        .with_header(no_cache)
}

fn reply(code: u16, body: &str) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    page(body, "text/plain; charset=utf-8").with_status_code(code)
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpStream,
        time::Duration,
    };

    use super::*;
    use lucerna_core::{
        Command, Element, Engine, Item, Presentation, PresentationId, Rect, Slide, SlideId,
    };

    fn http(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        text
    }

    fn post(port: u16, pin: Option<&str>, body: &str) -> String {
        let pin = pin.map(|p| format!("X-Pin: {p}\r\n")).unwrap_or_default();
        http(
            port,
            &format!(
                "POST /api/action HTTP/1.1\r\nHost: x\r\n{pin}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
    }

    #[test]
    fn state_has_the_live_words() {
        let slide = |id, text: &str| Slide {
            id: SlideId(id),
            elements: vec![Element::text(text, Rect::FULL)],
            stage_notes: String::new(),
            background: None,
            fill: None,
            template: None,
            cue: Default::default(),
            guides: Vec::new(),
            chords: Vec::new(),
        };
        let mut engine = Engine::new();
        engine
            .apply(Command::Load(Presentation {
                id: PresentationId(1),
                name: "Sunday".into(),
                items: vec![Item::new(1, "Song", vec![slide(1, "One"), slide(2, "Two")])],
                date: None,
                tags: Vec::new(),
                plan: None,
            }))
            .unwrap();
        engine.apply(Command::GoLive(None)).unwrap();
        let state: Value =
            serde_json::from_str(&state_json(&engine.snapshot(), &Extra::default(), 3)).unwrap();
        assert_eq!(state["live"], true);
        assert_eq!(state["current_text"], "One");
        assert_eq!(state["next_text"], "Two");
        assert_eq!(state["items"][0]["slides"][1], "Two");
        assert_eq!(state["version"], 3);
    }

    #[test]
    fn the_server_serves_state_and_guards_actions_with_the_pin() {
        let server = Server::start(0, "1234").unwrap();
        let port = server.port();
        server.publish("{\"live\":false}".into());
        let state = http(
            port,
            "GET /api/state HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
        );
        assert!(state.contains("200 OK"), "{state}");
        assert!(state.ends_with("{\"live\":false}"), "{state}");

        let refused = post(port, None, r#"{"action":"next"}"#);
        assert!(refused.contains("403"), "{refused}");
        let wrong = post(port, Some("9999"), r#"{"action":"next"}"#);
        assert!(wrong.contains("403"), "{wrong}");
        let ok = post(port, Some("1234"), r#"{"action":"next"}"#);
        assert!(ok.contains("200 OK"), "{ok}");
        let bad = post(port, Some("1234"), r#"{"action":"fly"}"#);
        assert!(bad.contains("400"), "{bad}");

        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(server.try_recv(), Some(Action::Next));
        assert_eq!(server.try_recv(), None);

        let draw = |pin: &str| {
            let body = r#"{"pen":3,"steps":[{"do":"undo"}]}"#;
            http(
                port,
                &format!(
                    "POST /api/draw HTTP/1.1\r\nHost: x\r\nX-Pin: {pin}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ),
            )
        };
        assert!(draw("9").contains("403"));
        assert_eq!(server.try_drawn(), None);
        assert!(draw("1234").contains("200 OK"));
        assert_eq!(server.try_drawn().unwrap().steps, [DrawStep::Undo]);

        let look = |seen: u64, pin: &str| {
            http(
                port,
                &format!(
                    "GET /api/picture?seen={seen} HTTP/1.1\r\nHost: x\r\nX-Pin: {pin}\r\nConnection: close\r\n\r\n"
                ),
            )
        };
        assert!(look(0, "").contains("403"));
        assert!(!server.wants_picture());
        assert!(look(0, "1234").contains("204"));
        assert!(server.wants_picture());
        server.show_picture(b"a picture".to_vec());
        assert!(look(0, "1234").ends_with("a picture"));
        assert!(look(1, "1234").contains("204"));

        let page = http(
            port,
            "GET /stage HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
        );
        assert!(page.contains("<html"), "stage page");
    }

    /// The first thing `ready` accepts, within a few seconds.
    fn soon<T>(mut ready: impl FnMut() -> Option<T>) -> T {
        for _ in 0..200 {
            if let Some(value) = ready() {
                return value;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("nothing came");
    }

    #[test]
    fn a_program_stays_connected() {
        let server = Server::start(0, "42").unwrap();
        server.publish(json!({"live": false, "items": [1]}).to_string());
        let port = server.socket_port().expect("a WebSocket");
        let (mut socket, _) =
            tungstenite::connect(format!("ws://127.0.0.1:{port}/?pin=42")).unwrap();
        let mut hear = || -> Value {
            let message = socket.read().unwrap();
            serde_json::from_str(message.to_text().unwrap()).unwrap()
        };
        assert_eq!(hear()["items"][0], 1);
        server.publish(json!({"live": true, "items": [1]}).to_string());
        let news = hear();
        assert_eq!(news["live"], true);
        assert!(news.get("items").is_none(), "the same items again");
        socket
            .send(tungstenite::Message::text(
                r#"{"action":"run_action","which":"Go"}"#,
            ))
            .unwrap();
        assert_eq!(
            soon(|| server.try_recv()),
            Action::RunAction(Which::Name("Go".into()))
        );
        socket
            .send(tungstenite::Message::text(r#"{"action":"next","pin":"1"}"#))
            .unwrap();
        let _ = socket.read().unwrap();
        let refused = socket.read().unwrap();
        assert!(refused.to_text().unwrap().contains("PIN"));
        assert!(server.try_recv().is_none());
    }

    #[test]
    fn osc_and_plain_addresses_do_things() {
        let mut server = Server::start(0, "42").unwrap();
        server.set_osc(true).unwrap();
        let port = server.osc_port().unwrap();
        let message = rosc::encoder::encode(&rosc::OscPacket::Message(rosc::OscMessage {
            addr: "/lucerna/black".into(),
            args: vec![rosc::OscType::Int(1)],
        }))
        .unwrap();
        UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .send_to(&message, ("127.0.0.1", port))
            .unwrap();
        assert_eq!(soon(|| server.try_recv()), Action::Black(true));

        let get = |query: &str| {
            http(
                server.port(),
                &format!(
                    "GET /api/action?{query} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
                ),
            )
        };
        assert!(get("pin=42&action=next").contains("200 OK"));
        assert_eq!(server.try_recv(), Some(Action::Next));
        assert!(get("action=next").contains("403"));
    }

    #[test]
    fn the_address_shown_is_on_the_local_network() {
        let ip = |s: &str| s.parse::<Ipv4Addr>().unwrap();
        let on = |list: &[(&str, &str)]| -> Vec<(String, Ipv4Addr)> {
            list.iter().map(|(n, a)| (n.to_string(), ip(a))).collect()
        };
        let wifi = Some(ip("192.168.1.20"));
        let all = on(&[
            ("Tailscale", "100.90.1.2"),
            ("vEthernet (WSL)", "172.28.0.1"),
            ("Wi-Fi", "192.168.1.20"),
        ]);
        assert_eq!(best(wifi, &all), wifi);
        // Everything goes through the VPN.
        assert_eq!(best(Some(ip("100.90.1.2")), &all), wifi);
        // Without a network at all, and with only an unusual one.
        assert_eq!(best(None, &on(&[("lo", "127.0.0.1")])), None);
        let public = Some(ip("203.0.113.5"));
        assert_eq!(best(public, &on(&[("Ethernet", "203.0.113.5")])), public);
    }
}
