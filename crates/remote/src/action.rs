//! What browsers and other programs can ask of the show, however they ask:
//! JSON, a web address, or OSC.

use serde_json::Value;

/// Something of the operator's, by its id or its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Which {
    /// By id.
    Id(u32),
    /// By name; upper and lower case are the same.
    Name(String),
}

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
    /// Run one of the operator's actions.
    RunAction(Which),
    /// Start a timer from the beginning.
    StartTimer(Which),
    /// Pause a timer, or let it go on.
    PauseTimer(Which),
    /// Set a timer back.
    ResetTimer(Which),
    /// Show a timer over the slides, or take it off.
    TimerOnScreen(Which, bool),
    /// Play a playlist.
    PlayPlaylist(Which),
    /// Stop the music.
    StopMusic,
    /// Show a message over the slides.
    ShowMessage(Which),
    /// Show a Bible passage, by its reference.
    ShowPassage(String),
    /// Take the messages off.
    HideMessages,
    /// Show an overlay, or take it off.
    Overlay(Which, bool),
    /// Take the overlays off.
    HideOverlays,
    /// Use a look of the outputs.
    UseLook(Which),
    /// Turn an output on or off.
    Output(Which, bool),
    /// Send a command to other equipment.
    SendCommand(Which),
    /// Turn a TV or projector on or off.
    Tv(Which, bool),
    /// Put a TV or projector on an HDMI input, from 1.
    TvInput(Which, u8),
    /// Mute a strip ("video", "music", "web" or "main"), or not.
    Mute(String, bool),
    /// Set a strip's fader, in dB; -60 is silent.
    Fader(String, i32),
}

/// The names of an action's values, in the order OSC gives them.
fn values_of(action: &str) -> &'static [&'static str] {
    match action {
        "goto" => &["item", "slide"],
        "black" => &["on"],
        "set_variable" => &["name", "value"],
        "show_passage" => &["reference"],
        "timer_on_screen" | "output" | "overlay" | "tv" => &["which", "on"],
        "tv_input" => &["which", "input"],
        "mute" => &["strip", "on"],
        "fader" => &["strip", "db"],
        "run_action" | "start_timer" | "pause_timer" | "reset_timer" | "play_playlist"
        | "show_message" | "use_look" | "send_command" => &["which"],
        _ => &[],
    }
}

impl Action {
    /// Reads an action from JSON such as `{"action": "next"}`,
    /// `{"action": "goto", "item": 2, "slide": 0}` or
    /// `{"action": "run_action", "which": "Start of service"}`.
    pub fn from_json(text: &str) -> Result<Action, String> {
        let value: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
        Self::from_value(&value)
    }

    /// Reads an action from JSON already taken apart.
    pub fn from_value(value: &Value) -> Result<Action, String> {
        let name = value
            .get("action")
            .and_then(Value::as_str)
            .ok_or("missing \"action\"")?;
        Self::read(name, |key| value.get(key).cloned())
    }

    /// Reads an action from the part of a web address after the "?", such
    /// as `action=goto&item=2&slide=0`.
    pub fn from_query(query: &str) -> Result<Action, String> {
        let find = |key: &str| {
            query
                .split('&')
                .filter_map(|kv| kv.split_once('='))
                .find(|(k, _)| *k == key)
                .map(|(_, v)| decoded(v))
        };
        let name = find("action").ok_or("missing \"action\"")?;
        Self::read(&name, |key| find(key).map(Value::String))
    }

    /// Reads an action from an OSC address such as `/lucerna/goto` and its
    /// values in order.
    pub fn from_osc(address: &str, values: Vec<Value>) -> Result<Action, String> {
        let name = address
            .trim_start_matches('/')
            .strip_prefix("lucerna/")
            .ok_or("addresses start with /lucerna/")?
            .replace('/', "_");
        let names = values_of(&name);
        Self::read(&name, |key| {
            let at = names.iter().position(|n| *n == key)?;
            values.get(at).cloned()
        })
    }

    fn read(name: &str, get: impl Fn(&str) -> Option<Value>) -> Result<Action, String> {
        // Web addresses and some OSC programs send everything as text.
        let number = |key: &str| {
            get(key)
                .and_then(|v| match v {
                    Value::Number(n) => n.as_f64(),
                    Value::String(s) => s.trim().parse().ok(),
                    _ => None,
                })
                .filter(|n| n.is_finite())
                .ok_or(format!("\"{name}\" needs a number \"{key}\""))
        };
        let place = |key: &str| {
            number(key).and_then(|n| {
                if n >= 0.0 {
                    Ok(n as usize)
                } else {
                    Err(format!("\"{key}\" counts from 0"))
                }
            })
        };
        let on = |key: &str| {
            get(key)
                .and_then(|v| match v {
                    Value::Bool(b) => Some(b),
                    Value::Number(n) => n.as_f64().map(|n| n != 0.0),
                    Value::String(s) => match s.trim().to_lowercase().as_str() {
                        "true" | "1" | "on" | "yes" => Some(true),
                        "false" | "0" | "off" | "no" => Some(false),
                        _ => None,
                    },
                    _ => None,
                })
                .ok_or(format!("\"{name}\" needs \"{key}\": true or false"))
        };
        let text = |key: &str| {
            get(key)
                .and_then(|v| match v {
                    Value::String(s) => Some(s),
                    Value::Number(n) => Some(n.to_string()),
                    _ => None,
                })
                .ok_or(format!("\"{name}\" needs a text \"{key}\""))
        };
        let which = || match get("which") {
            Some(Value::Number(n)) => n.as_f64().map(|n| Which::Id(n as u32)).ok_or(String::new()),
            Some(Value::String(s)) => Ok(Which::Name(s)),
            _ => Err(format!("\"{name}\" needs \"which\": a name or an id")),
        };
        Ok(match name {
            "next" => Action::Next,
            "previous" => Action::Previous,
            "goto" => Action::GoTo {
                item: place("item")?,
                slide: place("slide")?,
            },
            "clear_slide" => Action::ClearSlide,
            "clear_background" => Action::ClearBackground,
            "clear_all" => Action::ClearAll,
            "clear_timers" => Action::ClearTimers,
            "black" => Action::Black(on("on")?),
            "set_variable" => Action::SetVariable(text("name")?, text("value")?),
            "run_action" => Action::RunAction(which()?),
            "start_timer" => Action::StartTimer(which()?),
            "pause_timer" => Action::PauseTimer(which()?),
            "reset_timer" => Action::ResetTimer(which()?),
            "timer_on_screen" => Action::TimerOnScreen(which()?, on("on")?),
            "play_playlist" => Action::PlayPlaylist(which()?),
            "stop_music" => Action::StopMusic,
            "show_message" => Action::ShowMessage(which()?),
            "show_passage" => Action::ShowPassage(text("reference")?),
            "hide_messages" => Action::HideMessages,
            "overlay" => Action::Overlay(which()?, on("on")?),
            "hide_overlays" => Action::HideOverlays,
            "use_look" => Action::UseLook(which()?),
            "output" => Action::Output(which()?, on("on")?),
            "send_command" => Action::SendCommand(which()?),
            "tv" => Action::Tv(which()?, on("on")?),
            "tv_input" => Action::TvInput(which()?, number("input")?.clamp(1.0, 9.0) as u8),
            "mute" => Action::Mute(strip(&text("strip")?)?, on("on")?),
            "fader" => Action::Fader(
                strip(&text("strip")?)?,
                number("db")?.round().clamp(-60.0, 10.0) as i32,
            ),
            other => return Err(format!("unknown action \"{other}\"")),
        })
    }
}

fn strip(name: &str) -> Result<String, String> {
    let name = name.to_lowercase();
    if ["video", "music", "web", "main"].contains(&name.as_str()) {
        Ok(name)
    } else {
        Err("\"strip\" is video, music, web or main".into())
    }
}

/// Text from a web address: "%20" and "+" are spaces.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 2;
            }
            (b'+', _) => out.push(b' '),
            (byte, _) => out.push(byte),
        }
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        assert!(Action::from_json(r#"{"action":"goto","item":-1,"slide":0}"#).is_err());
        assert!(Action::from_json(r#"{"action":"explode"}"#).is_err());
        assert!(Action::from_json("nope").is_err());
    }

    #[test]
    fn web_addresses_and_osc_say_the_same() {
        let wanted = Ok(Action::Output(Which::Name("FOH TVs".into()), true));
        assert_eq!(
            Action::from_query("pin=1&action=output&which=FOH%20TVs&on=1"),
            wanted
        );
        assert_eq!(
            Action::from_osc("/lucerna/output", vec![json!("FOH TVs"), json!(1)]),
            wanted
        );
        assert_eq!(
            Action::from_osc("/lucerna/clear/all", vec![]),
            Ok(Action::ClearAll)
        );
        assert_eq!(
            Action::from_osc("/lucerna/fader", vec![json!("Music"), json!(-12.4)]),
            Ok(Action::Fader("music".into(), -12))
        );
        assert_eq!(
            Action::from_osc("/lucerna/tv/input", vec![json!("Left"), json!(2)]),
            Ok(Action::TvInput(Which::Name("Left".into()), 2))
        );
        assert!(Action::from_osc("/other/next", vec![]).is_err());
    }
}
