//! Sharing the library between computers through a folder all of them can
//! reach: one that OneDrive, Google Drive or Dropbox keeps, one on the
//! network, or one on a USB stick. Each computer keeps its own files, so
//! Lucerna works without that folder too, and what changed goes both ways
//! when it is there.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The file that marks a folder as Lucerna's shared one. While it is
/// missing nothing is synced: the drive may be off, not empty.
const MARK: &str = "Lucerna sync.json";

/// The folder made in the one the operator picks.
const FOLDER: &str = "Lucerna sync";

/// With more files gone at once than this, and more than half of all, they
/// come back instead of being deleted on the other side too.
const MANY: usize = 10;

/// A file's size and time, and what is in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Seen {
    size: u64,
    /// Nanoseconds since 1970.
    time: u64,
    hash: String,
}

/// How things were after the last sync, by path in the folder.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Known {
    /// The two folders this is about.
    here: PathBuf,
    shared: PathBuf,
    /// What was the same in both.
    same: BTreeMap<String, String>,
    /// Files read already, so only changed ones are read again.
    read_here: BTreeMap<String, Seen>,
    read_shared: BTreeMap<String, Seen>,
}

/// What a sync did.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Report {
    /// Files that changed or went away on this computer.
    pub changed: BTreeSet<String>,
    /// How many files went to the shared folder.
    pub sent: usize,
    /// Files that changed on both sides: the older version has a new name.
    pub both: Vec<String>,
    /// Files that wait because they are in use here.
    pub waiting: BTreeSet<String>,
    /// Many files were gone on one side and were put back.
    pub put_back: bool,
    /// Files that couldn't be read or written, tried again next time.
    pub failed: usize,
}

impl Known {
    pub(crate) fn load(file: &Path) -> Known {
        fs::read(file)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default()
    }

    pub(crate) fn save(&self, file: &Path) -> io::Result<()> {
        write_whole(file, &serde_json::to_vec(self)?, None)
    }
}

/// Makes the shared folder for `picked`, or finds the one that is there.
/// `own` is where this computer's files are.
pub(crate) fn prepare(picked: &Path, own: &Path) -> Result<PathBuf, String> {
    let shared = if picked.join(MARK).is_file() {
        picked.to_path_buf()
    } else {
        picked.join(FOLDER)
    };
    if shared.starts_with(own) || own.starts_with(&shared) {
        return Err("Choose a folder outside the one your files are in.".into());
    }
    let made = fs::create_dir_all(&shared).and_then(|()| {
        let mark = shared.join(MARK);
        if mark.is_file() {
            return Ok(());
        }
        write_whole(&mark, b"{\"version\":1}\n", None)
    });
    made.map_err(|why| format!("Lucerna can\u{2019}t write in that folder: {why}"))?;
    Ok(shared)
}

/// Whether the shared folder is there now.
pub(crate) fn is_there(shared: &Path) -> bool {
    shared.join(MARK).is_file()
}

/// Whether a file is for one computer only, or half written.
fn passed_over(name: &str) -> bool {
    let small = name.to_lowercase();
    name.starts_with('.')
        || name.starts_with("~$")
        || name == MARK
        || matches!(small.as_str(), "thumbs.db" | "desktop.ini")
        || small.ends_with(".part")
        || small.ends_with(".tmp")
}

/// Every file in `folder`, with `/` between folders in its path.
fn walk(folder: &Path, under: &str, out: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        // A name that isn't text can't be told to the other computer.
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if passed_over(&name) {
            continue;
        }
        let path = if under.is_empty() {
            name
        } else {
            format!("{under}/{name}")
        };
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk(&entry.path(), &path, out)?;
        } else if kind.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn at(folder: &Path, path: &str) -> PathBuf {
    path.split('/')
        .fold(folder.to_path_buf(), |f, part| f.join(part))
}

fn time_of(about: &fs::Metadata) -> u64 {
    about
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |t| t.as_nanos() as u64)
}

fn hash_of(file: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut file = io::BufReader::with_capacity(1 << 16, fs::File::open(file)?);
    loop {
        let piece = io::BufRead::fill_buf(&mut file)?;
        if piece.is_empty() {
            break;
        }
        hash.update(piece);
        let read = piece.len();
        io::BufRead::consume(&mut file, read);
    }
    let bytes = hash.finalize();
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// What is in the files `paths` of `folder`; `None` for one that can't be
/// read now.
fn look(
    folder: &Path,
    paths: &[String],
    read: &mut BTreeMap<String, Seen>,
) -> BTreeMap<String, Option<Seen>> {
    let mut out = BTreeMap::new();
    for path in paths {
        let file = at(folder, path);
        let about = match fs::metadata(&file) {
            Ok(about) => about,
            Err(why) if why.kind() == io::ErrorKind::NotFound => {
                read.remove(path);
                continue;
            }
            Err(_) => {
                out.insert(path.clone(), None);
                continue;
            }
        };
        let (size, time) = (about.len(), time_of(&about));
        let known = read
            .get(path)
            .filter(|seen| seen.size == size && seen.time == time && time > 0)
            .cloned();
        let seen = known.or_else(|| {
            let hash = hash_of(&file).ok()?;
            Some(Seen { size, time, hash })
        });
        if let Some(seen) = &seen {
            read.insert(path.clone(), seen.clone());
        }
        out.insert(path.clone(), seen);
    }
    out
}

/// Writes a file under another name first, so it never looks whole before
/// it is.
fn write_whole(to: &Path, bytes: &[u8], time: Option<SystemTime>) -> io::Result<()> {
    into_place(to, time, |part| fs::write(part, bytes))
}

fn into_place(
    to: &Path,
    time: Option<SystemTime>,
    fill: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let part = to.with_file_name(format!(".{name}.part"));
    let done = fill(&part).and_then(|()| {
        if let Some(time) = time {
            // So both sides agree which version is newer. Not every drive
            // lets that be set.
            let _ = fs::File::options()
                .write(true)
                .open(&part)
                .and_then(|f| f.set_modified(time));
        }
        fs::rename(&part, to)
    });
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done
}

/// Whether Lucerna can read the file. One that a cloud drive is still
/// writing isn't whole.
fn is_whole(file: &Path) -> bool {
    let ours = file.extension().is_some_and(|e| {
        [
            lucerna_storage::EXTENSION,
            lucerna_storage::library::EXTENSION,
            lucerna_storage::templates::EXTENSION,
            "json",
        ]
        .iter()
        .any(|ours| e.eq_ignore_ascii_case(ours))
    });
    !ours
        || fs::read(file)
            .is_ok_and(|text| serde_json::from_slice::<serde::de::IgnoredAny>(&text).is_ok())
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if !is_whole(from) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let time = fs::metadata(from)?.modified().ok();
    into_place(to, time, |part| fs::copy(from, part).map(|_| ()))
}

/// Puts a file with the folder of deleted ones instead of deleting it.
fn put_away(file: &Path, bin: &Path) -> io::Result<()> {
    let name = file.file_name().unwrap_or_default();
    let mut to = bin.join(name);
    let mut n = 2;
    while to.exists() {
        to = bin.join(numbered(&name.to_string_lossy(), &format!(" {n}")));
        n += 1;
    }
    fs::create_dir_all(bin)?;
    if fs::rename(file, &to).is_err() {
        fs::copy(file, &to)?;
        fs::remove_file(file)?;
    }
    Ok(())
}

/// `name` with `more` before its extension.
fn numbered(name: &str, more: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => format!("{stem}{more}.{extension}"),
        _ => format!("{name}{more}"),
    }
}

/// The name for the older version of a file that changed on both sides.
fn older_name(here: &Path, shared: &Path, path: &str) -> String {
    let mut n = 1;
    loop {
        let more = match n {
            1 => " (older version)".to_string(),
            n => format!(" (older version {n})"),
        };
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let name = numbered(name, &more);
        let other = match folder {
            "" => name,
            folder => format!("{folder}/{name}"),
        };
        if !at(here, &other).exists() && !at(shared, &other).exists() {
            return other;
        }
        n += 1;
    }
}

/// Gives the older version of a song, presentation or design in the library
/// a name and an identity of its own.
fn as_another(file: &Path) {
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    let is = |e: &str| file.extension().is_some_and(|x| x == e);
    if is(lucerna_storage::library::EXTENSION) {
        if let Ok(mut item) = lucerna_storage::library::open(file)
            && let Some(folder) = file.parent()
        {
            item.name = name.into_owned();
            item.library_id = Some(format!("{:016x}", crate::document::new_id()));
            if fs::remove_file(file).is_ok() {
                let _ = lucerna_storage::library::save(folder, &item);
            }
        }
    } else if is(lucerna_storage::templates::EXTENSION)
        && let Ok(mut template) = lucerna_storage::templates::open(file)
        && let Some(folder) = file.parent()
    {
        template.name = name.into_owned();
        if fs::remove_file(file).is_ok() {
            let _ = lucerna_storage::templates::save(folder, &template);
        }
    }
}

/// The lines of both, each once: for lists such as the operator's own words.
fn both_lists(one: &Path, other: &Path) -> io::Result<Vec<u8>> {
    let (one, other) = (fs::read_to_string(one)?, fs::read_to_string(other)?);
    let mut seen = BTreeSet::new();
    let lines = one.lines().chain(other.lines());
    let kept: Vec<&str> = lines.filter(|l| seen.insert(*l)).collect();
    Ok((kept.join("\n") + "\n").into_bytes())
}

/// Brings `here` and `shared` in step. Files `held` says are in use stay as
/// they are here for now. With `only`, just that file is looked at. Deleted
/// files go to `bin`.
pub(crate) fn sync(
    here: &Path,
    shared: &Path,
    known: &mut Known,
    held: &dyn Fn(&str) -> bool,
    only: Option<&str>,
    bin: &Path,
) -> io::Result<Report> {
    if !is_there(shared) {
        return Err(io::ErrorKind::NotFound.into());
    }
    if known.here != here || known.shared != shared {
        *known = Known {
            here: here.to_path_buf(),
            shared: shared.to_path_buf(),
            ..Known::default()
        };
    }
    let (paths_here, paths_shared) = match only {
        Some(path) => (vec![path.to_string()], vec![path.to_string()]),
        None => {
            let (mut a, mut b) = (Vec::new(), Vec::new());
            walk(here, "", &mut a)?;
            walk(shared, "", &mut b)?;
            (a, b)
        }
    };
    let own = look(here, &paths_here, &mut known.read_here);
    let theirs = look(shared, &paths_shared, &mut known.read_shared);
    // The drive may have gone while it was read.
    if !is_there(shared) {
        return Err(io::ErrorKind::NotFound.into());
    }
    let mut report = Report::default();
    let gone = |side: &BTreeMap<String, Option<Seen>>| {
        let gone = known.same.keys().filter(|p| !side.contains_key(*p)).count();
        only.is_none() && gone > MANY && gone * 2 > known.same.len()
    };
    let (many_here, many_shared) = (gone(&own), gone(&theirs));
    report.put_back = many_here || many_shared;
    let all: BTreeSet<&String> = match only {
        Some(_) => own.keys().chain(theirs.keys()).collect(),
        None => own
            .keys()
            .chain(theirs.keys())
            .chain(known.same.keys())
            .collect(),
    };
    let mut steps: Vec<(&String, Step)> = Vec::new();
    for path in all {
        let (Some(mine), Some(other)) = (unread(own.get(path)), unread(theirs.get(path))) else {
            report.failed += 1;
            continue;
        };
        let before = known.same.get(path);
        let same = |seen: Option<&Seen>| seen.map(|s| &s.hash) == before;
        let step = match (mine, other) {
            (None, None) => Step::Agree,
            (Some(a), Some(b)) if a.hash == b.hash => Step::Agree,
            (Some(_), None) if before.is_none() => Step::Send,
            (None, Some(_)) if before.is_none() => Step::Take,
            (Some(_), None) if many_shared => Step::Send,
            (None, Some(_)) if many_here => Step::Take,
            // Deleted on one side: gone on the other too, unless it was
            // changed there since.
            (Some(_), None) if same(mine) => Step::DeleteHere,
            (Some(_), None) => Step::Send,
            (None, Some(_)) if same(other) => Step::DeleteShared,
            (None, Some(_)) => Step::Take,
            (Some(_), Some(_)) if same(mine) => Step::Take,
            (Some(_), Some(_)) if same(other) => Step::Send,
            (Some(a), Some(b)) => Step::Both(a.time >= b.time),
        };
        steps.push((path, step));
    }
    // Deleting goes first: a file that only got other capitals in its name
    // is one gone and one new.
    steps.sort_by_key(|(_, step)| !matches!(step, Step::DeleteHere | Step::DeleteShared));
    let mut agreed: Vec<(String, Option<String>)> = Vec::new();
    for (path, step) in steps {
        let touches = matches!(step, Step::Take | Step::DeleteHere | Step::Both(_));
        if touches && held(path) {
            report.waiting.insert(path.clone());
            continue;
        }
        let (mine, other) = (at(here, path), at(shared, path));
        let hash = |side: &BTreeMap<String, Option<Seen>>| {
            side.get(path).cloned().flatten().map(|s| s.hash)
        };
        // What it is on this computer may have changed since it was read.
        let still = |file: &Path| hash_of(file).ok() == hash(&own);
        let done = match step {
            Step::Agree => Ok(hash(&own)),
            Step::Send => copy(&mine, &other).map(|()| {
                report.sent += 1;
                hash(&own)
            }),
            Step::Take | Step::DeleteHere | Step::Both(_) if !still(&mine) => {
                Err(io::ErrorKind::Interrupted.into())
            }
            Step::Take => copy(&other, &mine).map(|()| {
                report.changed.insert(path.clone());
                hash(&theirs)
            }),
            Step::DeleteHere => put_away(&mine, bin).map(|()| {
                report.changed.insert(path.clone());
                None
            }),
            Step::DeleteShared => put_away(&other, bin).map(|()| {
                report.sent += 1;
                None
            }),
            Step::Both(_) if path.to_lowercase().ends_with(".txt") => both_lists(&mine, &other)
                .and_then(|bytes| {
                    write_whole(&mine, &bytes, None)?;
                    copy(&mine, &other)?;
                    report.changed.insert(path.clone());
                    hash_of(&mine).map(Some)
                }),
            Step::Both(mine_is_newer) => {
                let older = older_name(here, shared, path);
                let (newer, old) = if mine_is_newer {
                    (&mine, &other)
                } else {
                    (&other, &mine)
                };
                let kept = at(here, &older);
                copy(old, &kept)
                    .and_then(|()| {
                        as_another(&kept);
                        copy(newer, old)
                    })
                    .map(|()| {
                        // The older one goes to the other computers next time.
                        report.changed.insert(older);
                        report.changed.insert(path.clone());
                        report.both.push(path.clone());
                        hash(if mine_is_newer { &own } else { &theirs })
                    })
            }
        };
        match done {
            Ok(now) => agreed.push((path.clone(), now)),
            Err(_) => report.failed += 1,
        }
    }
    for (path, now) in agreed {
        match now {
            Some(hash) => known.same.insert(path, hash),
            None => known.same.remove(&path),
        };
    }
    if only.is_none() {
        known.read_here.retain(|p, _| own.contains_key(p));
        known.read_shared.retain(|p, _| theirs.contains_key(p));
    }
    Ok(report)
}

/// What to do with a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Both have the same, or neither has it.
    Agree,
    /// To the shared folder.
    Send,
    /// From the shared folder.
    Take,
    DeleteHere,
    DeleteShared,
    /// Both changed; the one here is newer, or else the other.
    Both(bool),
}

/// The file as it was read: `Some(None)` when there is none, `None` when it
/// couldn't be read.
fn unread(seen: Option<&Option<Seen>>) -> Option<Option<&Seen>> {
    match seen {
        None => Some(None),
        Some(Some(seen)) => Some(Some(seen)),
        Some(None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two computers with a shared folder.
    struct Two {
        root: PathBuf,
        known: [Known; 2],
    }

    impl Two {
        fn new(name: &str) -> Two {
            let root =
                std::env::temp_dir().join(format!("lucerna-sync-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            for folder in ["a/Library", "b/Library", "cloud"] {
                fs::create_dir_all(root.join(folder)).unwrap();
            }
            prepare(&root.join("cloud"), &root.join("a")).unwrap();
            Two {
                root,
                known: Default::default(),
            }
        }

        fn shared(&self) -> PathBuf {
            self.root.join("cloud").join(FOLDER)
        }

        fn file(&self, on: usize, path: &str) -> PathBuf {
            at(&self.root.join(["a", "b"][on]), path)
        }

        /// Writes a file `age` seconds ago.
        fn write(&self, on: usize, path: &str, text: &str, age: u64) {
            let then = SystemTime::now() - std::time::Duration::from_secs(age);
            write_whole(&self.file(on, path), text.as_bytes(), Some(then)).unwrap();
        }

        fn read(&self, on: usize, path: &str) -> Option<String> {
            fs::read_to_string(self.file(on, path)).ok()
        }

        fn held(&mut self, on: usize, held: &dyn Fn(&str) -> bool) -> Report {
            let (here, shared) = (self.root.join(["a", "b"][on]), self.shared());
            let bin = self.root.join("bin");
            sync(&here, &shared, &mut self.known[on], held, None, &bin).unwrap()
        }

        fn sync(&mut self, on: usize) -> Report {
            self.held(on, &|_| false)
        }
    }

    impl Drop for Two {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn changes_and_deletions_go_both_ways() {
        let mut two = Two::new("both-ways");
        two.write(0, "Sunday.lucerna", "{\"a\":1}", 50);
        two.write(1, "Library/Star.lucpres", "{\"b\":1}", 50);
        two.sync(0);
        two.sync(1);
        two.sync(0);
        assert_eq!(two.read(1, "Sunday.lucerna").unwrap(), "{\"a\":1}");
        assert_eq!(two.read(0, "Library/Star.lucpres").unwrap(), "{\"b\":1}");
        // Nothing more to do.
        assert_eq!(two.sync(0), Report::default());
        assert_eq!(two.sync(1), Report::default());
        two.write(1, "Sunday.lucerna", "{\"a\":2}", 10);
        fs::remove_file(two.file(0, "Library/Star.lucpres")).unwrap();
        two.sync(1);
        let report = two.sync(0);
        assert!(report.changed.contains("Sunday.lucerna"));
        two.sync(1);
        assert_eq!(two.read(0, "Sunday.lucerna").unwrap(), "{\"a\":2}");
        assert_eq!(two.read(1, "Library/Star.lucpres"), None);
        // The deleted ones are kept aside.
        assert!(two.root.join("bin/Star.lucpres").exists());
    }

    #[test]
    fn the_older_of_two_versions_stays_under_another_name() {
        let mut two = Two::new("conflict");
        two.write(0, "Sunday.lucerna", "{\"v\":0}", 90);
        two.sync(0);
        two.sync(1);
        two.write(0, "Sunday.lucerna", "{\"v\":1}", 50);
        two.write(1, "Sunday.lucerna", "{\"v\":2}", 10);
        two.sync(0);
        assert_eq!(two.sync(1).both, ["Sunday.lucerna"]);
        two.sync(1);
        two.sync(0);
        for on in [0, 1] {
            assert_eq!(two.read(on, "Sunday.lucerna").unwrap(), "{\"v\":2}");
            let old = two.read(on, "Sunday (older version).lucerna");
            assert_eq!(old.unwrap(), "{\"v\":1}");
        }
        assert_eq!(two.sync(0), Report::default());
        assert_eq!(two.sync(1), Report::default());
    }

    #[test]
    fn a_changed_file_beats_a_deleted_one() {
        let mut two = Two::new("beats");
        two.write(0, "Sunday.lucerna", "{}", 50);
        two.sync(0);
        two.sync(1);
        fs::remove_file(two.file(0, "Sunday.lucerna")).unwrap();
        two.write(1, "Sunday.lucerna", "{\"new\":1}", 10);
        two.sync(0);
        two.sync(1);
        two.sync(0);
        assert_eq!(two.read(0, "Sunday.lucerna").unwrap(), "{\"new\":1}");
    }

    #[test]
    fn an_empty_or_missing_drive_deletes_nothing() {
        let mut two = Two::new("empty");
        for n in 0..20 {
            two.write(0, &format!("Library/{n}.lucpres"), "{}", 50);
        }
        two.sync(0);
        let library = two.shared().join("Library");
        fs::remove_dir_all(&library).unwrap();
        assert!(two.sync(0).put_back);
        assert!(two.file(0, "Library/3.lucpres").exists());
        assert!(library.join("3.lucpres").exists());
        // Without its mark, the folder isn't looked at.
        fs::remove_file(two.shared().join(MARK)).unwrap();
        let (here, shared, bin) = (two.root.join("a"), two.shared(), two.root.join("bin"));
        let done = sync(&here, &shared, &mut two.known[0], &|_| false, None, &bin);
        assert!(done.is_err());
        assert!(two.file(0, "Library/3.lucpres").exists());
    }

    #[test]
    fn files_in_use_and_half_written_ones_wait() {
        let mut two = Two::new("wait");
        two.write(0, "Sunday.lucerna", "{\"v\":0}", 90);
        two.sync(0);
        two.sync(1);
        two.write(0, "Sunday.lucerna", "{\"v\":1}", 50);
        two.sync(0);
        let report = two.held(1, &|p| p == "Sunday.lucerna");
        assert!(report.waiting.contains("Sunday.lucerna"));
        assert_eq!(two.read(1, "Sunday.lucerna").unwrap(), "{\"v\":0}");
        // The cloud drive is still writing it.
        fs::write(two.shared().join("Sunday.lucerna"), "{\"v\"").unwrap();
        assert_eq!(two.sync(1).failed, 1);
        assert_eq!(two.read(1, "Sunday.lucerna").unwrap(), "{\"v\":0}");
        fs::write(two.shared().join("Sunday.lucerna"), "{\"v\":3}").unwrap();
        two.sync(1);
        assert_eq!(two.read(1, "Sunday.lucerna").unwrap(), "{\"v\":3}");
    }

    #[test]
    fn lists_of_words_are_put_together() {
        let mut two = Two::new("words");
        two.write(0, "Dictionaries/My words.txt", "Selah\nZion\n", 50);
        two.write(1, "Dictionaries/My words.txt", "Zion\nLucerna\n", 10);
        two.sync(0);
        two.sync(1);
        two.sync(0);
        for on in [0, 1] {
            let words = two.read(on, "Dictionaries/My words.txt").unwrap();
            assert_eq!(words, "Zion\nLucerna\nSelah\n");
        }
    }

    #[test]
    fn a_song_changed_on_both_is_two_songs() {
        let mut two = Two::new("songs");
        let song = |id: &str| lucerna_core::Item {
            library_id: Some(id.into()),
            ..crate::demo::presentation().items[0].clone()
        };
        let folder = |two: &Two, on| two.file(on, "Library");
        let first = lucerna_storage::library::save(&folder(&two, 0), &song("one")).unwrap();
        two.sync(0);
        two.sync(1);
        let mut item = song("one");
        for (on, tag) in [(0, "x"), (1, "y")] {
            item.tags = vec![tag.into()];
            lucerna_storage::library::save(&folder(&two, on), &item).unwrap();
        }
        two.sync(0);
        two.sync(1);
        two.sync(1);
        two.sync(0);
        for on in [0, 1] {
            let all = lucerna_storage::library::list(&folder(&two, on));
            assert_eq!(all.len(), 2);
            assert_ne!(all[0].library_id, all[1].library_id);
            assert!(all.iter().any(|e| e.name.ends_with("(older version)")));
        }
        assert!(first.exists());
    }

    #[test]
    fn the_shared_folder_is_not_in_the_own_one() {
        let two = Two::new("inside");
        let own = two.root.join("a");
        assert!(prepare(&own, &own).is_err());
        // Picking it again on the other computer, or the one around it.
        let again = prepare(&two.shared(), &own).unwrap();
        assert_eq!(again, two.shared());
        assert_eq!(prepare(&two.root.join("cloud"), &own).unwrap(), again);
    }
}
