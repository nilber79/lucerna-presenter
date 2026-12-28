//! The page the people in the room open on their phones, to ask something
//! or to vote. It is a server of its own, on another port than the remote,
//! so nobody who scans the code in the room gets to see the operator's
//! pages. It only takes words and votes; the app decides what becomes of
//! them.

use std::{
    collections::HashMap,
    io::Read,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender, channel},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::{page, reply};

/// The port it listens on.
pub const AUDIENCE_PORT: u16 = 7383;

/// The most letters a question can have.
pub const LONGEST_QUESTION: usize = 280;
/// And a name.
pub const LONGEST_NAME: usize = 40;

/// How long someone waits before asking again.
const AGAIN: Duration = Duration::from_secs(8);
/// How many questions are taken in a second, from everyone together.
const AT_ONCE: usize = 30;

const PAGE: &str = include_str!("pages/audience.html");

/// Something a phone sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FromPhone {
    /// A question, and who asks, if they said so.
    Question {
        /// The words as they were typed.
        text: String,
        /// The name as it was typed.
        by: String,
    },
    /// Picks on a poll. A later vote from the same phone takes the place of
    /// the one before.
    Vote {
        /// The poll's id.
        poll: u32,
        /// Something only this phone sends.
        phone: String,
        /// The places of the answers.
        picks: Vec<usize>,
    },
}

/// What the page offers now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Offer {
    /// The heading, such as the church's name.
    pub title: String,
    /// Whether questions are taken.
    pub asks: bool,
    /// Whether it asks for a name.
    pub names: bool,
    /// The poll that is open.
    pub poll: Option<OpenPoll>,
    /// The page's words in the operator's language, by the English ones.
    pub words: Vec<(&'static str, String)>,
    /// The language's code ("en").
    pub language: String,
}

/// A poll that can be voted on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OpenPoll {
    /// Its id.
    pub id: u32,
    /// How often its votes were cleared; phones then forget theirs.
    pub round: u32,
    /// What is asked.
    pub question: String,
    /// The answers, with their places.
    pub answers: Vec<(usize, String)>,
    /// Whether more than one can be picked.
    pub several: bool,
}

impl Offer {
    fn json(&self) -> String {
        let poll = self.poll.as_ref().map(|p| {
            json!({
                "id": p.id,
                "round": p.round,
                "question": p.question,
                "several": p.several,
                "answers": p
                    .answers
                    .iter()
                    .map(|(at, text)| json!({"at": at, "text": text}))
                    .collect::<Vec<_>>(),
            })
        });
        let words: serde_json::Map<String, Value> = self
            .words
            .iter()
            .map(|(english, said)| (english.to_string(), said.clone().into()))
            .collect();
        json!({
            "title": self.title,
            "asks": self.asks,
            "names": self.names,
            "poll": poll,
            "words": words,
            "language": self.language,
            "longest": LONGEST_QUESTION,
        })
        .to_string()
    }
}

/// The running server. Dropping it stops it.
pub struct AudienceServer {
    server: Arc<tiny_http::Server>,
    offer: Arc<Mutex<(String, bool)>>,
    came: Receiver<FromPhone>,
    port: u16,
    thread: Option<JoinHandle<()>>,
}

impl AudienceServer {
    /// Starts listening on every network interface at `port` (0 picks a
    /// free one).
    pub fn start(port: u16) -> Result<Self, String> {
        let server = tiny_http::Server::http(("0.0.0.0", port))
            .map_err(|e| format!("could not listen on port {port}: {e}"))?;
        let port = server.server_addr().to_ip().map_or(port, |a| a.port());
        let server = Arc::new(server);
        let offer = Arc::new(Mutex::new((Offer::default().json(), false)));
        let (send, came) = channel();
        let thread = {
            let (server, offer) = (server.clone(), offer.clone());
            std::thread::Builder::new()
                .name("lucerna-audience".into())
                .spawn(move || serve(&server, &offer, &send))
                .map_err(|e| e.to_string())?
        };
        Ok(Self {
            server,
            offer,
            came,
            port,
            thread: Some(thread),
        })
    }

    /// The port it listens on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Changes what the page offers.
    pub fn offer(&self, offer: &Offer) {
        if let Ok(mut now) = self.offer.lock() {
            *now = (offer.json(), offer.asks);
        }
    }

    /// The next thing a phone sent, if any.
    pub fn try_recv(&self) -> Option<FromPhone> {
        self.came.try_recv().ok()
    }
}

impl Drop for AudienceServer {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}

/// Keeps one phone, or a crowd of them, from flooding the list.
#[derive(Default)]
struct Pace {
    asked: HashMap<String, Instant>,
    second: Option<(Instant, usize)>,
}

impl Pace {
    fn may_ask(&mut self, phone: &str, now: Instant) -> bool {
        self.asked.retain(|_, at| now - *at < AGAIN);
        let (since, count) = match self.second {
            Some((since, count)) if now - since < Duration::from_secs(1) => (since, count),
            _ => (now, 0),
        };
        if count >= AT_ONCE || self.asked.contains_key(phone) {
            return false;
        }
        self.second = Some((since, count + 1));
        self.asked.insert(phone.to_string(), now);
        true
    }
}

fn serve(server: &tiny_http::Server, offer: &Mutex<(String, bool)>, send: &Sender<FromPhone>) {
    let mut pace = Pace::default();
    for mut request in server.incoming_requests() {
        let path = request.url().split('?').next().unwrap_or_default();
        let path = path.to_string();
        let post = *request.method() == tiny_http::Method::Post;
        let (state, asks) = offer.lock().map(|o| o.clone()).unwrap_or_default();
        // Pages of other sites can't send this one without being asked.
        let ours = request.headers().iter().any(|h| h.field.equiv("X-Lucerna"));
        let response = match (post, path.as_str()) {
            (false, "/") => page(PAGE, "text/html; charset=utf-8"),
            (false, "/now") => page(&state, "application/json"),
            (true, "/send") if ours => {
                let mut body = String::new();
                let read = request.as_reader().take(4096).read_to_string(&mut body);
                match read.ok().and_then(|_| understood(&body)) {
                    None => reply(400, "Not understood"),
                    Some((_, FromPhone::Question { .. })) if !asks => reply(403, "closed"),
                    Some((phone, FromPhone::Question { .. }))
                        if !pace.may_ask(&phone, Instant::now()) =>
                    {
                        reply(429, "wait")
                    }
                    Some((_, sent)) => {
                        send.send(sent).ok();
                        reply(200, "ok")
                    }
                }
            }
            _ => reply(404, "Not found"),
        };
        request.respond(response).ok();
    }
}

/// Reads what a phone sent, and which phone it is.
fn understood(body: &str) -> Option<(String, FromPhone)> {
    let sent: Value = serde_json::from_str(body).ok()?;
    let text = |name: &str| sent[name].as_str().unwrap_or_default().trim().to_string();
    let phone: String = text("phone").chars().take(40).collect();
    if phone.is_empty() {
        return None;
    }
    if let Some(poll) = sent["poll"].as_u64() {
        let picks = sent["picks"].as_array()?;
        let picks = picks.iter().filter_map(Value::as_u64).take(16);
        let vote = FromPhone::Vote {
            poll: poll as u32,
            phone: phone.clone(),
            picks: picks.map(|at| at as usize).collect(),
        };
        return Some((phone, vote));
    }
    let question = FromPhone::Question {
        text: text("text"),
        by: text("by"),
    };
    (!text("text").is_empty()).then_some((phone, question))
}

#[cfg(test)]
mod tests {
    use std::{io::Write, net::TcpStream};

    use super::*;

    fn send(port: u16, path: &str, body: Option<&str>) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let request = match body {
            None => format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"),
            Some(body) => format!(
                "POST {path} HTTP/1.1\r\nHost: x\r\nX-Lucerna: 1\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            ),
        };
        stream.write_all(request.as_bytes()).unwrap();
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        text
    }

    #[test]
    fn phones_ask_and_vote_and_see_nothing_else() {
        let server = AudienceServer::start(0).unwrap();
        let port = server.port();
        assert!(send(port, "/", None).contains("<!DOCTYPE html>"));
        for closed in ["/stage", "/api/state", "/api/action?do=next"] {
            assert!(send(port, closed, None).starts_with("HTTP/1.1 404"));
        }
        let ask = r#"{"phone":"a1","text":" Why? ","by":"Kim"}"#;
        assert!(send(port, "/send", Some(ask)).starts_with("HTTP/1.1 403"));
        server.offer(&Offer {
            asks: true,
            poll: Some(OpenPoll {
                id: 4,
                round: 0,
                question: "Tea?".into(),
                answers: vec![(0, "Yes".into()), (2, "No".into())],
                several: false,
            }),
            ..Offer::default()
        });
        assert!(send(port, "/now", None).contains(r#""question":"Tea?""#));
        assert!(send(port, "/send", Some(ask)).ends_with("ok"));
        // The same phone right after has to wait; another doesn't.
        assert!(send(port, "/send", Some(ask)).starts_with("HTTP/1.1 429"));
        let vote = r#"{"phone":"a1","poll":4,"picks":[2]}"#;
        assert!(send(port, "/send", Some(vote)).ends_with("ok"));
        assert!(send(port, "/send", Some("{}")).starts_with("HTTP/1.1 400"));
        let question = FromPhone::Question {
            text: "Why?".into(),
            by: "Kim".into(),
        };
        assert_eq!(server.try_recv(), Some(question));
        let vote = FromPhone::Vote {
            poll: 4,
            phone: "a1".into(),
            picks: vec![2],
        };
        assert_eq!(server.try_recv(), Some(vote));
        assert_eq!(server.try_recv(), None);
    }

    #[test]
    fn a_crowd_cannot_flood_the_list() {
        let mut pace = Pace::default();
        let now = Instant::now();
        let taken = (0..100).filter(|n| pace.may_ask(&n.to_string(), now));
        assert_eq!(taken.count(), AT_ONCE);
        assert!(pace.may_ask("later", now + Duration::from_secs(1)));
        assert!(!pace.may_ask("later", now + Duration::from_secs(3)));
        assert!(pace.may_ask("later", now + Duration::from_secs(9)));
    }
}
