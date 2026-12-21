//! Browser access to a running show, over the local network:
//!
//! - `/` is a remote for a phone or tablet: the run of show, the slides,
//!   next and previous, clear and black.
//! - `/stage` is a stage screen for any browser: current and next words,
//!   and a clock.
//! - `/api/state` gives the show's state as JSON, and `/api/action` takes
//!   commands, for other programs (a Stream Deck, Companion, a script).
//!
//! Reading needs nothing; anything that changes the show needs the PIN the
//! operator sees, so a phone on the church Wi-Fi can't take over by
//! accident. The server runs on its own thread and never touches the show
//! directly: actions go to the app through a channel, and the app publishes
//! the state after every change.

use std::{
    io::Read,
    net::{SocketAddr, UdpSocket},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender, channel},
    },
    thread::JoinHandle,
};

use lucerna_core::{Cursor, LiveSnapshot, fill, layout::slide_text};
use serde_json::{Value, json};

/// The port Lucerna listens on unless the operator picks another.
pub const DEFAULT_PORT: u16 = 7380;

/// Something a browser or program asked the show to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// The next slide (going live at the first one if nothing is live).
    Next,
    /// The previous slide.
    Previous,
    /// A slide of an item, both counted from 0.
    GoTo {
        /// The item in the run of show.
        item: usize,
        /// The slide in the item.
        slide: usize,
    },
    /// Take the slide's words off the screens.
    ClearSlide,
    /// Clear the background layer.
    ClearBackground,
    /// Clear every layer.
    ClearAll,
    /// Take timers off the audience's screens.
    ClearTimers,
    /// Turn black on or off.
    Black(bool),
    /// Set a variable (name, value).
    SetVariable(String, String),
}

impl Action {
    /// Reads an action from JSON such as `{"action": "next"}`,
    /// `{"action": "goto", "item": 2, "slide": 0}` or
    /// `{"action": "black", "on": true}`.
    pub fn from_json(text: &str) -> Result<Action, String> {
        let value: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
        let name = value
            .get("action")
            .and_then(Value::as_str)
            .ok_or("missing \"action\"")?;
        let number = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_u64)
                .map(|n| n as usize)
                .ok_or(format!("\"{name}\" needs a number \"{key}\""))
        };
        Ok(match name {
            "next" => Action::Next,
            "previous" => Action::Previous,
            "goto" => Action::GoTo {
                item: number("item")?,
                slide: number("slide")?,
            },
            "clear_slide" => Action::ClearSlide,
            "clear_background" => Action::ClearBackground,
            "clear_all" => Action::ClearAll,
            "clear_timers" => Action::ClearTimers,
            "black" => Action::Black(
                value
                    .get("on")
                    .and_then(Value::as_bool)
                    .ok_or("\"black\" needs \"on\": true or false")?,
            ),
            "set_variable" => {
                let text = |key: &str| {
                    value
                        .get(key)
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .ok_or(format!("\"set_variable\" needs a text \"{key}\""))
                };
                Action::SetVariable(text("name")?, text("value")?)
            }
            other => return Err(format!("unknown action \"{other}\"")),
        })
    }
}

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
}

/// The show's state as JSON, for `/api/state` and the pages.
pub fn state_json(snapshot: &LiveSnapshot, extra: &Extra, version: u64) -> String {
    let presentation = snapshot.presentation.as_deref();
    let slide_at = |cursor: Option<Cursor>| {
        let (p, c) = (presentation?, cursor?);
        p.slide(c.item, c.slide)
    };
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
        .cursor
        .map(|c| json!({"item": c.item, "slide": c.slide}));
    let next = snapshot
        .next_cursor()
        .map(|c| json!({"item": c.item, "slide": c.slide}));
    json!({
        "version": version,
        "live": snapshot.is_live(),
        "black": snapshot.blanked,
        "slide_cleared": snapshot.slide_cleared,
        "cursor": cursor,
        "next": next,
        "current_text": fill(&slide_at(snapshot.cursor).map(|s| slide_text(s, None)).unwrap_or_default(), &snapshot.variables),
        "next_text": fill(&slide_at(snapshot.next_cursor()).map(|s| slide_text(s, None)).unwrap_or_default(), &snapshot.variables),
        "notes": slide_at(snapshot.cursor).map(|s| s.stage_notes.clone()).unwrap_or_default(),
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
    })
    .to_string()
}

/// The addresses other devices on the network can use to reach this
/// computer on `port`, best guess first.
pub fn addresses(port: u16) -> Vec<String> {
    // Connecting a UDP socket sends nothing; it only makes the system pick
    // the network interface it would use, which is the one to show.
    let lan = UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("192.0.2.1:9").map(|_| s))
        .and_then(|s| s.local_addr())
        .ok()
        .map(|a| a.ip())
        .filter(|ip| !ip.is_loopback() && !ip.is_unspecified());
    let mut list = Vec::new();
    if let Some(ip) = lan {
        list.push(format!("http://{ip}:{port}"));
    }
    list.push(format!("http://localhost:{port}"));
    list
}

struct Shared {
    state: String,
    pin: String,
}

/// The running server. Dropping it stops it.
pub struct Server {
    server: Arc<tiny_http::Server>,
    shared: Arc<Mutex<Shared>>,
    actions: Receiver<Action>,
    port: u16,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    /// Starts listening on every network interface at `port` (0 picks a
    /// free one). `pin` guards actions.
    pub fn start(port: u16, pin: &str) -> Result<Server, String> {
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
            pin: pin.to_string(),
        }));
        let (send, actions) = channel();
        let thread = {
            let server = server.clone();
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("lucerna-remote".into())
                .spawn(move || serve(&server, &shared, &send))
                .map_err(|e| e.to_string())?
        };
        Ok(Server {
            server,
            shared,
            actions,
            port,
            thread: Some(thread),
        })
    }

    /// The port it listens on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Replaces the state browsers see.
    pub fn publish(&self, state: String) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.state = state;
        }
    }

    /// Changes the PIN.
    pub fn set_pin(&self, pin: &str) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.pin = pin.to_string();
        }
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
const API_HELP: &str = include_str!("pages/api.txt");

fn serve(server: &tiny_http::Server, shared: &Mutex<Shared>, send: &Sender<Action>) {
    for mut request in server.incoming_requests() {
        let url = request.url().to_string();
        let (path, query) = url.split_once('?').unwrap_or((&url, ""));
        let method = request.method().clone();
        let response = match (&method, path) {
            (tiny_http::Method::Get, "/") => page(REMOTE_PAGE, "text/html; charset=utf-8"),
            (tiny_http::Method::Get, "/stage") => page(STAGE_PAGE, "text/html; charset=utf-8"),
            (tiny_http::Method::Get, "/api") => page(API_HELP, "text/plain; charset=utf-8"),
            (tiny_http::Method::Get, "/api/state") => {
                let state = shared.lock().map(|s| s.state.clone()).unwrap_or_default();
                page(&state, "application/json")
            }
            (tiny_http::Method::Post, "/api/action") => {
                let expected = shared.lock().map(|s| s.pin.clone()).unwrap_or_default();
                let given = request
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("X-Pin"))
                    .map(|h| h.value.as_str().to_string())
                    .or_else(|| {
                        query
                            .split('&')
                            .find_map(|kv| kv.strip_prefix("pin=").map(str::to_string))
                    })
                    .unwrap_or_default();
                if !expected.is_empty() && given.trim() != expected {
                    reply(403, "Wrong or missing PIN")
                } else {
                    let mut body = String::new();
                    let read = request.as_reader().take(4096).read_to_string(&mut body);
                    match read
                        .map_err(|e| e.to_string())
                        .and_then(|_| Action::from_json(&body))
                    {
                        Ok(action) => {
                            send.send(action).ok();
                            reply(200, "{\"ok\":true}")
                        }
                        Err(error) => reply(400, &error),
                    }
                }
            }
            _ => reply(404, "Not found"),
        };
        request.respond(response).ok();
    }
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
    fn actions_read_from_json() {
        assert_eq!(Action::from_json(r#"{"action":"next"}"#), Ok(Action::Next));
        assert_eq!(
            Action::from_json(r#"{"action":"goto","item":2,"slide":1}"#),
            Ok(Action::GoTo { item: 2, slide: 1 })
        );
        assert_eq!(
            Action::from_json(r#"{"action":"black","on":true}"#),
            Ok(Action::Black(true))
        );
        assert!(Action::from_json(r#"{"action":"goto","item":2}"#).is_err());
        assert!(Action::from_json(r#"{"action":"explode"}"#).is_err());
        assert!(Action::from_json("nope").is_err());
    }

    #[test]
    fn state_has_the_live_words() {
        let slide = |id, text: &str| Slide {
            id: SlideId(id),
            elements: vec![Element::Text {
                text: text.into(),
                bounds: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                },
            }],
            stage_notes: String::new(),
            background: None,
        };
        let mut engine = Engine::new();
        engine
            .apply(Command::Load(Presentation {
                id: PresentationId(1),
                name: "Sunday".into(),
                items: vec![Item::new(1, "Song", vec![slide(1, "One"), slide(2, "Two")])],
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

        let page = http(
            port,
            "GET /stage HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
        );
        assert!(page.contains("<html"), "stage page");
    }
}
