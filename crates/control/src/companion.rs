//! Presses buttons in Bitfocus Companion, with its HTTP remote control:
//! <https://companion.free/user-guide/v4.3/remote-control/http-remote-control>.

use crate::{Method, web};

/// The port Companion listens on unless it is told otherwise.
const PORT: u16 = 8000;

/// What happens to a button in Companion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Pressed and let go.
    Press,
    /// Pressed and held.
    Down,
    /// Let go.
    Up,
}

pub(crate) fn send(to: &str, button: &str, press: Press) -> Result<(), String> {
    web(Method::Post, &address(to, button, press)?, "", "").map(|_| ())
}

/// The address that does `press` to `button`, which is written as Companion
/// shows it: page, row and column with slashes, such as `1/0/3`.
fn address(to: &str, button: &str, press: Press) -> Result<String, String> {
    let to = to.trim().trim_end_matches('/');
    let to = to.strip_prefix("http://").unwrap_or(to);
    if to.is_empty() {
        return Err("It has no address yet".into());
    }
    let to = if to.contains(':') {
        to.to_string()
    } else {
        format!("{to}:{PORT}")
    };
    let wrong = || "Write the button as page/row/column, such as 1/0/3".to_string();
    // Rows and columns can lie left of and above the first ones.
    let parts: Vec<i32> = button
        .split('/')
        .map(|part| part.trim().parse().map_err(|_| wrong()))
        .collect::<Result<_, _>>()?;
    let [page @ (1..), row, column] = parts[..] else {
        return Err(wrong());
    };
    let press = match press {
        Press::Press => "press",
        Press::Down => "down",
        Press::Up => "up",
    };
    Ok(format!(
        "http://{to}/api/location/{page}/{row}/{column}/{press}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_is_found_as_companion_writes_it() {
        assert_eq!(
            address("192.168.1.20", "1/0/3", Press::Press).unwrap(),
            "http://192.168.1.20:8000/api/location/1/0/3/press"
        );
        assert_eq!(
            address(" http://desk:8888/ ", " 2 / -1 / 0 ", Press::Up).unwrap(),
            "http://desk:8888/api/location/2/-1/0/up"
        );
        for wrong in ["", "1", "1/2", "0/0/0", "1/0/0/0", "1/a/0"] {
            let problem = address("desk", wrong, Press::Press).unwrap_err();
            assert!(problem.contains("page/row/column"), "{wrong}: {problem}");
        }
        assert!(address(" ", "1/0/0", Press::Press).is_err());
    }
}
