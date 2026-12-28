//! Getting answers, small pictures and files from the internet, for Find
//! media.

use crate::language::{t, tf};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use gpui::RenderImage;
use sha2::{Digest, Sha256};

use crate::folders;

/// Answers are kept this long. Pixabay asks for it, and it saves waiting.
const KEPT: Duration = Duration::from_secs(24 * 60 * 60);

/// The widest a small picture is kept.
const PREVIEW: u32 = 640;

fn agent(patience: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(patience)
        .build()
        .into()
}

/// Why there is no answer, in words for the operator.
fn said(error: &ureq::Error, address: &str, keyed: bool) -> String {
    let site = address.split('/').nth(2).unwrap_or(address);
    eprintln!("No answer from {site}: {error}");
    match error {
        ureq::Error::StatusCode(400 | 401 | 403) if keyed => {
            tf("{site} didn\u{2019}t accept the key.", &[&site])
        }
        ureq::Error::StatusCode(429) => tf(
            "{site} is asked too often just now. Try again in a minute.",
            &[&site],
        ),
        ureq::Error::StatusCode(401 | 403) => tf(
            "{site} doesn\u{2019}t allow this file to be downloaded.",
            &[&site],
        ),
        ureq::Error::StatusCode(404) => tf("{site} doesn\u{2019}t have this any more.", &[&site]),
        _ => t("No answer. Check the internet connection.").into(),
    }
}

fn kept_folder() -> PathBuf {
    folders::app_data().join("answers")
}

/// Asks for `address` with `query`. An answer from the last 24 hours is
/// used again. `key` goes with the question as a header or as part of the
/// query, and is kept nowhere.
pub(crate) fn ask(
    address: &str,
    query: &[(&str, String)],
    header: Option<&str>,
    key: Option<&str>,
) -> Result<String, String> {
    let mut name = Sha256::new();
    name.update(address);
    for (n, value) in query {
        name.update([0]);
        name.update(n);
        name.update([1]);
        name.update(value);
    }
    let kept = kept_folder().join(format!("{:x}.json", name.finalize()));
    if is_fresh(&kept)
        && let Ok(answer) = std::fs::read_to_string(&kept)
    {
        return Ok(answer);
    }
    let mut request = agent(Some(Duration::from_secs(60)))
        .get(address)
        .header("User-Agent", "Lucerna-Presenter");
    for (name, value) in query {
        request = request.query(*name, value);
    }
    match (header, key) {
        (Some(header), Some(key)) => request = request.header(header, key),
        (None, Some(key)) => request = request.query("key", key),
        _ => {}
    }
    let mut answer = request
        .call()
        .map_err(|e| said(&e, address, key.is_some()))?;
    let text = answer
        .body_mut()
        .read_to_string()
        .map_err(|_| t("The answer broke off. Try again.").to_string())?;
    let _ = std::fs::create_dir_all(kept_folder());
    let _ = std::fs::write(&kept, &text);
    Ok(text)
}

/// Asks for `address` even if there is a kept answer.
pub(crate) fn ask_now(address: &str) -> Option<String> {
    let mut answer = agent(Some(Duration::from_secs(60)))
        .get(address)
        .header("User-Agent", "Lucerna-Presenter")
        .call()
        .ok()?;
    answer.body_mut().read_to_string().ok()
}

fn is_fresh(file: &Path) -> bool {
    file.metadata()
        .and_then(|m| m.modified())
        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age < KEPT))
}

/// Removes the answers that are too old to use.
pub(crate) fn forget_old_answers() {
    let Ok(files) = std::fs::read_dir(kept_folder()) else {
        return;
    };
    for file in files.flatten().map(|f| f.path()) {
        if file.extension().is_some_and(|e| e == "json") && !is_fresh(&file) {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// The picture at `address`, small.
pub(crate) fn preview(address: &str) -> Option<Arc<RenderImage>> {
    let mut answer = agent(Some(Duration::from_secs(40)))
        .get(address)
        .header("User-Agent", "Lucerna-Presenter")
        .call()
        .ok()?;
    let bytes = answer.body_mut().read_to_vec().ok()?;
    let picture = image::load_from_memory(&bytes).ok()?;
    let mut small = if picture.width() > PREVIEW {
        picture.thumbnail(PREVIEW, PREVIEW)
    } else {
        picture
    }
    .to_rgba8();
    for pixel in small.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([image::Frame::new(small)])))
}

/// How far a download is.
#[derive(Debug, Default)]
pub(crate) struct Progress {
    pub(crate) done: AtomicU64,
    /// The file's size; 0 if it isn't known.
    pub(crate) all: AtomicU64,
    stopped: AtomicBool,
}

impl Progress {
    /// Ends the download at its next piece.
    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// How far it is, such as "12 of 40 MB".
    pub(crate) fn words(&self) -> String {
        let mb = |bytes: u64| format!("{:.0}", (bytes as f64 / 1e6).ceil());
        let done = mb(self.done.load(Ordering::Relaxed));
        match self.all.load(Ordering::Relaxed) {
            0 => tf("{done} MB", &[&done]),
            all => tf("{done} of {} MB", &[&done, &mb(all)]),
        }
    }
}

/// Downloads `address` to `to`, which is there only once it is complete.
pub(crate) fn download(address: &str, to: &Path, progress: &Progress) -> Result<(), String> {
    let mut answer = agent(None)
        .get(address)
        .header("User-Agent", "Lucerna-Presenter")
        .call()
        .map_err(|e| said(&e, address, false))?;
    let all = answer.body().content_length();
    progress.done.store(0, Ordering::Relaxed);
    progress.all.store(all.unwrap_or(0), Ordering::Relaxed);
    let part = to.with_added_extension("part");
    let copied = copy(answer.body_mut().as_reader(), &part, progress);
    let whole = copied.and_then(|size| {
        if all.is_some_and(|all| all != size) {
            return Err(t("The download broke off. Try again.").to_string());
        }
        std::fs::rename(&part, to).map_err(|e| tf("Could not keep the file: {e}", &[&e]))
    });
    if whole.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    whole
}

fn copy(mut from: impl Read, to: &Path, progress: &Progress) -> Result<u64, String> {
    let written = |e: std::io::Error| tf("Could not write the file: {e}", &[&e]);
    let mut file = std::fs::File::create(to).map_err(written)?;
    let mut piece = vec![0; 256 * 1024];
    let mut size = 0;
    loop {
        if progress.is_stopped() {
            return Err(t("Stopped.").into());
        }
        let read = from
            .read(&mut piece)
            .map_err(|_| t("The download broke off. Try again.").to_string())?;
        if read == 0 {
            break;
        }
        file.write_all(&piece[..read]).map_err(written)?;
        size += read as u64;
        progress.done.store(size, Ordering::Relaxed);
    }
    file.sync_all().map_err(written)?;
    Ok(size)
}

/// Reads a download, and knows what it was at the end.
struct Checked<'a, R> {
    from: R,
    sum: Sha256,
    progress: &'a Progress,
}

impl<R: Read> Read for Checked<'_, R> {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        if self.progress.is_stopped() {
            return Err(std::io::Error::other("stopped"));
        }
        let read = self.from.read(to)?;
        self.sum.update(&to[..read]);
        self.progress.done.fetch_add(read as u64, Ordering::Relaxed);
        Ok(read)
    }
}

/// Downloads the `.tar.bz2` at `address` and puts the files that `wanted`
/// says yes to in `folder`, without the folders they are in there. An error
/// means that `folder` can't be used: only at the end it is known whether
/// the download has this `sum`.
pub(crate) fn unpack(
    address: &str,
    sum: &str,
    folder: &Path,
    progress: &Progress,
    wanted: impl Fn(&str) -> bool,
) -> Result<(), String> {
    let mut answer = agent(None)
        .get(address)
        .header("User-Agent", "Lucerna-Presenter")
        .call()
        .map_err(|e| said(&e, address, false))?;
    let mut checked = Checked {
        from: answer.body_mut().as_reader(),
        sum: Sha256::new(),
        progress,
    };
    let broken = |e: std::io::Error| {
        if progress.is_stopped() {
            return t("Stopped.").to_string();
        }
        eprintln!("{address}: {e}");
        t("The download broke off. Try again.").to_string()
    };
    let mut archive = tar::Archive::new(bzip2::read::MultiBzDecoder::new(&mut checked));
    // Some libraries have a second name.
    let mut names = Vec::new();
    for file in archive.entries().map_err(broken)? {
        let mut file = file.map_err(broken)?;
        let path = file.path().map_err(broken)?.into_owned();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !wanted(name) {
            continue;
        }
        let kind = file.header().entry_type();
        if kind.is_symlink() || kind.is_hard_link() {
            let whose = file.link_name().map_err(broken)?;
            if let Some(whose) = whose.as_deref().and_then(Path::file_name) {
                names.push((folder.join(name), folder.join(whose)));
            }
            continue;
        }
        if !kind.is_file() {
            continue;
        }
        let written = |e: std::io::Error| match progress.is_stopped() {
            true => t("Stopped.").to_string(),
            false => tf("Could not write the file: {e}", &[&e]),
        };
        let mut to = std::fs::File::create(folder.join(name)).map_err(written)?;
        std::io::copy(&mut file, &mut to).map_err(written)?;
        to.sync_all().map_err(written)?;
    }
    drop(archive);
    for (name, whose) in names {
        if whose.is_file() && !name.exists() {
            std::fs::copy(whose, name).map_err(broken)?;
        }
    }
    std::io::copy(&mut checked, &mut std::io::sink()).map_err(broken)?;
    if format!("{:x}", checked.sum.finalize()) != sum {
        return Err(t("The download isn\u{2019}t what it should be. Try again later.").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Answers one question on this computer with `answer`.
    fn serve(answer: &'static [u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/a.mp4", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut asked = [0; 2048];
            let _ = stream.read(&mut asked);
            stream.write_all(answer).unwrap();
        });
        address
    }

    #[test]
    fn a_download_is_there_only_when_complete() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.mp4");
        let progress = Progress::default();

        let address = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhalf");
        assert!(download(&address, &file, &progress).is_err());
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);

        let address = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nwhole");
        download(&address, &file, &progress).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"whole");
        assert_eq!(progress.words(), "1 of 1 MB");

        let address = serve(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        assert!(
            download(&address, &file, &progress)
                .unwrap_err()
                .contains("doesn\u{2019}t have this")
        );
    }

    #[test]
    fn an_archive_is_unpacked_and_checked() {
        let mut archive = tar::Builder::new(bzip2::write::BzEncoder::new(
            Vec::new(),
            bzip2::Compression::fast(),
        ));
        for (name, text) in [("v1/lib/a.so", "library"), ("v1/readme", "words")] {
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            archive
                .append_data(&mut header, name, text.as_bytes())
                .unwrap();
        }
        let packed = archive.into_inner().unwrap().finish().unwrap();
        let sum = format!("{:x}", Sha256::digest(&packed));
        let mut answer = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            packed.len()
        )
        .into_bytes();
        answer.extend(packed);
        let answer: &'static [u8] = answer.leak();

        let folder = tempfile::tempdir().unwrap();
        let progress = Progress::default();
        let wanted = |name: &str| name.ends_with(".so");
        unpack(&serve(answer), &sum, folder.path(), &progress, wanted).unwrap();
        assert_eq!(
            std::fs::read(folder.path().join("a.so")).unwrap(),
            b"library"
        );
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
        let other = "0".repeat(64);
        assert!(unpack(&serve(answer), &other, folder.path(), &progress, wanted).is_err());
        let half = &answer[..answer.len() - 9];
        assert!(unpack(&serve(half), &sum, folder.path(), &progress, wanted).is_err());
    }

    #[test]
    fn a_stopped_download_leaves_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let progress = Progress::default();
        progress.stop();
        let address = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nwhole");
        assert!(download(&address, &folder.path().join("a"), &progress).is_err());
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }
}
