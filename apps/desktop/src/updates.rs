//! Asks once a day whether a newer Lucerna has been published, and says so
//! in the menu under the show's name. It only ever tells: the operator
//! downloads it when no service is coming up.

use std::time::Duration;

use gpui::{AppContext as _, Context, Entity, Task};
use serde_json::Value;

use crate::settings::AppSettings;

/// The latest releases. Not `releases/latest`, which leaves out pre-releases,
/// and the first versions are all that.
const RELEASES: &str =
    "https://api.github.com/repos/nilber79/lucerna-presenter/releases?per_page=20";
/// Where the browser may be sent; an answer pointing elsewhere is ignored.
const PAGES: &str = "https://github.com/nilber79/lucerna-presenter/releases/";
/// Starting up comes first.
const FIRST: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// This Lucerna's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A newer version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Newer {
    /// Such as "1.2.0".
    pub version: String,
    /// The page to download it from.
    pub page: String,
}

/// What is known about newer versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Known {
    /// Not asked yet, or being asked.
    Nothing,
    /// This is the newest, or nothing has been published.
    Newest,
    /// There is a newer one.
    Newer(Newer),
    /// No internet, most likely.
    NoAnswer,
}

/// Looks for newer versions.
pub struct Updates {
    known: Known,
    asking: Option<Task<()>>,
    _daily: Task<()>,
}

impl Updates {
    /// Starts asking daily, for as long as the setting is on.
    pub fn new(settings: Entity<AppSettings>, cx: &mut Context<Self>) -> Self {
        let daily = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FIRST).await;
            loop {
                let asked = this.update(cx, |this, cx| {
                    if settings.read(cx).get().check_updates {
                        this.ask(cx);
                    }
                });
                if asked.is_err() {
                    break;
                }
                cx.background_executor().timer(EVERY).await;
            }
        });
        Self {
            known: Known::Nothing,
            asking: None,
            _daily: daily,
        }
    }

    /// What is known so far.
    pub fn known(&self) -> &Known {
        &self.known
    }

    /// Whether the answer is on its way.
    pub fn asking(&self) -> bool {
        self.asking.is_some()
    }

    /// Asks now.
    pub fn ask(&mut self, cx: &mut Context<Self>) {
        if self.asking.is_some() {
            return;
        }
        self.asking = Some(cx.spawn(async move |this, cx| {
            let known = cx.background_spawn(async { look() }).await;
            this.update(cx, |this, cx| {
                this.asking = None;
                // A failed look doesn't undo what an earlier one found.
                if known != Known::NoAnswer || !matches!(this.known, Known::Newer(_)) {
                    this.known = known;
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

/// Asks GitHub. Sends nothing but the program's name, which GitHub
/// requires.
fn look() -> Known {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into();
    let answer = agent
        .get(RELEASES)
        .header("User-Agent", "Lucerna-Presenter")
        .header("Accept", "application/vnd.github+json")
        .call();
    match answer {
        Ok(mut answer) => match answer.body_mut().read_to_string() {
            Ok(text) => newer(&text, VERSION).map_or(Known::Newest, Known::Newer),
            Err(_) => Known::NoAnswer,
        },
        // Nothing has been published.
        Err(ureq::Error::StatusCode(404)) => Known::Newest,
        Err(error) => {
            eprintln!("Could not look for updates: {error}");
            Known::NoAnswer
        }
    }
}

/// The newest release in GitHub's answer, if it is newer than `version`.
fn newer(answer: &str, version: &str) -> Option<Newer> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    let own = numbers(version)?;
    answer
        .as_array()?
        .iter()
        .filter_map(|release| {
            let found = release["tag_name"].as_str()?.trim_start_matches(['v', 'V']);
            let page = release["html_url"].as_str()?;
            let at = numbers(found)?;
            (at > own && page.starts_with(PAGES)).then(|| {
                (
                    at,
                    Newer {
                        version: found.to_string(),
                        page: page.to_string(),
                    },
                )
            })
        })
        .max_by_key(|(at, _)| *at)
        .map(|(_, newer)| newer)
}

/// "1.10.2" as numbers that compare the right way.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.');
    let mut out = [0; 3];
    for n in &mut out {
        match parts.next() {
            Some(part) => *n = part.parse().ok()?,
            None => break,
        }
    }
    parts.next().is_none().then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_release_counts() {
        let answer = |tag: &str, page: &str| {
            serde_json::json!([{"tag_name": tag, "html_url": page}]).to_string()
        };
        let page = format!("{PAGES}tag/v1.10.0");
        assert_eq!(
            newer(&answer("v1.10.0", &page), "1.9.3").map(|n| n.version),
            Some("1.10.0".into())
        );
        assert_eq!(newer(&answer("v1.10.0", &page), "1.10.0"), None);
        assert_eq!(newer(&answer("nightly", &page), "1.0.0"), None);
        assert_eq!(
            newer(&answer("v2.0", "https://example.com/"), "1.0.0"),
            None
        );
        assert_eq!(newer("not json", "1.0.0"), None);
        assert_eq!(newer("[]", "1.0.0"), None);
        // The newest counts, wherever it is in the list, pre-releases too.
        let several = serde_json::json!([
            {"tag_name": "v0.1.1", "html_url": page, "prerelease": true},
            {"tag_name": "v0.10.0", "html_url": page, "prerelease": true},
            {"tag_name": "v0.2.0", "html_url": page, "prerelease": true},
        ]);
        assert_eq!(
            newer(&several.to_string(), "0.1.0").map(|n| n.version),
            Some("0.10.0".into())
        );
    }
}
