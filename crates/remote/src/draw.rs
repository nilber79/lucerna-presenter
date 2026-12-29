//! Drawing on the live slide from a phone or tablet: what it sends, and the
//! picture of the screens it gets.

use std::time::{Duration, Instant};

use serde_json::Value;

/// The most steps and points taken from one request.
const MOST: usize = 4000;

/// How long after the last look at the picture someone still counts as
/// there.
const THERE: Duration = Duration::from_secs(3);

/// Something done on the slide. Places are shares of the picture as it
/// shows, from its top left corner.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawStep {
    /// Starts a line, in one of Lucerna's colors and widths by its place in
    /// their lists.
    #[expect(missing_docs, reason = "the names say it")]
    Start {
        color: usize,
        width: usize,
        highlighter: bool,
        at: (f32, f32),
    },
    /// Draws on to a place.
    To((f32, f32)),
    /// Takes the lines at a place away.
    Erase((f32, f32)),
    /// Puts the pointer somewhere, or takes it off.
    Point(Option<(f32, f32)>),
    /// Zooms by this much around a place.
    Zoom(f32, (f32, f32)),
    /// Moves the slide by this much.
    Move((f32, f32)),
    /// Takes the last line away.
    Undo,
    /// Takes all lines away.
    Clear,
    /// Shows the whole slide.
    Whole,
}

/// Steps from one phone: its number, which tells its lines from others',
/// and what it did.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    /// The phone's number, never 0.
    pub pen: u32,
    /// What it did, in order.
    pub steps: Vec<DrawStep>,
}

fn place(value: &Value) -> Option<(f32, f32)> {
    let side = |n: usize| {
        let side = value.get(n)?.as_f64()? as f32;
        // Fingers go a little past the edge.
        side.is_finite().then(|| side.clamp(-1.0, 2.0))
    };
    Some((side(0)?, side(1)?))
}

/// Reads what the page sends. What it can't read is left out.
pub(crate) fn read(text: &str) -> Option<Drawn> {
    let all: Value = serde_json::from_str(text).ok()?;
    let pen = u32::try_from(all["pen"].as_u64()?)
        .ok()
        .filter(|p| *p > 0)?;
    let mut steps = Vec::new();
    for one in all["steps"].as_array()? {
        let mut points = one["points"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(place);
        let number = |key: &str| one[key].as_u64().unwrap_or(0) as usize;
        match one["do"].as_str().unwrap_or_default() {
            "line" => {
                if one["start"] == true
                    && let Some(at) = points.next()
                {
                    steps.push(DrawStep::Start {
                        color: number("color"),
                        width: number("width"),
                        highlighter: one["high"] == true,
                        at,
                    });
                }
                steps.extend(points.map(DrawStep::To));
            }
            "erase" => steps.extend(points.map(DrawStep::Erase)),
            "point" => steps.push(DrawStep::Point(place(&one["at"]))),
            "zoom" => {
                let by = one["by"].as_f64().filter(|by| by.is_finite() && *by > 0.0);
                if let (Some(by), Some(at)) = (by, place(&one["at"])) {
                    steps.push(DrawStep::Zoom((by as f32).clamp(0.1, 10.0), at));
                }
            }
            "move" => steps.extend(place(&one["by"]).map(DrawStep::Move)),
            "undo" => steps.push(DrawStep::Undo),
            "clear" => steps.push(DrawStep::Clear),
            "whole" => steps.push(DrawStep::Whole),
            _ => {}
        }
        if steps.len() > MOST {
            steps.truncate(MOST);
            break;
        }
    }
    Some(Drawn { pen, steps })
}

/// The newest picture of the screens, and who wants it.
#[derive(Default)]
pub(crate) struct Picture {
    /// A JPEG file.
    pub(crate) file: Vec<u8>,
    /// Counts up with every picture; 0 is none yet.
    pub(crate) version: u64,
    pub(crate) asked: Option<Instant>,
}

impl Picture {
    pub(crate) fn wanted(&self) -> bool {
        self.asked.is_some_and(|at| at.elapsed() < THERE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_page_sends() {
        let drawn = read(
            r#"{"pen":7,"steps":[
                {"do":"line","start":true,"color":2,"width":1,"high":true,"points":[[0.1,0.2],[0.3,0.4]]},
                {"do":"line","points":[[0.5,0.5],["x"]]},
                {"do":"point","at":null},
                {"do":"zoom","by":0,"at":[0.5,0.5]},
                {"do":"zoom","by":99,"at":[0.5,0.5]},
                {"do":"fly"},{"do":"undo"}]}"#,
        )
        .unwrap();
        assert_eq!(drawn.pen, 7);
        assert_eq!(
            drawn.steps,
            [
                DrawStep::Start {
                    color: 2,
                    width: 1,
                    highlighter: true,
                    at: (0.1, 0.2)
                },
                DrawStep::To((0.3, 0.4)),
                DrawStep::To((0.5, 0.5)),
                DrawStep::Point(None),
                DrawStep::Zoom(10.0, (0.5, 0.5)),
                DrawStep::Undo,
            ]
        );
        assert_eq!(read(r#"{"pen":0,"steps":[]}"#), None);
        assert_eq!(read("no"), None);
    }
}
