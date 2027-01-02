//! The way to Planning Center: signing in through the browser, keeping the
//! permission in the computer's own safe place for passwords, and asking
//! for plans. Everything here waits for the network, so it runs in the
//! background.

use crate::language::{t, tf};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

const HOME: &str = "https://api.planningcenteronline.com";

/// Lucerna's own number at Planning Center. It isn't a secret: programs
/// that run on people's computers have none, and prove with a new code
/// each time (PKCE) that the one who asked is the one who gets the answer.
const CLIENT: &str = "c140a52fb85eb40e6f811087e992c457078c4f2b6b1f861b3edb58656efa766c";

/// Where the browser brings the answer. Planning Center knows this address
/// letter for letter.
const BACK: &str = "http://localhost:47391/planning-center";
const PORT: u16 = 47391;

/// What Lucerna calls itself there. They want a way to find who it is.
const AGENT: &str = "Lucerna Presenter (https://github.com/nilber79/lucerna-presenter)";

/// How long to wait for someone to sign in.
const PATIENCE: Duration = Duration::from_secs(10 * 60);

/// Where Planning Center is. Builds for development can ask a stand-in.
fn home() -> String {
    #[cfg(debug_assertions)]
    if let Ok(other) = std::env::var("LUCERNA_PLANNING_CENTER") {
        return other;
    }
    HOME.into()
}

fn client() -> String {
    #[cfg(debug_assertions)]
    if std::env::var_os("LUCERNA_PLANNING_CENTER").is_some() {
        return "test".into();
    }
    CLIENT.into()
}

/// Whether this build can sign in at all.
pub(crate) fn is_ready() -> bool {
    !client().is_empty()
}

/// The name the permission is kept under in the computer's safe place.
pub(crate) const KEPT_AS: &str = HOME;

/// The permission to read plans.
#[derive(Clone, Serialize, Deserialize)]
struct Access {
    access: String,
    refresh: String,
    /// When `access` ends, in seconds since 1970.
    until: u64,
}

/// Asks Planning Center, with the permission it has.
#[derive(Clone, Default)]
pub(crate) struct Client {
    access: Arc<Mutex<Option<Access>>>,
    /// Held while it is renewed: what renews it works only once, so two
    /// questions at the same time must not both use it.
    renewing: Arc<Mutex<()>>,
    /// The permission is another one than what is kept.
    changed: Arc<AtomicBool>,
}

/// Ends the wait for the browser.
#[derive(Clone, Default)]
pub(crate) struct Stop(Arc<AtomicBool>);

impl Stop {
    pub(crate) fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| d.as_secs())
}

/// Letters nobody can guess, for codes that are used once.
fn random() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Base64 as addresses can hold it, without the `=` at the end.
fn base64_url(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let all = three
            .iter()
            .enumerate()
            .fold(0u32, |all, (i, b)| all | u32::from(*b) << (16 - 8 * i));
        for i in 0..=three.len() {
            out.push(char::from(LETTERS[(all >> (18 - 6 * i) & 63) as usize]));
        }
    }
    out
}

/// `text` as part of an address.
fn escaped(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn no_answer() -> String {
    t("No answer. Check the internet connection.").into()
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// Signing in, begun: the page to open, and the wait for its answer.
pub(crate) struct SignIn {
    pub(crate) page: String,
    ears: Vec<TcpListener>,
    code: String,
    state: String,
}

/// Gets ready for the answer of the browser and makes the page to open.
pub(crate) fn begin() -> Result<SignIn, String> {
    // The browser may take "localhost" for either.
    let ears: Vec<TcpListener> = ["127.0.0.1", "::1"]
        .iter()
        .filter_map(|at| TcpListener::bind((*at, PORT)).ok())
        .filter(|ear| ear.set_nonblocking(true).is_ok())
        .collect();
    if ears.is_empty() {
        return Err(t(
            "Another program on this computer is in the way. Close the other Lucerna, if there \
             is one, or start this computer again.",
        )
        .into());
    }
    let (code, state) = (random()?, random()?);
    let challenge = base64_url(&Sha256::digest(code.as_bytes()));
    let page = format!(
        "{}/oauth/authorize?client_id={}&redirect_uri={}&response_type=code&scope=services\
         &state={state}&code_challenge={challenge}&code_challenge_method=S256",
        home(),
        escaped(&client()),
        escaped(BACK),
    );
    Ok(SignIn {
        page,
        ears,
        code,
        state,
    })
}

/// What the browser brought: the code, or that nobody allowed it.
fn brought(line: &str, state: &str) -> Option<Result<String, String>> {
    let address = line.strip_prefix("GET ")?.split(' ').next()?;
    let (path, query) = address.split_once('?')?;
    if path != "/planning-center" {
        return None;
    }
    let value = |name: &str| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.to_string())
    };
    // Someone else's page can call this address too.
    if value("state").as_deref() != Some(state) {
        return None;
    }
    Some(match value("code") {
        Some(code) if !code.is_empty() => Ok(code),
        _ => Err(t("Lucerna wasn\u{2019}t allowed to read your plans.").into()),
    })
}

/// The first line of what `stream` asks.
fn first_line(stream: &mut TcpStream) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut asked = Vec::new();
    let mut piece = [0; 1024];
    while asked.len() < 16 * 1024 && !asked.contains(&b'\n') {
        match stream.read(&mut piece).ok()? {
            0 => break,
            n => asked.extend(&piece[..n]),
        }
    }
    let asked = String::from_utf8_lossy(&asked).into_owned();
    asked.lines().next().map(str::to_string)
}

/// The page the browser ends on.
fn say(stream: &mut TcpStream, title: &str, words: &str) {
    let page = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Lucerna Presenter</title></head>\
         <body style=\"font-family:system-ui,sans-serif;background:#0b1a2b;color:#f4f1ea;\
         display:grid;place-items:center;height:100vh;margin:0\"><div style=\"text-align:center\">\
         <h1>{title}</h1><p>{words}</p></div></body></html>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{page}",
        page.len()
    );
}

impl SignIn {
    /// Waits until someone has signed in in the browser. The error is what
    /// to tell the operator; empty if they stopped it.
    pub(crate) fn wait(self, client: &Client, stop: &Stop) -> Result<(), String> {
        let end = Instant::now() + PATIENCE;
        let code = 'wait: loop {
            if stop.0.load(Ordering::Relaxed) {
                return Err(String::new());
            }
            if Instant::now() > end {
                return Err(t("Nobody signed in. Try again.").into());
            }
            for ear in &self.ears {
                let Ok((mut stream, _)) = ear.accept() else {
                    continue;
                };
                let line = first_line(&mut stream).unwrap_or_default();
                match brought(&line, &self.state) {
                    Some(Ok(code)) => {
                        say(
                            &mut stream,
                            t("Lucerna is connected"),
                            t("You can close this page and go back to Lucerna."),
                        );
                        break 'wait code;
                    }
                    Some(Err(why)) => {
                        say(&mut stream, t("Not connected"), &why);
                        return Err(why);
                    }
                    None => {
                        let _ = stream
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(150));
        };
        client.get_access(&[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("code_verifier", &self.code),
            ("redirect_uri", BACK),
        ])
    }
}

impl Client {
    fn lock(&self) -> MutexGuard<'_, Option<Access>> {
        self.access.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether there is a permission, though it may have ended.
    pub(crate) fn has_access(&self) -> bool {
        self.lock().is_some()
    }

    /// Takes the permission that was kept.
    pub(crate) fn take(&self, kept: &[u8]) {
        *self.lock() = serde_json::from_slice(kept).ok();
    }

    /// What to keep, if it changed: the permission, or nothing any more.
    pub(crate) fn to_keep(&self) -> Option<Option<Vec<u8>>> {
        self.changed.swap(false, Ordering::Relaxed).then(|| {
            let access = self.lock();
            access.as_ref().and_then(|a| serde_json::to_vec(a).ok())
        })
    }

    fn set(&self, access: Option<Access>) {
        *self.lock() = access;
        self.changed.store(true, Ordering::Relaxed);
    }

    /// Gets a permission for `with`: a code from signing in, or the one
    /// that renews it.
    fn get_access(&self, with: &[(&str, &str)]) -> Result<(), String> {
        let id = client();
        let form = with.iter().copied().chain([("client_id", id.as_str())]);
        let mut answer = agent()
            .post(format!("{}/oauth/token", home()))
            .header("User-Agent", AGENT)
            .send_form(form)
            .map_err(|_| no_answer())?;
        let status = answer.status().as_u16();
        let read = answer.body_mut().read_to_string().unwrap_or_default();
        let read: Value = serde_json::from_str(&read).unwrap_or_default();
        match (status, read["access_token"].as_str()) {
            (200..300, Some(access)) => {
                let refresh = read["refresh_token"].as_str().unwrap_or_default();
                let long = read["expires_in"].as_u64().unwrap_or(7200);
                self.set(Some(Access {
                    access: access.into(),
                    refresh: refresh.into(),
                    until: now() + long,
                }));
                Ok(())
            }
            (400 | 401, _) => {
                eprintln!("Planning Center: {}", read["error"]);
                self.set(None);
                Err(signed_out())
            }
            _ => Err(no_answer()),
        }
    }

    /// The words to show that Lucerna may ask, renewed if they ended.
    fn pass(&self) -> Result<String, String> {
        let _only_one = self.renewing.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(access) = self.lock().clone() else {
            return Err(signed_out());
        };
        if access.until > now() + 60 {
            return Ok(access.access);
        }
        self.get_access(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &access.refresh),
        ])?;
        let access = self.lock();
        access
            .as_ref()
            .map(|a| a.access.clone())
            .ok_or_else(signed_out)
    }

    /// The answer at `address`: a path, or a whole address of theirs.
    /// `post` is for the few that want to be asked that way.
    pub(crate) fn ask(
        &self,
        address: &str,
        query: &[(&str, &str)],
        post: bool,
    ) -> Result<String, String> {
        let home = home();
        let address = match address.strip_prefix('/') {
            Some(path) => format!("{home}/{path}"),
            // The permission goes to nobody else.
            None if address.starts_with(&format!("{home}/")) => address.to_string(),
            None => return Err(t("The answer can\u{2019}t be read.").into()),
        };
        let mut tries = 0;
        loop {
            tries += 1;
            let pass = format!("Bearer {}", self.pass()?);
            let sent = if post {
                agent()
                    .post(&address)
                    .header("User-Agent", AGENT)
                    .header("Authorization", &pass)
                    .send_empty()
            } else {
                let mut request = agent()
                    .get(&address)
                    .header("User-Agent", AGENT)
                    .header("Authorization", &pass);
                for (name, value) in query {
                    request = request.query(*name, *value);
                }
                request.call()
            };
            let mut answer = sent.map_err(|_| no_answer())?;
            match answer.status().as_u16() {
                200..300 => {
                    return answer
                        .body_mut()
                        .read_to_string()
                        .map_err(|_| t("The answer broke off. Try again.").into());
                }
                // Too many questions at once: they say how long to wait.
                429 if tries < 4 => {
                    let wait = answer.headers().get("Retry-After");
                    let wait = wait.and_then(|w| w.to_str().ok()?.parse().ok());
                    std::thread::sleep(Duration::from_secs(wait.unwrap_or(5).clamp(1, 30)));
                }
                // It ended early: one more try with a new one.
                401 if tries == 1 => {
                    // Unless another question has renewed it meanwhile.
                    if let Some(access) = self.lock().as_mut()
                        && pass.ends_with(&access.access)
                    {
                        access.until = 0;
                    }
                }
                401 => {
                    self.set(None);
                    return Err(signed_out());
                }
                403 => {
                    return Err(t(
                        "You are signed in, but this account can\u{2019}t see Services, the part \
                         of Planning Center with the plans. Sign in with one that can, or have \
                         someone give this account access there.",
                    )
                    .into());
                }
                404 => {
                    return Err(t(
                        "Planning Center doesn\u{2019}t show this to you. Someone who may see it \
                         has to sign in, or give you the permission there.",
                    )
                    .into());
                }
                other => {
                    let why = tf("Planning Center answered with error {other}.", &[&other]);
                    return Err(why);
                }
            }
        }
    }

    /// The name of the church, as a check that all is well.
    pub(crate) fn church(&self) -> Result<String, String> {
        let answer = self.ask("/services/v2", &[], false)?;
        let read: Value = serde_json::from_str(&answer).unwrap_or_default();
        let name = &read["data"]["attributes"]["name"];
        Ok(name.as_str().unwrap_or("Planning Center").to_string())
    }

    /// Gives the permission back.
    pub(crate) fn sign_out(&self) {
        let access = self.lock().take();
        self.changed.store(true, Ordering::Relaxed);
        let Some(access) = access else { return };
        let form = [
            ("token", access.refresh.as_str()),
            ("token_type_hint", "refresh_token"),
            ("client_id", &client()),
        ];
        // If nobody answers, it ends by itself after a while.
        let _ = agent()
            .post(format!("{}/oauth/revoke", home()))
            .header("User-Agent", AGENT)
            .send_form(form);
    }
}

fn signed_out() -> String {
    t("Lucerna isn\u{2019}t connected to Planning Center any more. Connect it again.").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_is_as_the_standard_has_it() {
        // The example in RFC 7636, appendix B.
        let code = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = base64_url(&Sha256::digest(code.as_bytes()));
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(base64_url(b"a"), "YQ");
        assert_eq!(random().unwrap().len(), 64);
    }

    #[test]
    fn only_the_answer_to_our_own_question_counts() {
        let line = |q: &str| format!("GET /planning-center?{q} HTTP/1.1");
        assert_eq!(
            brought(&line("code=abc&state=s1"), "s1"),
            Some(Ok("abc".into()))
        );
        assert_eq!(brought(&line("code=abc&state=other"), "s1"), None);
        assert!(matches!(
            brought(&line("error=access_denied&state=s1"), "s1"),
            Some(Err(_))
        ));
        assert_eq!(brought("GET /favicon.ico HTTP/1.1", "s1"), None);
    }

    #[test]
    fn the_permission_goes_to_planning_center_only() {
        let client = Client::default();
        client.take(br#"{"access":"a","refresh":"r","until":99999999999}"#);
        assert!(client.has_access());
        for other in [
            "https://example.com/x",
            "https://api.planningcenteronline.com.evil/x",
        ] {
            assert!(client.ask(other, &[], false).is_err());
        }
        assert_eq!(client.to_keep(), None);
    }

    #[test]
    fn addresses_are_escaped() {
        assert_eq!(escaped("http://a b"), "http%3A%2F%2Fa%20b");
    }
}
