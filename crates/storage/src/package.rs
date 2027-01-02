//! A run of show in one file, to open on another computer: the show with
//! the songs, designs, actions and so on that it uses, its pictures, and
//! its videos and sounds if the operator wants those too.
//!
//! Opening one never changes what is there already. What is the same is
//! used as it is, what is new is added, and what differs is added under a
//! name of its own. The numbers that actions, timers and the rest go by are
//! each computer's own, so they are translated by name.
//!
//! The file is a zip with `contents.json` and the files as `files/0` and so
//! on. Everything inside is handled as JSON, so that one walk finds every
//! step, path and name wherever it is.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use lucerna_core::{CUSTOM, Item, Presentation, Template, builtin_layouts};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{
    StorageError,
    format::{ItemData, PresentationFile, TemplateData},
    library,
    migrate::{self, CURRENT_VERSION},
    settings::{
        CommandSetting, MessageSetting, OverlaySetting, PlaylistSetting, SequenceSetting, Settings,
        SoundPad, TimerSetting, VariableSetting,
    },
    shows, templates,
};

/// The extension of these files, without the dot.
pub const EXTENSION: &str = "lucshow";

/// Whether the file at `path` is one of these.
pub fn is_one(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

/// The version of `contents.json` this build writes and the newest it reads.
const VERSION: u64 = 1;

/// What a path says while it stands for a file inside: this and its number.
const INSIDE: &str = "lucerna-file://";

/// What stands for the file of a presentation in the library, before its id.
const IN_LIBRARY: &str = "lucerna-library://";

/// What isn't on this computer gets its number plus this, so it never means
/// another thing that is here.
const NOWHERE: u32 = 1 << 31;

/// More than `contents.json` can sensibly be.
const LARGEST: u64 = 512 << 20;

/// Files up to this size are compared whole before one is used for another.
const COMPARED: u64 = 64 << 20;

/// A file the show uses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Used {
    name: String,
    /// Where it was.
    from: String,
    /// Its size; `None` when it was missing there too.
    size: Option<u64>,
    /// Whether it is in here.
    inside: bool,
    /// Whether it goes along even without the videos and sounds: pictures
    /// and tables.
    small: bool,
    /// Whether it was in the library's own folder, like imported slides.
    own: bool,
}

/// `contents.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Contents {
    version: u64,
    /// The version of the shows, items and designs in here.
    schema_version: u64,
    /// The Lucerna that made it.
    made_with: String,
    name: String,
    show: Value,
    library: Vec<Value>,
    templates: Vec<Value>,
    layouts: Vec<Value>,
    overlay_designs: Vec<Value>,
    timers: Vec<Value>,
    actions: Vec<Value>,
    messages: Vec<Value>,
    overlays: Vec<Value>,
    playlists: Vec<Value>,
    sounds: Vec<Value>,
    commands: Vec<Value>,
    variables: Vec<Value>,
    /// The names of what stays on each computer, by number.
    outputs: BTreeMap<u32, String>,
    looks: BTreeMap<u32, String>,
    tvs: BTreeMap<u32, String>,
    /// The layout each output had: names of both.
    on_outputs: Vec<(String, String)>,
    /// The commands that had a password or header, which isn't in here.
    secrets: Vec<String>,
    fonts: BTreeSet<String>,
    files: Vec<Used>,
}

/// What a number stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Action,
    Playlist,
    Timer,
    Message,
    Overlay,
    Command,
    Output,
    Look,
    Tv,
}

/// What a name or path stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Name {
    Template,
    /// A layout's id.
    Layout,
    Font,
    Variable,
    /// A picture, video, sound or table.
    File,
    /// The file of a run of show.
    Show,
    /// The file of a presentation in the library.
    Presentation,
    /// A folder of media.
    Folder,
}

/// Runs `f` on everything in `value`, with the key it is under. What `f`
/// puts in its place isn't gone through again.
fn walk(value: &mut Value, key: &str, f: &mut dyn FnMut(&str, &mut Value)) {
    f(key, value);
    match value {
        Value::Array(list) => list.iter_mut().for_each(|v| walk(v, "", f)),
        Value::Object(fields) => fields.iter_mut().for_each(|(k, v)| walk(v, k, f)),
        _ => {}
    }
}

/// The kind of a step or trigger. Both have two numbers and a text.
fn step_kind(fields: &Map<String, Value>) -> Option<String> {
    let is = fields.contains_key("a") && fields.contains_key("b") && fields.contains_key("text");
    let kind = is.then(|| fields.get("kind")?.as_str())??;
    // Only steps have a value.
    Some(match fields.contains_key("value") {
        true => kind.to_string(),
        false => format!("when {kind}"),
    })
}

/// Runs `f` on every number that stands for something.
fn numbers(value: &mut Value, f: &mut dyn FnMut(Kind, u32) -> u32) {
    let change = |place: Option<&mut Value>, kind, f: &mut dyn FnMut(Kind, u32) -> u32| {
        if let Some(place) = place
            && let Some(id) = place.as_u64()
        {
            *place = f(kind, id as u32).into();
        }
    };
    walk(value, "", &mut |key, value| {
        if let Value::Object(fields) = value {
            let kind = match step_kind(fields).as_deref() {
                Some("run_action") => Some(Kind::Action),
                Some("play_playlist" | "when playlist") => Some(Kind::Playlist),
                Some(
                    "start_timer" | "pause_timer" | "reset_timer" | "timer_on_screen"
                    | "when timer",
                ) => Some(Kind::Timer),
                Some("show_message") => Some(Kind::Message),
                Some("overlay_on") => Some(Kind::Overlay),
                Some("output_on" | "set_layout") => Some(Kind::Output),
                Some("use_look") => Some(Kind::Look),
                Some("send_command") => Some(Kind::Command),
                Some("tv_on" | "tv_input") => Some(Kind::Tv),
                _ => None,
            };
            if let Some(kind) = kind {
                change(fields.get_mut("a"), kind, f);
            }
            if key == "source" || key == "of" {
                let kind = match fields.get("kind").and_then(Value::as_str) {
                    Some("timer") => Some(Kind::Timer),
                    Some("output") => Some(Kind::Output),
                    _ => None,
                };
                if let Some(kind) = kind {
                    change(fields.get_mut("which"), kind, f);
                }
            }
            if key == "row" {
                change(fields.get_mut("action"), Kind::Action, f);
                change(fields.get_mut("playlist"), Kind::Playlist, f);
            }
            if key == "place"
                && let Some(Value::Array(on)) = fields.get_mut("outputs")
            {
                for id in on {
                    change(Some(id), Kind::Output, f);
                }
            }
        }
    });
}

/// Runs `f` on every name and path.
fn names(value: &mut Value, f: &mut dyn FnMut(Name, &mut String)) {
    let mut change = |place: Option<&mut Value>, name| {
        if let Some(Value::String(text)) = place
            && !text.is_empty()
        {
            f(name, text);
        }
    };
    walk(value, "", &mut |key, value| match value {
        Value::Object(fields) => {
            let name = match step_kind(fields).as_deref() {
                Some("play_background" | "play_sound" | "when video") => Some(Name::File),
                Some("set_layout") => Some(Name::Layout),
                Some("set_variable") => Some(Name::Variable),
                Some("open_show" | "start_show") => Some(Name::Show),
                Some("show_presentation") => Some(Name::Presentation),
                Some("start_loop") => Some(Name::Folder),
                _ => None,
            };
            if let Some(name) = name {
                change(fields.get_mut("text"), name);
            }
            if (key == "source" || key == "of")
                && fields.get("kind").and_then(Value::as_str) == Some("variable")
            {
                change(fields.get_mut("name"), Name::Variable);
            }
            // The design a song keeps with it.
            if key == "template" || key == "credits_template" {
                change(fields.get_mut("name"), Name::Template);
            }
        }
        Value::String(_) => match key {
            "path" | "audio" | "file" => change(Some(value), Name::File),
            "template" => change(Some(value), Name::Template),
            "font" => change(Some(value), Name::Font),
            _ => {}
        },
        _ => {}
    });
}

/// The names in curly brackets anywhere in `value`.
fn in_brackets(value: &mut Value, out: &mut HashSet<String>) {
    walk(value, "", &mut |_, value| {
        if let Value::String(text) = value {
            for piece in text.split('{').skip(1) {
                if let Some((name, _)) = piece.split_once('}') {
                    out.insert(name.trim().to_string());
                }
            }
        }
    });
}

/// `thing` as JSON that was text once, so numbers compare as they do after
/// reading.
fn plain(thing: &impl Serialize) -> Value {
    serde_json::to_string(thing)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// The same, as this build writes it.
fn tidy<T: Serialize + DeserializeOwned>(value: &Value) -> Option<Value> {
    Some(plain(&serde_json::from_value::<T>(value.clone()).ok()?))
}

fn item_value(item: &Item) -> Value {
    plain(&ItemData::from_core(item, &|p| p.to_string()))
}

fn design_value(design: &Template) -> Value {
    plain(&TemplateData::from_core(design, &|p| p.to_string()))
}

fn to_item(value: &Value) -> Option<Item> {
    let data: ItemData = serde_json::from_value(value.clone()).ok()?;
    Some(data.into_core(&|p| p.to_string()))
}

fn to_design(value: &Value) -> Option<Template> {
    let data: TemplateData = serde_json::from_value(value.clone()).ok()?;
    Some(data.into_core(&|p| p.to_string()))
}

/// The name in a path of any system.
fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn stem(path: &str) -> &str {
    let name = base_name(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

fn is_address(path: &str) -> bool {
    path.contains("://") || path.starts_with("data:")
}

fn text_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn id_of(value: &Value) -> u32 {
    value.get("id").and_then(Value::as_u64).unwrap_or_default() as u32
}

/// The layout's name, from its id.
fn layout_name(id: &str) -> String {
    match id.strip_prefix(CUSTOM) {
        Some(name) => name.to_string(),
        None => builtin_layouts()
            .into_iter()
            .find(|l| l.id == id)
            .map_or_else(|| id.to_string(), |l| l.name),
    }
}

/// The layout's id, from its name.
fn layout_id(name: &str) -> String {
    builtin_layouts()
        .into_iter()
        .find(|l| l.name == name)
        .map_or_else(|| format!("{CUSTOM}{name}"), |l| l.id)
}

/// `name`, or with a number after it if `taken` says it isn't free.
fn free(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut out = name.to_string();
    let mut n = 2;
    while taken(&out) {
        out = format!("{name} ({n})");
        n += 1;
    }
    out
}

/// What is told about one thing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// What it is: "Song", "Font" and so on.
    pub kind: &'static str,
    /// Its name.
    pub name: String,
    /// What to do or know about it; can be empty.
    pub more: String,
}

fn note(kind: &'static str, name: impl Into<String>, more: impl Into<String>) -> Note {
    Note {
        kind,
        name: name.into(),
        more: more.into(),
    }
}

/// How far a long copy is, and whether to stop it.
pub type Step<'a> = &'a dyn Fn(u64) -> bool;

fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "stopped")
}

fn copy(from: &mut dyn Read, to: &mut dyn Write, step: Step) -> io::Result<()> {
    let mut piece = vec![0; 1 << 20];
    loop {
        let read = from.read(&mut piece)?;
        if read == 0 {
            return Ok(());
        }
        to.write_all(&piece[..read])?;
        if !step(read as u64) {
            return Err(stopped());
        }
    }
}

/// A run of show with what it uses, ready to be written.
#[derive(Debug, Clone)]
pub struct Export {
    contents: Contents,
}

/// What to put in an [`Export`].
#[derive(Debug, Clone, Copy)]
pub struct Sources<'a> {
    /// The run of show.
    pub show: &'a Presentation,
    /// This computer's settings, for the actions and so on.
    pub settings: &'a Settings,
    /// The library's folder.
    pub library: &'a Path,
    /// Also the timers, messages, overlays, actions, playlists, sounds and
    /// variables
    /// that nothing in the show starts by itself.
    pub by_hand: bool,
    /// This Lucerna's version.
    pub made_with: &'a str,
}

/// Endings of what always goes along: pictures and tables.
const SMALL: [&str; 11] = [
    "png", "jpg", "jpeg", "webp", "bmp", "gif", "svg", "tif", "tiff", "csv", "txt",
];

/// The files used, each once.
struct Files<'a> {
    library: &'a Path,
    all: Vec<Used>,
}

impl Files<'_> {
    /// What stands for the file at `path`.
    fn stand_in(&mut self, path: &str) -> String {
        if is_address(path) {
            return path.to_string();
        }
        let place = self.all.iter().position(|u| u.from == path);
        let place = place.unwrap_or_else(|| {
            let name = base_name(path).to_string();
            let ending = name.rsplit_once('.').map(|(_, e)| e.to_lowercase());
            self.all.push(Used {
                small: ending.is_some_and(|e| SMALL.contains(&e.as_str())),
                size: fs::metadata(path)
                    .ok()
                    .filter(|m| m.is_file())
                    .map(|m| m.len()),
                own: Path::new(path).starts_with(self.library),
                from: path.to_string(),
                inside: false,
                name,
            });
            self.all.len() - 1
        });
        format!("{INSIDE}{place}")
    }
}

impl Export {
    /// Puts together what the show uses.
    pub fn new(from: Sources) -> Export {
        let Sources {
            show,
            settings,
            library: folder,
            by_hand,
            made_with,
        } = from;
        let mut c = Contents {
            version: VERSION,
            schema_version: CURRENT_VERSION,
            made_with: made_with.into(),
            name: show.name.clone(),
            show: plain(&PresentationFile::from_core(show, |p| p.to_string()))["presentation"]
                .take(),
            ..Contents::default()
        };
        // Everything there is, as JSON.
        let entries = library::list(folder);
        let all_templates = values(&templates::list(&folder.join("Templates")));
        let all_layouts = values(&templates::list(&folder.join("Layouts")));
        let all_designs = values(&templates::list(&folder.join("Overlays")));
        let settings_value = plain(settings);
        let list = |key: &str| -> Vec<Value> {
            settings_value[key].as_array().cloned().unwrap_or_default()
        };
        let lists: HashMap<Kind, Vec<Value>> = [
            (Kind::Action, "sequences"),
            (Kind::Playlist, "playlists"),
            (Kind::Timer, "timers"),
            (Kind::Message, "messages"),
            (Kind::Overlay, "overlays"),
            (Kind::Command, "commands"),
        ]
        .into_iter()
        .map(|(kind, key)| (kind, list(key)))
        .collect();

        // From the show on, whatever something uses comes along too.
        let mut wanted: Vec<Value> = vec![c.show.clone()];
        let mut have: HashSet<(Kind, u32)> = HashSet::new();
        let mut have_named: HashSet<(&'static str, String)> = HashSet::new();
        let mut brackets = HashSet::new();
        for item in &show.items {
            if let Some(id) = item.library_id.as_deref()
                && have_named.insert(("presentation", id.to_string()))
                && let Some(found) = library::find(folder, id)
            {
                let found = item_value(&found);
                c.library.push(found.clone());
                wanted.push(found);
            }
        }
        for output in &settings.outputs {
            let Some(id) = &output.layout else {
                continue;
            };
            let name = layout_name(id);
            c.on_outputs.push((output.name.clone(), name.clone()));
            if have_named.insert(("layout", name.clone()))
                && let Some(found) = by_name(&all_layouts, &name)
            {
                c.layouts.push(found.clone());
                wanted.push(found.clone());
            }
        }
        if by_hand {
            for (kind, list) in &lists {
                // Commands only go along with the actions that send them.
                if *kind == Kind::Command {
                    continue;
                }
                for value in list.iter().filter(|v| v["hidden"] != Value::Bool(true)) {
                    let mut step = json!({"a": id_of(value), "b": 0, "text": "", "value": ""});
                    step["kind"] = match kind {
                        Kind::Action => "run_action",
                        Kind::Timer => "start_timer",
                        Kind::Message => "show_message",
                        Kind::Playlist => "play_playlist",
                        _ => "overlay_on",
                    }
                    .into();
                    wanted.push(step);
                }
            }
            c.sounds = list("sound_pads");
        }
        while let Some(mut value) = wanted.pop() {
            in_brackets(&mut value, &mut brackets);
            let mut more = Vec::new();
            numbers(&mut value, &mut |kind, id| {
                if have.insert((kind, id)) {
                    more.push((kind, id));
                }
                id
            });
            for (kind, id) in more {
                let named = |all: Vec<(u32, &String)>| {
                    let found = all.into_iter().find(|(n, _)| *n == id);
                    found.map(|(_, name)| name.clone()).unwrap_or_default()
                };
                match kind {
                    Kind::Output => {
                        let all = settings.outputs.iter().map(|o| (o.id, &o.name));
                        c.outputs.insert(id, named(all.collect()));
                    }
                    Kind::Look => {
                        let all = settings.looks.iter().map(|o| (o.id, &o.name));
                        c.looks.insert(id, named(all.collect()));
                    }
                    Kind::Tv => {
                        let groups = settings.tv_groups.iter().map(|o| (o.id, &o.name));
                        let all = settings.tvs.iter().map(|o| (o.id, &o.name)).chain(groups);
                        c.tvs.insert(id, named(all.collect()));
                    }
                    kind => {
                        let Some(found) = lists[&kind].iter().find(|v| id_of(v) == id) else {
                            continue;
                        };
                        wanted.push(found.clone());
                        let list = match kind {
                            Kind::Action => &mut c.actions,
                            Kind::Playlist => &mut c.playlists,
                            Kind::Timer => &mut c.timers,
                            Kind::Message => &mut c.messages,
                            Kind::Overlay => &mut c.overlays,
                            _ => &mut c.commands,
                        };
                        list.push(found.clone());
                        if kind == Kind::Overlay
                            && let Some(design) = by_name(&all_designs, text_of(found, "name"))
                        {
                            c.overlay_designs.push(design.clone());
                            wanted.push(design.clone());
                        }
                    }
                }
            }
            names(&mut value, &mut |name, text| match name {
                Name::Template => {
                    if have_named.insert(("template", text.clone()))
                        && let Some(found) = by_name(&all_templates, text)
                    {
                        c.templates.push(found.clone());
                        wanted.push(found.clone());
                    }
                }
                Name::Layout => {
                    let name = layout_name(text);
                    if have_named.insert(("layout", name.clone()))
                        && let Some(found) = by_name(&all_layouts, &name)
                    {
                        c.layouts.push(found.clone());
                        wanted.push(found.clone());
                    }
                }
                Name::Presentation => {
                    let entry = entries.iter().find(|e| e.path == Path::new(text.as_str()));
                    if let Some(entry) = entry
                        && have_named.insert(("presentation", entry.library_id.clone()))
                        && let Ok(found) = library::open(&entry.path)
                    {
                        let found = item_value(&found);
                        c.library.push(found.clone());
                        wanted.push(found);
                    }
                }
                Name::Font => {
                    c.fonts.insert(text.clone());
                }
                Name::Variable => {
                    brackets.insert(text.clone());
                }
                Name::File | Name::Show | Name::Folder => {}
            });
        }
        c.variables = list("variables")
            .into_iter()
            .filter(|v| by_hand || brackets.contains(text_of(v, "name")))
            .collect();
        // In the order they have here.
        for (kind, list) in [
            (Kind::Action, &mut c.actions),
            (Kind::Playlist, &mut c.playlists),
            (Kind::Timer, &mut c.timers),
            (Kind::Message, &mut c.messages),
            (Kind::Overlay, &mut c.overlays),
            (Kind::Command, &mut c.commands),
        ] {
            let place = |v: &Value| lists[&kind].iter().position(|l| id_of(l) == id_of(v));
            list.sort_by_key(place);
        }
        for command in &mut c.commands {
            if has_secret(command) {
                c.secrets.push(text_of(command, "name").into());
                command["extra"] = "".into();
            }
        }
        // Paths become stand-ins.
        let mut files = Files {
            library: folder,
            all: Vec::new(),
        };
        for value in c.everything() {
            names(value, &mut |name, text| match name {
                Name::File => *text = files.stand_in(text),
                Name::Presentation => {
                    let entry = entries.iter().find(|e| e.path == Path::new(text.as_str()));
                    if let Some(entry) = entry {
                        *text = format!("{IN_LIBRARY}{}", entry.library_id);
                    }
                }
                _ => {}
            });
        }
        c.files = files.all;
        let mut export = Export { contents: c };
        export.with_media(false);
        export
    }

    /// Takes the videos and sounds along, or only pictures and tables.
    pub fn with_media(&mut self, all: bool) {
        for file in &mut self.contents.files {
            file.inside = file.size.is_some() && (all || file.small || file.own);
        }
    }

    /// The run of show's name.
    pub fn name(&self) -> &str {
        &self.contents.name
    }

    /// How many bytes of files go along.
    pub fn size(&self) -> u64 {
        let inside = self.contents.files.iter().filter(|f| f.inside);
        inside.filter_map(|f| f.size).sum()
    }

    /// How many videos and sounds there are, and their bytes.
    pub fn media(&self) -> (usize, u64) {
        let files = self.contents.files.iter();
        let media = files.filter(|f| !f.small && !f.own && f.size.is_some());
        media.fold((0, 0), |(n, bytes), f| {
            (n + 1, bytes + f.size.unwrap_or_default())
        })
    }

    /// What goes along.
    pub fn inside(&self) -> Vec<Note> {
        let c = &self.contents;
        // Songs that are only in the run of show, not in the library, too.
        let items = c.show["items"].as_array().into_iter().flatten();
        let only = items.filter(|item| {
            let id = text_of(item, "library_id");
            item.get("row").is_none_or(Value::is_null)
                && !c.library.iter().any(|l| text_of(l, "library_id") == id)
        });
        let mut out = vec![note("Run of show", &c.name, "")];
        out.extend(only.map(|item| note(item_kind(item), text_of(item, "name"), "")));
        out.extend(c.things());
        out
    }

    /// What the other computer has to have or needs set up.
    pub fn needs(&self) -> Vec<Note> {
        let needs = self.contents.needs();
        needs.iter().map(|n| n.told(&self.contents)).collect()
    }

    /// Writes the file. `step` hears of every piece written and says whether
    /// to go on.
    pub fn write(&self, path: &Path, step: Step) -> Result<(), StorageError> {
        let part = crate::write::temp_path(path);
        let done = self
            .write_to(&part, step)
            .and_then(|()| fs::rename(&part, path));
        done.map_err(|e| {
            let _ = fs::remove_file(&part);
            StorageError::io(e, path)
        })
    }

    fn write_to(&self, path: &Path, step: Step) -> io::Result<()> {
        let mut zip = ZipWriter::new(File::create(path)?);
        let packed = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file("contents.json", packed)?;
        zip.write_all(&serde_json::to_vec(&self.contents)?)?;
        // Pictures and videos are packed already.
        let stored = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .large_file(true);
        for (n, file) in self.contents.files.iter().enumerate() {
            if file.inside {
                zip.start_file(format!("files/{n}"), stored)?;
                copy(&mut File::open(&file.from)?, &mut zip, step)?;
            }
        }
        zip.finish()?.sync_all()
    }
}

fn values(designs: &[Template]) -> Vec<Value> {
    designs.iter().map(design_value).collect()
}

fn by_name<'a>(all: &'a [Value], name: &str) -> Option<&'a Value> {
    all.iter().find(|v| text_of(v, "name") == name)
}

fn item_kind(item: &Value) -> &'static str {
    match item.get("song") {
        Some(_) => "Song",
        None => "Presentation",
    }
}

/// Whether a command has a password or header.
fn has_secret(command: &Value) -> bool {
    matches!(text_of(command, "kind"), "web" | "obs") && !text_of(command, "extra").is_empty()
}

/// Something that isn't in the file but that the show uses.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Need {
    File(usize),
    Font(String),
    Output(u32),
    Look(u32),
    Tv(u32),
    Password(String),
    Address(String),
    Folder(String),
    Show(String),
    Layout(String, String),
}

impl Need {
    fn told(&self, c: &Contents) -> Note {
        let of = |all: &BTreeMap<u32, String>, id| match all.get(id).map(String::as_str) {
            Some("") | None => "One that was deleted".to_string(),
            Some(name) => name.to_string(),
        };
        match self {
            Need::File(n) => {
                let file = &c.files[*n];
                match file.size {
                    Some(_) => note(
                        "File",
                        &file.name,
                        format!("Copy it over. It was in {}", file.from),
                    ),
                    None => note(
                        "File",
                        &file.name,
                        format!(
                            "It was already missing where this was exported: {}",
                            file.from
                        ),
                    ),
                }
            }
            Need::Font(name) => note("Font", name, "Install it, or the words look different."),
            Need::Output(id) => note(
                "Output",
                of(&c.outputs, id),
                "Give an output this name in Outputs. Actions, messages or layouts use it.",
            ),
            Need::Look(id) => note("Look", of(&c.looks, id), "An action uses it."),
            Need::Tv(id) => note(
                "TV or projector",
                of(&c.tvs, id),
                "Actions control it. Set it up in Setup, TVs and projectors.",
            ),
            Need::Password(name) => note(
                "Command",
                name,
                "Type its password or header again. Those are never exported.",
            ),
            Need::Address(address) => note("Internet", address, "It plays only while online."),
            Need::Folder(path) => note("Folder", path, "An action plays what is in this folder."),
            Need::Show(path) => note(
                "Run of show",
                stem(path),
                "An action opens it. Export that one too.",
            ),
            Need::Layout(output, layout) => note(
                "Layout",
                layout,
                format!("Pick it for the output \u{201c}{output}\u{201d} in Outputs."),
            ),
        }
    }
}

impl Contents {
    fn everything(&mut self) -> impl Iterator<Item = &mut Value> {
        std::iter::once(&mut self.show)
            .chain(&mut self.library)
            .chain(&mut self.templates)
            .chain(&mut self.layouts)
            .chain(&mut self.overlay_designs)
            .chain(&mut self.actions)
            .chain(&mut self.messages)
            .chain(&mut self.overlays)
            .chain(&mut self.playlists)
            .chain(&mut self.sounds)
    }

    /// Everything in here by name.
    fn things(&self) -> Vec<Note> {
        let mut out = Vec::new();
        for item in &self.library {
            out.push(note(item_kind(item), text_of(item, "name"), ""));
        }
        for (kind, list) in [
            ("Template", &self.templates),
            ("Layout", &self.layouts),
            ("Overlay", &self.overlays),
            ("Action", &self.actions),
            ("Timer", &self.timers),
            ("Message", &self.messages),
            ("Playlist", &self.playlists),
            ("Sound button", &self.sounds),
            ("Command", &self.commands),
            ("Variable", &self.variables),
        ] {
            out.extend(list.iter().map(|v| note(kind, text_of(v, "name"), "")));
        }
        let files = self.files.iter().filter(|f| f.inside);
        out.extend(files.map(|f| note("File", &f.name, "")));
        out
    }

    fn needs(&self) -> Vec<Need> {
        let mut out: Vec<Need> = Vec::new();
        let missing = self.files.iter().enumerate().filter(|(_, f)| !f.inside);
        out.extend(missing.map(|(n, _)| Need::File(n)));
        out.extend(self.fonts.iter().cloned().map(Need::Font));
        out.extend(self.outputs.keys().copied().map(Need::Output));
        out.extend(self.looks.keys().copied().map(Need::Look));
        out.extend(self.tvs.keys().copied().map(Need::Tv));
        out.extend(self.secrets.iter().cloned().map(Need::Password));
        let mut found: Vec<Need> = Vec::new();
        let mut copy = self.clone();
        for value in copy.everything() {
            names(value, &mut |name, text| {
                let need = match name {
                    Name::File if text.starts_with("http") => Need::Address(text.clone()),
                    Name::Folder => Need::Folder(text.clone()),
                    Name::Show => Need::Show(text.clone()),
                    _ => return,
                };
                if !found.contains(&need) {
                    found.push(need);
                }
            });
        }
        out.extend(found);
        let layouts = self.on_outputs.iter().cloned();
        out.extend(layouts.map(|(output, layout)| Need::Layout(output, layout)));
        out
    }
}

/// An exported run of show that was opened to look at.
#[derive(Debug, Clone)]
pub struct Package {
    path: PathBuf,
    contents: Contents,
}

/// This computer, as an exported run of show finds it.
#[derive(Clone, Copy)]
pub struct Here<'a> {
    /// Its settings.
    pub settings: &'a Settings,
    /// The folder with the runs of show.
    pub shows: &'a Path,
    /// The library's folder.
    pub library: &'a Path,
    /// The folder for videos, sounds and pictures that come along.
    pub media: &'a Path,
    /// The files with this name, in small letters, that the operator has.
    pub find: &'a dyn Fn(&str) -> Vec<PathBuf>,
    /// The fonts there are.
    pub fonts: &'a [String],
}

/// What opening an exported run of show will do.
#[derive(Debug, Clone, Default)]
pub struct Opening {
    path: PathBuf,
    /// What will be added.
    pub added: Vec<Note>,
    /// What is here already, the same.
    pub same: Vec<Note>,
    /// What is added under another name, since what is here differs.
    pub renamed: Vec<Note>,
    /// What the operator has to do.
    pub to_do: Vec<Note>,
    /// How many bytes are copied.
    pub size: u64,
    show: Value,
    /// The run of show is here already.
    show_here: Option<PathBuf>,
    /// The items to add, and where the ones that are here are, by id.
    library: Vec<Value>,
    library_here: HashMap<String, PathBuf>,
    templates: Vec<Value>,
    layouts: Vec<Value>,
    overlay_designs: Vec<Value>,
    timers: Vec<Value>,
    actions: Vec<Value>,
    messages: Vec<Value>,
    overlays: Vec<Value>,
    playlists: Vec<Value>,
    sounds: Vec<Value>,
    commands: Vec<Value>,
    variables: Vec<Value>,
    /// The files to take out, by number.
    files: Vec<(usize, PathBuf)>,
}

/// A thing without its name and what may differ between computers: its number, whether
/// it is hidden, the folders its files are in and its passwords.
fn bare(value: &Value) -> Value {
    let mut value = value.clone();
    if has_secret(&value) {
        value["extra"] = "".into();
    }
    names(&mut value, &mut |name, text| match name {
        Name::File if !is_address(text) => *text = base_name(text).to_lowercase(),
        Name::Presentation | Name::Show => *text = stem(text).to_lowercase(),
        Name::Folder => *text = base_name(text).to_lowercase(),
        _ => {}
    });
    if let Value::Object(fields) = &mut value {
        for key in ["name", "library_id", "hidden", "tags"] {
            fields.remove(key);
        }
    }
    walk(&mut value, "", &mut |_, value| {
        if let Value::Object(fields) = value {
            fields.remove("id");
            // They are made from the song.
            if fields.contains_key("song") {
                fields.remove("slides");
            }
        }
    });
    value
}

/// Keeps count of what happens to each thing.
#[derive(Default)]
struct Told {
    added: Vec<Note>,
    same: Vec<Note>,
    renamed: Vec<Note>,
}

impl Told {
    fn renamed(&mut self, kind: &'static str, from: &str, to: &str) {
        let more = format!("It differs from \u{201c}{from}\u{201d} on this computer.");
        self.renamed.push(note(kind, to, more));
    }
}

/// Finds a place for each of `carried` among `local`, which go by name.
/// Gives those to add, under a free name, and what each name becomes.
fn settle(
    kind: &'static str,
    carried: &[Value],
    local: &[Value],
    told: &mut Told,
) -> (Vec<Value>, HashMap<String, String>) {
    let mut add: Vec<Value> = Vec::new();
    let mut became = HashMap::new();
    for value in carried {
        let name = text_of(value, "name");
        let is = |v: &Value, name: &str| text_of(v, "name").eq_ignore_ascii_case(name);
        let taken = local.iter().any(|l| is(l, name));
        // It may have got another name the last time.
        let mut there = local.iter().filter(|l| is_named(text_of(l, "name"), name));
        if let Some(same) = there.find(|l| bare(l) == bare(value)) {
            became.insert(name.to_string(), text_of(same, "name").to_string());
            told.same.push(note(kind, name, ""));
            continue;
        }
        let new = free(name, |n| local.iter().chain(&add).any(|v| is(v, n)));
        if taken {
            told.renamed(kind, name, &new);
        } else {
            told.added.push(note(kind, &new, ""));
        }
        let mut value = value.clone();
        value["name"] = new.clone().into();
        became.insert(name.to_string(), new);
        add.push(value);
    }
    (add, became)
}

/// Gives what [`settle`] adds numbers of their own, and says what each
/// number in the file becomes here.
fn number(
    carried: &[Value],
    local: &[Value],
    add: &mut [Value],
    became: &HashMap<String, String>,
    // The highest id that was ever in use here.
    last: u32,
) -> HashMap<u32, u32> {
    let first = local.iter().map(id_of).fold(last, u32::max) + 1;
    for (id, value) in (first..).zip(add.iter_mut()) {
        value["id"] = id.into();
    }
    let mut ids = HashMap::new();
    for value in carried {
        let Some(name) = became.get(text_of(value, "name")) else {
            continue;
        };
        let new = add.iter().find(|v| text_of(v, "name") == name);
        let there = || {
            let mut same = local.iter().filter(|l| text_of(l, "name") == name);
            let best = same.clone().find(|l| bare(l) == bare(value));
            best.or_else(|| same.next())
        };
        if let Some(found) = new.or_else(there) {
            ids.insert(id_of(value), id_of(found));
        }
    }
    ids
}

impl Package {
    /// Reads what is in the file at `path`.
    pub fn open(path: &Path) -> Result<Package, StorageError> {
        let file = File::open(path).map_err(|e| StorageError::io(e, path))?;
        let mut zip = ZipArchive::new(file).map_err(StorageError::corrupt)?;
        let inside = zip
            .by_name("contents.json")
            .map_err(StorageError::corrupt)?;
        let value: Value =
            serde_json::from_reader(inside.take(LARGEST)).map_err(StorageError::corrupt)?;
        let found = value["version"].as_u64().unwrap_or_default();
        if found > VERSION {
            return Err(StorageError::TooNew {
                found,
                supported: VERSION,
            });
        }
        let mut c: Contents = serde_json::from_value(value).map_err(StorageError::corrupt)?;
        // Brings what an older version wrote up to this one.
        let schema = c.schema_version;
        let bring = |value: &mut Value, what: &str| -> Result<(), StorageError> {
            let whole = json!({"schema_version": schema, what: value.take()});
            *value = migrate::to_current(whole, migrate::MIGRATIONS)?[what].take();
            Ok(())
        };
        bring(&mut c.show, "presentation")?;
        for item in &mut c.library {
            bring(item, "presentation")?;
        }
        let broken = || StorageError::Corrupt("a part of it can\u{2019}t be read".into());
        c.library = tidied::<ItemData>(&c.library).ok_or_else(broken)?;
        c.templates = tidied::<TemplateData>(&c.templates).ok_or_else(broken)?;
        c.layouts = tidied::<TemplateData>(&c.layouts).ok_or_else(broken)?;
        c.overlay_designs = tidied::<TemplateData>(&c.overlay_designs).ok_or_else(broken)?;
        c.timers = tidied::<TimerSetting>(&c.timers).ok_or_else(broken)?;
        c.actions = tidied::<SequenceSetting>(&c.actions).ok_or_else(broken)?;
        c.messages = tidied::<MessageSetting>(&c.messages).ok_or_else(broken)?;
        c.overlays = tidied::<OverlaySetting>(&c.overlays).ok_or_else(broken)?;
        c.playlists = tidied::<PlaylistSetting>(&c.playlists).ok_or_else(broken)?;
        c.sounds = tidied::<SoundPad>(&c.sounds).ok_or_else(broken)?;
        c.commands = tidied::<CommandSetting>(&c.commands).ok_or_else(broken)?;
        c.variables = tidied::<VariableSetting>(&c.variables).ok_or_else(broken)?;
        for n in 0..c.files.len() {
            let there = zip.by_name(&format!("files/{n}")).is_ok();
            c.files[n].inside &= there;
        }
        Ok(Package {
            path: path.to_path_buf(),
            contents: c,
        })
    }

    /// The run of show's name.
    pub fn name(&self) -> &str {
        &self.contents.name
    }

    /// Whether the file at `path` is the one inside with this number.
    fn is_same(&self, n: usize, path: &Path) -> bool {
        let file = &self.contents.files[n];
        let size = fs::metadata(path).ok().map(|m| m.len());
        if size.is_none() || size != file.size {
            return false;
        }
        if !file.inside || size.is_some_and(|s| s > COMPARED) {
            return true;
        }
        let same = || -> io::Result<bool> {
            let mut zip = ZipArchive::new(File::open(&self.path)?)?;
            let mut inside = Vec::new();
            zip.by_name(&format!("files/{n}"))?
                .read_to_end(&mut inside)?;
            Ok(fs::read(path)? == inside)
        };
        same().unwrap_or(false)
    }

    /// Finds each file a place. Those that aren't anywhere keep the path
    /// they had.
    fn settle_files(&self, here: &Here, out: &mut Opening) -> Vec<String> {
        let folder = shows::file_stem(&self.contents.name);
        let mut taken: HashSet<PathBuf> = HashSet::new();
        let mut paths = Vec::new();
        for (n, file) in self.contents.files.iter().enumerate() {
            let there = PathBuf::from(&file.from);
            let mut there: Vec<PathBuf> = if there.is_absolute() {
                vec![there]
            } else {
                Vec::new()
            };
            there.extend((here.find)(&file.name.to_lowercase()));
            let found = there.into_iter().find(|p| self.is_same(n, p));
            if let Some(found) = found {
                paths.push(found.to_string_lossy().into_owned());
                continue;
            }
            if !file.inside {
                paths.push(file.from.clone());
                let need = Need::File(n).told(&self.contents);
                out.to_do.push(need);
                continue;
            }
            let into = match file.own {
                true => here.library.join("Slides").join(&folder),
                false => here.media.join(&folder),
            };
            // The name is from another computer: only a name, never a path.
            let name = shows::file_stem(base_name(&file.name));
            let (stem, ending) = match name.rsplit_once('.') {
                Some((stem, ending)) => (stem.to_string(), format!(".{ending}")),
                None => (name.clone(), String::new()),
            };
            let mut to = into.join(&name);
            let mut again = 2;
            let mut known = false;
            while taken.contains(&to) || to.exists() {
                if self.is_same(n, &to) {
                    known = true;
                    break;
                }
                to = into.join(format!("{stem} {again}{ending}"));
                again += 1;
            }
            paths.push(to.to_string_lossy().into_owned());
            if !known {
                taken.insert(to.clone());
                out.size += file.size.unwrap_or_default();
                out.added.push(note("File", &file.name, ""));
                out.files.push((n, to));
            }
        }
        paths
    }

    /// Works out what opening it here will do.
    pub fn plan(&self, here: &Here) -> Result<Opening, StorageError> {
        let mut out = Opening {
            path: self.path.clone(),
            ..Opening::default()
        };
        let paths = self.settle_files(here, &mut out);
        let mut c = self.contents.clone();
        for value in c.everything() {
            names(value, &mut |name, text| {
                if name == Name::File
                    && let Some(n) = text.strip_prefix(INSIDE)
                    && let Some(path) = n.parse().ok().and_then(|n: usize| paths.get(n))
                {
                    *text = path.clone();
                }
            });
        }
        let settings = here.settings;
        let last = settings.last_id;
        let whole = plain(settings);
        let local = |key: &str| whole[key].as_array().cloned().unwrap_or_default();
        let mut told = Told::default();
        let mut ids: HashMap<Kind, HashMap<u32, u32>> = HashMap::new();

        // What stays on each computer goes by its name.
        let groups = settings.tv_groups.iter().map(|t| (t.id, t.name.clone()));
        let tvs = settings.tvs.iter().map(|t| (t.id, t.name.clone()));
        for (kind, names, there) in [
            (
                Kind::Output,
                &c.outputs,
                pairs(settings.outputs.iter().map(|o| (o.id, o.name.clone()))),
            ),
            (
                Kind::Look,
                &c.looks,
                pairs(settings.looks.iter().map(|l| (l.id, l.name.clone()))),
            ),
            (Kind::Tv, &c.tvs, pairs(tvs.chain(groups))),
        ] {
            let mut map = HashMap::new();
            for (id, name) in names {
                let same = there.iter().find(|(_, n)| n.eq_ignore_ascii_case(name));
                map.insert(*id, same.map_or(NOWHERE | id, |(id, _)| *id));
            }
            ids.insert(kind, map);
        }

        for (kind, word, carried, key, add) in [
            (Kind::Timer, "Timer", &c.timers, "timers", &mut out.timers),
            (
                Kind::Command,
                "Command",
                &c.commands,
                "commands",
                &mut out.commands,
            ),
            (
                Kind::Playlist,
                "Playlist",
                &c.playlists,
                "playlists",
                &mut out.playlists,
            ),
        ] {
            let there = local(key);
            let (mut new, became) = settle(word, carried, &there, &mut told);
            ids.insert(kind, number(carried, &there, &mut new, &became, last));
            *add = new;
        }
        let sounds = local("sound_pads");
        let (mut new, became) = settle("Sound button", &c.sounds, &sounds, &mut told);
        number(&c.sounds, &sounds, &mut new, &became, last);
        out.sounds = new;
        for value in &c.variables {
            let name = text_of(value, "name");
            match by_name(&local("variables"), name) {
                None => {
                    told.added.push(note("Variable", name, ""));
                    out.variables.push(value.clone());
                }
                Some(there) if there["value"] == value["value"] => {
                    told.same.push(note("Variable", name, ""));
                }
                // Another name would leave the words that show it behind.
                Some(there) => out.to_do.push(note(
                    "Variable",
                    name,
                    format!(
                        "It is \u{201c}{}\u{201d} here and stays so. In the export it was \
                         \u{201c}{}\u{201d}.",
                        text_of(there, "value"),
                        text_of(value, "value")
                    ),
                )),
            }
        }

        // Designs: they show timers and other outputs.
        translate(&mut c.templates, &ids);
        translate(&mut c.layouts, &ids);
        translate(&mut c.overlay_designs, &ids);
        let folder = |name: &str| values(&templates::list(&here.library.join(name)));
        let (new, templates_became) =
            settle("Template", &c.templates, &folder("Templates"), &mut told);
        out.templates = new;
        let mut layouts = folder("Layouts");
        for own in builtin_layouts() {
            if by_name(&layouts, &own.name).is_none() {
                layouts.push(design_value(&Template {
                    slide: own.to_design(),
                    name: own.name,
                }));
            }
        }
        let (new, layouts_became) = settle("Layout", &c.layouts, &layouts, &mut told);
        out.layouts = new;
        let rename = |value: &mut Value| {
            names(value, &mut |name, text| match name {
                Name::Template => {
                    if let Some(new) = templates_became.get(text) {
                        *text = new.clone();
                    }
                }
                Name::Layout => {
                    if let Some(new) = layouts_became.get(&layout_name(text)) {
                        *text = layout_id(new);
                    }
                }
                _ => {}
            });
        };

        translate(&mut c.messages, &ids);
        c.messages.iter_mut().for_each(rename);
        let there = local("messages");
        let (mut new, became) = settle("Message", &c.messages, &there, &mut told);
        ids.insert(
            Kind::Message,
            number(&c.messages, &there, &mut new, &became, last),
        );
        out.messages = new;

        // An overlay is its settings and its design.
        translate(&mut c.overlays, &ids);
        let joined = |settings: &[Value], designs: &[Value]| -> Vec<Value> {
            let with = |v: &Value| {
                let mut v = v.clone();
                v["design"] = by_name(designs, text_of(&v, "name"))
                    .map_or(Value::Null, |d| d["slide"].clone());
                v
            };
            settings.iter().map(with).collect()
        };
        let carried = joined(&c.overlays, &c.overlay_designs);
        let there = joined(&local("overlays"), &folder("Overlays"));
        let (mut new, became) = settle("Overlay", &carried, &there, &mut told);
        ids.insert(
            Kind::Overlay,
            number(&carried, &there, &mut new, &became, last),
        );
        for value in &mut new {
            let design = value["design"].take();
            if !design.is_null() {
                let design = json!({"name": text_of(value, "name"), "slide": design});
                out.overlay_designs.push(design);
            }
        }
        out.overlays = new;

        // Actions can run each other: all count as here until one differs.
        c.actions.iter_mut().for_each(rename);
        let named: HashMap<String, String> = c
            .library
            .iter()
            .map(|v| (text_of(v, "library_id").into(), text_of(v, "name").into()))
            .collect();
        let there = local("sequences");
        let carried = c.actions.clone();
        let mut map: HashMap<u32, u32> = HashMap::new();
        let known = |action: &Value| {
            let name = text_of(action, "name").to_string();
            let all = there.iter();
            all.filter(move |l| is_named(text_of(l, "name"), &name))
        };
        for action in &carried {
            let same = known(action).next();
            map.insert(id_of(action), same.map_or(NOWHERE | id_of(action), id_of));
        }
        let mut rounds = 0;
        loop {
            ids.insert(Kind::Action, map.clone());
            let mut now = carried.clone();
            translate(&mut now, &ids);
            for action in &mut now {
                // By name until the library is settled.
                names(action, &mut |name, text| {
                    if name == Name::Presentation
                        && let Some(id) = text.strip_prefix(IN_LIBRARY)
                        && let Some(name) = named.get(id)
                    {
                        *text = name.clone();
                    }
                });
            }
            let mut settled = true;
            for (old, now) in carried.iter().zip(&now) {
                let id = id_of(old);
                if map[&id] & NOWHERE != 0 {
                    continue;
                }
                let now = bare(now);
                let mut same = known(old).filter(|l| bare(l) == now).map(id_of);
                // The one it was taken for, or another that fits.
                let same = match same.clone().any(|l| l == map[&id]) {
                    true => Some(map[&id]),
                    false => same.next().filter(|_| rounds < 20),
                };
                let new = same.unwrap_or(NOWHERE | id);
                settled &= new == map[&id];
                map.insert(id, new);
            }
            rounds += 1;
            if settled {
                break;
            }
        }
        let mut next = there.iter().map(id_of).fold(last, u32::max) + 1;
        let mut new = Vec::new();
        for action in &carried {
            let name = text_of(action, "name").to_string();
            if map[&id_of(action)] & NOWHERE == 0 {
                told.same.push(note("Action", name, ""));
                continue;
            }
            let is = |v: &Value, n: &str| text_of(v, "name").eq_ignore_ascii_case(n);
            let free = free(&name, |n| there.iter().chain(&new).any(|v| is(v, n)));
            if there.iter().any(|v| is(v, &name)) {
                told.renamed("Action", &name, &free);
            } else {
                told.added.push(note("Action", &free, ""));
            }
            map.insert(id_of(action), next);
            let mut action = action.clone();
            action["name"] = free.into();
            action["id"] = next.into();
            next += 1;
            new.push(action);
        }
        ids.insert(Kind::Action, map);
        translate(&mut new, &ids);
        out.actions = new;

        // The library, by its own ids or else by name.
        translate(&mut c.library, &ids);
        c.library.iter_mut().for_each(rename);
        let entries = library::list(here.library);
        let mut became: HashMap<String, String> = HashMap::new();
        // What the songs and presentations are called here, by id.
        let mut called: HashMap<String, String> = HashMap::new();
        let mut taken: Vec<String> = Vec::new();
        for item in &c.library {
            let (id, name) = (text_of(item, "library_id"), text_of(item, "name"));
            let kind = item_kind(item);
            let mut there = entries
                .iter()
                .filter(|e| e.library_id == id || (is_named(&e.name, name) && e.kind == kind));
            let clash = there
                .clone()
                .any(|e| e.library_id == id || e.name.eq_ignore_ascii_case(name));
            let same = there.find(|e| {
                library::open(&e.path).is_ok_and(|found| bare(&item_value(&found)) == bare(item))
            });
            if let Some(same) = same {
                became.insert(id.into(), same.library_id.clone());
                called.insert(same.library_id.clone(), same.name.clone());
                out.library_here
                    .insert(same.library_id.clone(), same.path.clone());
                told.same.push(note(kind, name, ""));
                continue;
            }
            let new_name = free(name, |n| {
                let all = entries.iter().map(|e| &e.name).chain(&taken);
                all.into_iter().any(|t| t.eq_ignore_ascii_case(n))
            });
            taken.push(new_name.clone());
            let mut new_id = id.to_string();
            let mut again = 2;
            while entries.iter().any(|e| e.library_id == new_id) {
                new_id = format!("{id}-{again}");
                again += 1;
            }
            if clash {
                told.renamed(kind, name, &new_name);
            } else {
                told.added.push(note(kind, &new_name, ""));
            }
            became.insert(id.into(), new_id.clone());
            called.insert(new_id.clone(), new_name.clone());
            let mut item = item.clone();
            item["library_id"] = new_id.into();
            item["name"] = new_name.into();
            out.library.push(item);
        }
        translate(std::slice::from_mut(&mut c.show), &ids);
        rename(&mut c.show);
        for item in c.show["items"].as_array_mut().into_iter().flatten() {
            if let Some(new) = became.get(text_of(item, "library_id")) {
                item["library_id"] = new.clone().into();
                if let Some(name) = called.get(new) {
                    item["name"] = name.clone().into();
                }
            }
        }
        let point = |value: &mut Value| {
            names(value, &mut |name, text| {
                if name == Name::Presentation
                    && let Some(id) = text.strip_prefix(IN_LIBRARY)
                    && let Some(new) = became.get(id)
                {
                    *text = format!("{IN_LIBRARY}{new}");
                }
            });
        };
        out.actions
            .iter_mut()
            .chain(&mut out.library)
            .chain(std::iter::once(&mut c.show))
            .for_each(point);
        // Runs of show that actions open go by their names too.
        let find_shows = |value: &mut Value| {
            names(value, &mut |name, text| {
                if name == Name::Show && !Path::new(text.as_str()).is_file() {
                    let there = here
                        .shows
                        .join(format!("{}.{}", stem(text), crate::EXTENSION));
                    if there.is_file() {
                        *text = there.to_string_lossy().into_owned();
                    }
                }
            });
        };
        out.actions.iter_mut().for_each(find_shows);
        out.library.iter_mut().for_each(find_shows);
        find_shows(&mut c.show);

        let whole = tidy::<PresentationFile>(&json!({
            "schema_version": CURRENT_VERSION,
            "presentation": c.show,
        }))
        .ok_or_else(|| StorageError::Corrupt("the run of show can\u{2019}t be read".into()))?;
        out.show = whole;
        // The show itself, also if it got a number the last time.
        let first = shows::file_stem(&c.name);
        let path = |name: &str| here.shows.join(format!("{name}.{}", crate::EXTENSION));
        let taken = path(&first).exists();
        let mut there = std::iter::once(path(&first))
            .chain((2..).map(|n| path(&format!("{first} {n}"))))
            .take_while(|p| p.exists());
        let same = there.find(|p| {
            crate::open(p).is_ok_and(|p| {
                let found = plain(&PresentationFile::from_core(&p, |p| p.to_string()));
                bare(&found["presentation"]) == bare(&out.show["presentation"])
            })
        });
        match same {
            Some(there) => {
                out.show_here = Some(there);
                told.same.push(note("Run of show", &c.name, ""));
            }
            _ => {
                let free = shows::free_path(here.shows, &c.name);
                let name = stem(&free.to_string_lossy()).to_string();
                if taken {
                    told.renamed("Run of show", &c.name, &name);
                } else {
                    told.added.push(note("Run of show", name, ""));
                }
            }
        }

        let has = |kind: Kind, id: &u32| ids[&kind].get(id).is_some_and(|i| i & NOWHERE == 0);
        for need in self.contents.needs() {
            let here_already = match &need {
                // Told above.
                Need::File(_) => true,
                Need::Font(name) => here.fonts.iter().any(|f| f.eq_ignore_ascii_case(name)),
                Need::Output(id) => has(Kind::Output, id),
                Need::Look(id) => has(Kind::Look, id),
                Need::Tv(id) => has(Kind::Tv, id),
                Need::Password(name) => !out
                    .commands
                    .iter()
                    .any(|v| stem_of_free(text_of(v, "name")) == name),
                Need::Address(_) => false,
                Need::Folder(path) => Path::new(path).is_dir(),
                Need::Show(path) => {
                    let name = format!("{}.{}", stem(path), crate::EXTENSION);
                    Path::new(path).is_file() || here.shows.join(name).is_file()
                }
                Need::Layout(output, layout) => {
                    let layout = layouts_became.get(layout).unwrap_or(layout);
                    let mut there = settings.outputs.iter();
                    there
                        .find(|o| o.name.eq_ignore_ascii_case(output))
                        .is_none_or(|o| {
                            let shown = o.layout.as_deref();
                            shown.is_some_and(|id| layout_name(id) == *layout)
                        })
                }
            };
            if !here_already {
                let need = match need {
                    Need::Layout(output, layout) => {
                        let new = layouts_became.get(&layout).cloned();
                        Need::Layout(output, new.unwrap_or(layout))
                    }
                    need => need,
                };
                out.to_do.push(need.told(&self.contents));
            }
        }
        out.added.extend(told.added);
        out.same = told.same;
        out.renamed = told.renamed;
        Ok(out)
    }
}

/// A name without the number that [`free`] puts after it.
fn stem_of_free(name: &str) -> &str {
    match name.rsplit_once(" (") {
        Some((stem, n)) if n.trim_end_matches(')').parse::<u32>().is_ok() => stem,
        _ => name,
    }
}

/// Whether something called `there` is `name`, maybe with a number after it.
fn is_named(there: &str, name: &str) -> bool {
    there.eq_ignore_ascii_case(name) || stem_of_free(there).eq_ignore_ascii_case(name)
}

fn pairs(all: impl Iterator<Item = (u32, String)>) -> Vec<(u32, String)> {
    all.collect()
}

fn tidied<T: Serialize + DeserializeOwned>(values: &[Value]) -> Option<Vec<Value>> {
    values.iter().map(tidy::<T>).collect()
}

/// Puts this computer's numbers in the place of the file's. Kinds that
/// aren't settled yet stay as they are.
fn translate(values: &mut [Value], ids: &HashMap<Kind, HashMap<u32, u32>>) {
    for value in values {
        numbers(value, &mut |kind, id| match ids.get(&kind) {
            Some(map) => map.get(&id).copied().unwrap_or(NOWHERE | id),
            None => id,
        });
    }
}

impl Opening {
    /// Adds the files, songs, designs and the run of show, and gives the
    /// file of that. The actions and so on wait for [`Opening::add_to`].
    /// `step` hears of every piece written and says whether to go on.
    pub fn write(&mut self, here: &Here, step: Step) -> Result<PathBuf, StorageError> {
        let mut new: Vec<PathBuf> = Vec::new();
        let done = self.write_all(here, step, &mut new);
        if done.is_err() {
            // As if nothing had happened.
            for file in new {
                let _ = fs::remove_file(file);
            }
        }
        done
    }

    fn write_all(
        &mut self,
        here: &Here,
        step: Step,
        new: &mut Vec<PathBuf>,
    ) -> Result<PathBuf, StorageError> {
        if !self.files.is_empty() {
            let file = File::open(&self.path).map_err(|e| StorageError::io(e, &self.path))?;
            let mut zip = ZipArchive::new(file).map_err(StorageError::corrupt)?;
            for (n, to) in &self.files {
                let mut take = || -> io::Result<()> {
                    if let Some(folder) = to.parent() {
                        fs::create_dir_all(folder)?;
                    }
                    let part = crate::write::temp_path(to);
                    let done = File::create(&part).and_then(|mut file| {
                        copy(&mut zip.by_name(&format!("files/{n}"))?, &mut file, step)
                    });
                    done.and_then(|()| fs::rename(&part, to)).inspect_err(|_| {
                        let _ = fs::remove_file(&part);
                    })
                };
                take().map_err(|e| StorageError::io(e, to))?;
                new.push(to.clone());
            }
        }
        for (designs, folder) in [
            (&self.templates, "Templates"),
            (&self.layouts, "Layouts"),
            (&self.overlay_designs, "Overlays"),
        ] {
            for design in designs.iter().filter_map(to_design) {
                new.push(templates::save(&here.library.join(folder), &design)?);
            }
        }
        let mut at = self.library_here.clone();
        for item in self.library.iter().filter_map(to_item) {
            let path = library::save(here.library, &item)?;
            at.extend(item.library_id.map(|id| (id, path.clone())));
            new.push(path);
        }
        // Now that every presentation has a file, steps can say which.
        let point = |value: &mut Value| {
            let mut any = false;
            names(value, &mut |name, text| {
                if name == Name::Presentation
                    && let Some(id) = text.strip_prefix(IN_LIBRARY)
                    && let Some(path) = at.get(id)
                {
                    *text = path.to_string_lossy().into_owned();
                    any = true;
                }
            });
            any
        };
        self.actions.iter_mut().for_each(|a| {
            point(a);
        });
        for item in &mut self.library {
            if point(item)
                && let Some(item) = to_item(item)
            {
                library::save(here.library, &item)?;
            }
        }
        point(&mut self.show);
        if let Some(path) = &self.show_here {
            return Ok(path.clone());
        }
        let file: PresentationFile =
            serde_json::from_value(self.show.clone()).map_err(StorageError::corrupt)?;
        let mut show = file.into_core(|p| p.to_string());
        let path = shows::free_path(here.shows, &show.name);
        show.name = stem(&path.to_string_lossy()).to_string();
        crate::save(&path, &show)?;
        new.push(path.clone());
        Ok(path)
    }

    /// Adds the actions, timers and so on to `settings`.
    pub fn add_to(&self, settings: &mut Settings) {
        fn add<T: DeserializeOwned>(to: &mut Vec<T>, values: &[Value]) {
            let new = values.iter().cloned();
            to.extend(new.filter_map(|v| serde_json::from_value(v).ok()));
        }
        add(&mut settings.timers, &self.timers);
        add(&mut settings.sequences, &self.actions);
        add(&mut settings.messages, &self.messages);
        // One that was read from its folder meanwhile is in the list.
        settings.overlays.retain(|o| {
            let mut new = self.overlays.iter();
            !new.any(|v| text_of(v, "name") == o.name)
        });
        add(&mut settings.overlays, &self.overlays);
        add(&mut settings.playlists, &self.playlists);
        add(&mut settings.sound_pads, &self.sounds);
        add(&mut settings.commands, &self.commands);
        add(&mut settings.variables, &self.variables);
    }
}

#[cfg(test)]
mod tests {
    use lucerna_core::{
        BoxContent, ElementKind, ItemKind, MediaRef, Rect, Slide, Song, SongPart, Step as Does,
    };

    use super::*;
    use crate::{
        settings::{OutputSetting, PlaceSetting},
        steps::{to_step, to_step_setting},
    };

    /// A computer with its files and settings.
    struct Computer {
        folder: tempfile::TempDir,
        settings: Settings,
    }

    impl Computer {
        fn new() -> Self {
            Computer {
                folder: tempfile::tempdir().unwrap(),
                settings: Settings::default(),
            }
        }

        fn at(&self, path: &str) -> PathBuf {
            let to = self.folder.path().join(path);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            to
        }

        fn file(&self, path: &str, words: &str) -> String {
            fs::write(self.at(path), words).unwrap();
            self.at(path).to_string_lossy().into_owned()
        }

        fn timer(&mut self, id: u32, name: &str, seconds: u32) {
            self.settings.timers.push(TimerSetting {
                id,
                name: name.into(),
                kind: "countdown".into(),
                seconds,
                days: 0,
                off: false,
                hidden: false,
            });
        }

        fn action(&mut self, id: u32, name: &str, steps: &[Does]) {
            self.settings.sequences.push(SequenceSetting {
                id,
                name: name.into(),
                in_order: false,
                steps: steps.iter().map(to_step_setting).collect(),
                triggers: Vec::new(),
                hidden: false,
            });
        }

        fn output(&mut self, id: u32, name: &str) {
            self.settings.outputs.push(OutputSetting {
                id,
                name: name.into(),
                role: String::new(),
                display: None,
                layout: None,
                resolution: None,
                fade_ms: 0,
                slices: Vec::new(),
                blend: Default::default(),
                key: None,
                ndi: None,
                omt: None,
                decklink: None,
            });
        }

        fn export(&self, show: &Presentation, by_hand: bool, media: bool) -> Export {
            let mut export = Export::new(Sources {
                show,
                settings: &self.settings,
                library: &self.at("Library"),
                by_hand,
                made_with: "test",
            });
            export.with_media(media);
            export
        }

        /// Opens the file. Gives what was done and the show.
        fn open(&mut self, path: &Path) -> (Opening, Presentation) {
            let package = Package::open(path).unwrap();
            let settings = self.settings.clone();
            let (shows, library, media) = (
                self.folder.path().to_path_buf(),
                self.at("Library"),
                self.at("Media"),
            );
            let here = Here {
                settings: &settings,
                shows: &shows,
                library: &library,
                media: &media,
                find: &|_| Vec::new(),
                fonts: &[],
            };
            let mut plan = package.plan(&here).unwrap();
            let path = plan.write(&here, &|_| true).unwrap();
            plan.add_to(&mut self.settings);
            let show = crate::open(&path).unwrap();
            (plan, show)
        }

        fn steps(&self, name: &str) -> Vec<Does> {
            let all = &self.settings.sequences;
            let found = all.iter().find(|s| s.name == name).unwrap();
            found.steps.iter().filter_map(to_step).collect()
        }
    }

    fn names_of(notes: &[Note]) -> Vec<&str> {
        notes.iter().map(|n| n.name.as_str()).collect()
    }

    fn song(id: &str, name: &str, words: &str) -> Item {
        let mut item = Item::song(1, name, Song::new(vec![SongPart::new("Verse 1", words)]));
        item.library_id = Some(id.into());
        item
    }

    /// A show with a song, a slide with a picture and a video, and an
    /// action that starts a timer and turns an output on.
    fn full(one: &mut Computer) -> Presentation {
        one.timer(7, "Sermon", 1800);
        one.output(2, "LED strip");
        one.action(3, "Lights", &[Does::Wait(1)]);
        one.action(
            4,
            "Start",
            &[
                Does::StartTimer(7),
                Does::OutputOn(2, true),
                Does::RunAction(3),
            ],
        );
        let song = song("a", "Star", "one\ntwo");
        library::save(&one.at("Library"), &song).unwrap();
        let mut slide = Slide::text(1, "Hello {Speaker}");
        slide.background = Some(MediaRef::looping(one.file("clips/loop.mp4", "video")));
        slide.cue.steps = vec![Does::StartTimer(7)];
        let picture = lucerna_core::Picture::new(one.file("Library/Slides/x/1.png", "picture"));
        slide.elements.push(lucerna_core::Element::new(
            ElementKind::Picture(picture),
            Rect::FULL,
        ));
        one.settings.variables.push(VariableSetting {
            name: "Speaker".into(),
            value: "Ann".into(),
        });
        let mut slides = Item::row(2, "Welcome", ItemKind::Slides);
        slides.slides = vec![slide];
        Presentation::new(
            1,
            "Sunday",
            vec![song, slides, Item::row(3, "Go", ItemKind::Action(4))],
        )
    }

    #[test]
    fn everything_a_show_uses_goes_to_another_computer() {
        let (mut one, mut two) = (Computer::new(), Computer::new());
        let show = full(&mut one);
        let file = two.at("in/Sunday.lucshow");
        let export = one.export(&show, false, true);
        assert_eq!(export.media(), (1, 5));
        assert_eq!(export.size(), 12);
        export.write(&file, &|_| true).unwrap();
        one.folder = tempfile::tempdir().unwrap();
        // The other computer has other things under the same numbers.
        two.timer(7, "Another", 60);
        two.action(4, "Something else", &[Does::ClearAll]);
        two.output(5, "led strip");
        let (plan, opened) = two.open(&file);
        assert!(plan.renamed.is_empty() && plan.to_do.is_empty(), "{plan:?}");
        let timer = two.settings.timers.iter().find(|t| t.name == "Sermon");
        let timer = timer.unwrap().id;
        assert_ne!(timer, 7);
        let start = two.settings.sequences.iter().find(|s| s.name == "Start");
        assert_eq!(opened.items[2].kind, ItemKind::Action(start.unwrap().id));
        let lights = two.settings.sequences.iter().find(|s| s.name == "Lights");
        assert_eq!(
            two.steps("Start"),
            [
                Does::StartTimer(timer),
                Does::OutputOn(5, true),
                Does::RunAction(lights.unwrap().id)
            ]
        );
        let slide = &opened.items[1].slides[0];
        assert_eq!(slide.cue.steps, [Does::StartTimer(timer)]);
        let video = PathBuf::from(&slide.background.as_ref().unwrap().path);
        assert!(video.starts_with(two.at("Media")));
        assert_eq!(fs::read_to_string(video).unwrap(), "video");
        let ElementKind::Picture(picture) = &slide.elements.last().unwrap().kind else {
            panic!();
        };
        assert!(Path::new(&picture.path).starts_with(two.at("Library")));
        assert_eq!(library::list(&two.at("Library")).len(), 1);
        assert_eq!(two.settings.variables[0].value, "Ann");

        // A second time there is nothing to do.
        let before = two.settings.clone();
        let (plan, again) = two.open(&file);
        assert!(plan.added.is_empty() && plan.renamed.is_empty(), "{plan:?}");
        assert_eq!((two.settings.clone(), again), (before, opened));
    }

    #[test]
    fn what_differs_gets_a_name_of_its_own() {
        let (mut one, mut two) = (Computer::new(), Computer::new());
        let show = full(&mut one);
        let file = two.at("in/Sunday.lucshow");
        one.export(&show, false, false)
            .write(&file, &|_| true)
            .unwrap();
        one.folder = tempfile::tempdir().unwrap();
        two.timer(1, "Sermon", 60);
        two.output(2, "Main");
        two.action(1, "Lights", &[Does::Wait(1)]);
        two.settings.variables.push(VariableSetting {
            name: "Speaker".into(),
            value: "Bob".into(),
        });
        let other = song("b", "Star", "three");
        library::save(&two.at("Library"), &other).unwrap();
        crate::save(
            &two.at("Sunday.lucerna"),
            &Presentation::new(1, "x", vec![]),
        )
        .unwrap();
        let (plan, opened) = two.open(&file);
        assert_eq!(
            names_of(&plan.renamed),
            ["Sermon (2)", "Star (2)", "Sunday 2"]
        );
        assert!(names_of(&plan.same).contains(&"Lights"));
        assert_eq!(
            names_of(&plan.to_do),
            ["loop.mp4", "Speaker", "LED strip"],
            "{plan:?}"
        );
        // Nothing that was there changed.
        assert_eq!(two.settings.timers[0].seconds, 60);
        assert_eq!(two.settings.variables.len(), 1);
        let all = library::list(&two.at("Library"));
        assert_eq!(all.len(), 2);
        assert_eq!(opened.items[0].name, "Star (2)");
        assert_eq!(opened.items[0].library_id.as_deref(), Some("a"));
        assert!(
            crate::open(&two.at("Sunday.lucerna"))
                .unwrap()
                .items
                .is_empty()
        );
        // An output that isn't here is never another one.
        let Does::OutputOn(id, _) = two.steps("Start")[1] else {
            panic!();
        };
        assert!(two.settings.outputs.iter().all(|o| o.id != id));
    }

    #[test]
    fn designs_and_what_is_started_by_hand() {
        let (mut one, mut two) = (Computer::new(), Computer::new());
        one.timer(3, "Break", 300);
        one.output(1, "Stage");
        one.settings.outputs[0].layout = Some(format!("{CUSTOM}Musicians"));
        let mut design = Slide::text(1, "");
        design.elements[0].source = Some(BoxContent::Timer(3));
        let layout = Template::from_slide("Musicians", &design);
        templates::save(&one.at("Library/Layouts"), &layout).unwrap();
        let third = Template::from_slide("Lower third", &Slide::text(1, "Name"));
        templates::save(&one.at("Library/Overlays"), &third).unwrap();
        one.settings.overlays.push(OverlaySetting {
            id: 9,
            name: "Lower third".into(),
            place: PlaceSetting::Outputs(vec![1]),
            ..Default::default()
        });
        one.settings.commands.push(CommandSetting {
            id: 5,
            name: "Record".into(),
            kind: "obs".into(),
            extra: "secret".into(),
            ..Default::default()
        });
        one.action(1, "Record", &[Does::SendCommand(5)]);
        let mut item = Item::row(1, "Hi", ItemKind::Slides);
        let look = Template::from_slide("Blue", &Slide::text(1, "x"));
        templates::save(&one.at("Library/Templates"), &look).unwrap();
        item.slides = vec![Slide::text(1, "Hi")];
        item.slides[0].template = Some("Blue".into());
        let show = Presentation::new(1, "Night", vec![item]);
        let used = one.export(&show, false, false);
        assert_eq!(
            names_of(&used.inside())[2..],
            ["Blue", "Musicians", "Break"]
        );

        let file = two.at("in/Night.lucshow");
        one.export(&show, true, false)
            .write(&file, &|_| true)
            .unwrap();
        let text = String::from_utf8_lossy(&fs::read(&file).unwrap()).into_owned();
        assert!(!text.contains("secret"));
        two.output(8, "Stage");
        two.timer(1, "Lunch", 1);
        let mut other = look.clone();
        other.slide = Slide::text(1, "y");
        other.slide.elements[0].bounds.x = 0.3;
        templates::save(&two.at("Library/Templates"), &other).unwrap();
        let (plan, opened) = two.open(&file);
        assert_eq!(names_of(&plan.renamed), ["Blue (2)"]);
        assert_eq!(
            opened.items[0].slides[0].template.as_deref(),
            Some("Blue (2)")
        );
        assert_eq!(names_of(&plan.to_do), ["Record", "Musicians"]);
        assert_eq!(
            two.settings.overlays[0].place,
            PlaceSetting::Outputs(vec![8])
        );
        let layouts = templates::list(&two.at("Library/Layouts"));
        let source = layouts[0].slide.elements[0].source.clone();
        assert_eq!(source, Some(BoxContent::Timer(2)));
        assert_eq!(two.steps("Record"), [Does::SendCommand(1)]);
        let (plan, _) = two.open(&file);
        assert!(plan.added.is_empty() && plan.renamed.is_empty(), "{plan:?}");
    }

    #[test]
    fn a_copy_that_is_stopped_leaves_nothing() {
        let (mut one, two) = (Computer::new(), Computer::new());
        let show = full(&mut one);
        let export = one.export(&show, false, true);
        let file = two.at("in/Sunday.lucshow");
        assert!(export.write(&file, &|_| false).is_err());
        assert_eq!(fs::read_dir(two.at("in")).unwrap().count(), 0);
        export.write(&file, &|_| true).unwrap();
        fs::write(two.at("in/broken.lucshow"), "no").unwrap();
        assert!(Package::open(&two.at("in/broken.lucshow")).is_err());
    }
}
