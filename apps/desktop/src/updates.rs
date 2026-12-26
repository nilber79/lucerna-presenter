//! Asks once a day whether a newer Lucerna has been published, and says so
//! in the menu under the show's name. Nothing is fetched or changed until
//! the operator says so. An installed Lucerna on Windows then downloads the
//! installer and runs it; elsewhere the browser opens the download page.

use std::{
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use gpui::{AppContext as _, Context, Entity, Task};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::settings::AppSettings;

/// The latest releases. Not `releases/latest`, which leaves out pre-releases,
/// and the first versions are all that.
const RELEASES: &str =
    "https://api.github.com/repos/nilber79/lucerna-presenter/releases?per_page=20";
/// Where the browser may be sent; an answer pointing elsewhere is ignored.
const PAGES: &str = "https://github.com/nilber79/lucerna-presenter/releases/";
/// Where an installer may come from.
const FILES: &str = "https://github.com/nilber79/lucerna-presenter/releases/download/";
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
    /// Its installer for Windows, if it has one.
    pub setup: Option<Setup>,
}

/// An installer to download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    address: String,
    size: u64,
    /// What the file's SHA-256 has to be, in hexadecimal.
    sha256: String,
}

/// How far a download is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Getting {
    /// Nothing is being downloaded.
    No,
    /// This much of it is here, in percent.
    Percent(u64),
    /// The installer is here, checked, and can be run.
    Ready(PathBuf),
    /// It didn't work.
    Failed,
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
    getting: Getting,
    download: Option<Task<()>>,
    settings: Entity<AppSettings>,
    _daily: Task<()>,
}

impl Updates {
    /// Starts asking daily, for as long as the setting is on.
    pub fn new(settings: Entity<AppSettings>, cx: &mut Context<Self>) -> Self {
        let _ = std::fs::remove_dir_all(crate::folders::updates());
        let own = settings.clone();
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
            getting: Getting::No,
            download: None,
            settings: own,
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
        let tests = self.settings.read(cx).get().test_versions;
        self.asking = Some(cx.spawn(async move |this, cx| {
            let known = cx.background_spawn(async move { look(tests) }).await;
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

    /// How far the download is.
    pub fn getting(&self) -> &Getting {
        &self.getting
    }

    /// Downloads the newer version's installer, to run when the operator
    /// says so.
    pub fn get(&mut self, setup: Setup, cx: &mut Context<Self>) {
        if matches!(self.getting, Getting::Percent(_)) {
            return;
        }
        self.getting = Getting::Percent(0);
        let here = Arc::new(AtomicU64::new(0));
        let size = setup.size.max(1);
        let work = cx.background_spawn({
            let here = here.clone();
            async move { download(&setup, &here) }
        });
        let progress = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let percent = (here.load(Ordering::Relaxed) * 100 / size).min(100);
                let told = this.update(cx, |this, cx| {
                    this.getting = Getting::Percent(percent);
                    cx.notify();
                });
                if told.is_err() {
                    break;
                }
            }
        });
        self.download = Some(cx.spawn(async move |this, cx| {
            let done = work.await;
            drop(progress);
            this.update(cx, |this, cx| {
                this.getting = match done {
                    Ok(path) => Getting::Ready(path),
                    Err(error) => {
                        eprintln!("Could not download the update: {error}");
                        Getting::Failed
                    }
                };
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

/// How this Lucerna came to be here, which decides how it is updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// By the Windows installer.
    Installed,
    /// From the Microsoft Store, which updates it by itself.
    Store,
    /// Unpacked from a zip, or built.
    Loose,
}

/// How this Lucerna came to be here.
pub fn kind() -> Kind {
    let exe = std::env::current_exe().unwrap_or_default();
    let folder = exe.parent().unwrap_or(Path::new(""));
    if !cfg!(windows) {
        Kind::Loose
    } else if folder.components().any(|c| c.as_os_str() == "WindowsApps") {
        Kind::Store
    } else if folder.join("unins000.exe").is_file() {
        Kind::Installed
    } else {
        Kind::Loose
    }
}

/// Whether it was installed for everyone on the computer, so that Windows
/// asks for an administrator before an update.
pub fn for_everyone() -> bool {
    let exe = std::env::current_exe().unwrap_or_default();
    std::env::var_os("ProgramFiles").is_some_and(|programs| exe.starts_with(programs))
}

/// Starts the installer, which waits until Lucerna has closed and opens the
/// new one afterward.
pub fn run(setup: &Path) -> std::io::Result<()> {
    std::process::Command::new(setup)
        .args(["/SILENT", "/NORESTART", "/update=1"])
        // The new Lucerna starts afresh, with a watcher of its own.
        .env_remove(crate::watchdog::VARIABLE)
        .spawn()
        .map(|_| ())
}

/// Downloads an installer and checks that it is the one GitHub has.
fn download(
    setup: &Setup,
    here: &AtomicU64,
) -> Result<PathBuf, Box<dyn std::error::Error + Send + Sync>> {
    let folder = crate::folders::updates();
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("Lucerna-Presenter-setup.exe");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build()
        .into();
    let mut answer = agent
        .get(&setup.address)
        .header("User-Agent", "Lucerna-Presenter")
        .call()?;
    let mut from = answer.body_mut().as_reader();
    let mut file = std::fs::File::create(&path)?;
    let mut sum = Sha256::new();
    let mut part = vec![0; 256 * 1024];
    loop {
        let count = from.read(&mut part)?;
        if count == 0 {
            break;
        }
        file.write_all(&part[..count])?;
        sum.update(&part[..count]);
        here.fetch_add(count as u64, Ordering::Relaxed);
    }
    file.sync_all()?;
    drop(file);
    let sum: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if sum != setup.sha256 {
        std::fs::remove_file(&path)?;
        return Err("the file isn't the one that was published".into());
    }
    Ok(path)
}

/// Asks GitHub. Sends nothing but the program's name, which GitHub
/// requires.
fn look(tests: bool) -> Known {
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
            Ok(text) => newer(&text, VERSION, tests).map_or(Known::Newest, Known::Newer),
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
/// Versions for testing count only if `tests` says so.
fn newer(answer: &str, version: &str, tests: bool) -> Option<Newer> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    let own = numbers(version)?;
    answer
        .as_array()?
        .iter()
        .filter_map(|release| {
            let found = release["tag_name"].as_str()?.trim_start_matches(['v', 'V']);
            let page = release["html_url"].as_str()?;
            let at = numbers(found)?;
            // Each system has a build of its own, and one may be missing.
            let here = file(release, DOWNLOAD).is_some();
            let wanted = here && (tests || at[3] == FINISHED);
            (wanted && at > own && page.starts_with(PAGES)).then(|| {
                (
                    at,
                    Newer {
                        version: found.to_string(),
                        page: page.to_string(),
                        setup: setup(release),
                    },
                )
            })
        })
        .max_by_key(|(at, _)| *at)
        .map(|(_, newer)| newer)
}

/// How the name of this system's download ends.
const DOWNLOAD: &str = if cfg!(windows) {
    "-setup.exe"
} else if cfg!(target_os = "macos") {
    ".dmg"
} else {
    ".deb"
};

/// The Windows installer among a release's files.
fn setup(release: &Value) -> Option<Setup> {
    file(release, "-setup.exe")
}

/// The file among a release's files whose name ends in `ending`.
fn file(release: &Value, ending: &str) -> Option<Setup> {
    release["assets"].as_array()?.iter().find_map(|file| {
        let address = file["browser_download_url"].as_str()?;
        let sum = file["digest"].as_str()?.strip_prefix("sha256:")?;
        (address.starts_with(FILES) && address.ends_with(ending)).then(|| Setup {
            address: address.to_string(),
            size: file["size"].as_u64().unwrap_or(0),
            sha256: sum.to_lowercase(),
        })
    })
}

/// What stands for "not a test version", which comes after all its tests.
const FINISHED: u32 = u32::MAX;

/// "1.10.2" or "1.10.2-test.3" as numbers that compare the right way.
fn numbers(version: &str) -> Option<[u32; 4]> {
    let (version, test) = match version.split_once("-test.") {
        Some((version, test)) => (version, test.parse().ok()?),
        None => (version, FINISHED),
    };
    let mut parts = version.split('.');
    let mut out = [0, 0, 0, test];
    for n in &mut out[..3] {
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

    /// A release's files, with a download for this system.
    fn files() -> Value {
        serde_json::json!([
            {"browser_download_url": format!("{FILES}v1/L{DOWNLOAD}"), "digest": "sha256:00"},
        ])
    }

    #[test]
    fn only_a_newer_release_counts() {
        let answer = |tag: &str, page: &str| {
            serde_json::json!([{"tag_name": tag, "html_url": page, "assets": files()}]).to_string()
        };
        let page = format!("{PAGES}tag/v1.10.0");
        assert_eq!(
            newer(&answer("v1.10.0", &page), "1.9.3", false).map(|n| n.version),
            Some("1.10.0".into())
        );
        assert_eq!(newer(&answer("v1.10.0", &page), "1.10.0", false), None);
        assert_eq!(newer(&answer("nightly", &page), "1.0.0", false), None);
        assert_eq!(
            newer(&answer("v2.0", "https://example.com/"), "1.0.0", false),
            None
        );
        assert_eq!(newer("not json", "1.0.0", false), None);
        assert_eq!(newer("[]", "1.0.0", false), None);
        // The newest counts, wherever it is in the list, pre-releases too.
        let several = serde_json::json!([
            {"tag_name": "v0.1.1", "html_url": page, "prerelease": true, "assets": files()},
            {"tag_name": "v0.10.0", "html_url": page, "prerelease": true, "assets": files()},
            {"tag_name": "v0.2.0", "html_url": page, "prerelease": true, "assets": files()},
        ]);
        assert_eq!(
            newer(&several.to_string(), "0.1.0", false).map(|n| n.version),
            Some("0.10.0".into())
        );
    }

    #[test]
    fn test_versions_count_only_when_asked_for() {
        let page = format!("{PAGES}tag/x");
        let answer = serde_json::json!([
            {"tag_name": "v0.2.0-test.2", "html_url": page, "assets": files()},
            {"tag_name": "v0.2.0-test.10", "html_url": page, "assets": files()},
        ])
        .to_string();
        let found = |own, tests| newer(&answer, own, tests).map(|n| n.version);
        assert_eq!(found("0.1.0", false), None);
        assert_eq!(found("0.1.0", true), Some("0.2.0-test.10".into()));
        assert_eq!(found("0.2.0-test.10", true), None);
        // The finished version comes after its tests.
        assert_eq!(found("0.2.0", true), None);
        assert!(numbers("0.2.0") > numbers("0.2.0-test.10"));
    }

    #[test]
    fn a_release_without_a_download_for_this_system_does_not_count() {
        let other = serde_json::json!([
            {"browser_download_url": format!("{FILES}v1/L.other"), "digest": "sha256:00"},
        ]);
        let page = format!("{PAGES}tag/x");
        let answer = |files: Value| {
            serde_json::json!([{"tag_name": "v2.0.0", "html_url": page, "assets": files}])
                .to_string()
        };
        assert_eq!(newer(&answer(other), "1.0.0", false), None);
        assert!(newer(&answer(files()), "1.0.0", false).is_some());
    }

    #[test]
    fn an_installer_comes_only_from_the_releases() {
        let release = |address: &str| {
            serde_json::json!({"assets": [
                {"browser_download_url": format!("{FILES}v1/a.zip"), "digest": "sha256:00"},
                {"browser_download_url": address, "digest": "sha256:AB", "size": 7},
            ]})
        };
        let found = setup(&release(&format!("{FILES}v1/L-setup.exe"))).unwrap();
        assert_eq!((found.size, found.sha256.as_str()), (7, "ab"));
        assert_eq!(setup(&release("https://example.com/L-setup.exe")), None);
    }
}
