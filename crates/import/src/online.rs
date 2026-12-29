//! Pictures, videos and lessons from the internet: reads what Pixabay,
//! Pexels and Lessons.church answer. Asking them is the app's part.

use lucerna_core::{Item, MediaRef, Slide};
use serde::Deserialize;
use serde_json::Value;

/// Where media is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// pixabay.com.
    Pixabay,
    /// pexels.com.
    Pexels,
}

/// A picture or video that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// What its file is called here: the place, its number and its maker.
    pub file_name: String,
    /// What it shows, in a few words.
    pub about: String,
    /// Who made it.
    pub by: String,
    /// Its page, for people.
    pub page: String,
    /// A small picture of it.
    pub preview: String,
    /// The file to download.
    pub file: String,
    /// A video's length in seconds; `None` for a picture.
    pub seconds: Option<u32>,
    /// Its width and height in pixels.
    pub size: (u32, u32),
}

/// Words that can be part of a file's name on any system, not too long.
pub fn for_a_file(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().take(80) {
        let c = if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
            ' '
        } else {
            c
        };
        if !(c == ' ' && out.ends_with(' ')) {
            out.push(c);
        }
    }
    out.trim().trim_end_matches('.').trim_end().to_string()
}

/// A file name that says where the file is from.
fn file_name(place: &str, id: u64, about: &str, by: &str, ending: &str) -> String {
    let about: String = about.chars().take(40).collect();
    let words = [about.as_str(), "by", by, place, &id.to_string()].join(" ");
    format!("{}.{ending}", for_a_file(&words))
}

/// The ending of the file at `address`: a known picture or video ending, or
/// `other`.
fn ending<'a>(address: &str, other: &'a str) -> &'a str {
    let path = address.split(['?', '#']).next().unwrap_or(address);
    let written = path
        .rsplit_once('.')
        .map_or("", |(_, written)| written)
        .to_lowercase();
    ["jpg", "jpeg", "png", "webp", "gif", "mp4", "mov", "webm"]
        .into_iter()
        .find(|e| *e == written)
        .unwrap_or(other)
}

/// `address` with everything that can't be in one written as it must be,
/// such as spaces.
fn whole(address: &str) -> String {
    let mut out = String::with_capacity(address.len());
    for b in address.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=%".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn text(value: &Value, name: &str) -> String {
    value[name].as_str().unwrap_or_default().to_string()
}

fn number(value: &Value) -> u32 {
    value.as_u64().unwrap_or_default().min(u32::MAX.into()) as u32
}

/// Reads an answer of `place`. `None` if it isn't one.
pub fn found(place: Place, videos: bool, answer: &str) -> Option<Vec<Found>> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    let list = match (place, videos) {
        (Place::Pixabay, _) => &answer["hits"],
        (Place::Pexels, false) => &answer["photos"],
        (Place::Pexels, true) => &answer["videos"],
    };
    let read = match (place, videos) {
        (Place::Pixabay, false) => pixabay_picture,
        (Place::Pixabay, true) => pixabay_video,
        (Place::Pexels, false) => pexels_picture,
        (Place::Pexels, true) => pexels_video,
    };
    Some(list.as_array()?.iter().filter_map(read).collect())
}

/// Leaves out anything without a file, or with one that isn't on the web.
fn usable(found: Found) -> Option<Found> {
    found.file.starts_with("https://").then_some(found)
}

fn pixabay_picture(hit: &Value) -> Option<Found> {
    let (about, by) = (text(hit, "tags"), text(hit, "user"));
    let file = text(hit, "largeImageURL");
    // The large one is at most 1280 pixels on its longer side.
    let (width, height) = (number(&hit["imageWidth"]), number(&hit["imageHeight"]));
    let longer = width.max(height).max(1);
    let scale = f64::from(longer.min(1280)) / f64::from(longer);
    let size = (
        (f64::from(width) * scale).round() as u32,
        (f64::from(height) * scale).round() as u32,
    );
    usable(Found {
        file_name: file_name(
            "Pixabay",
            hit["id"].as_u64()?,
            &about,
            &by,
            ending(&file, "jpg"),
        ),
        about,
        by,
        page: text(hit, "pageURL"),
        preview: text(hit, "webformatURL"),
        file,
        seconds: None,
        size,
    })
}

/// The best of `files` (a width, and the file) for a Full HD screen: the
/// widest up to 1920 pixels, else the narrowest.
fn best<'a>(files: impl Iterator<Item = (u32, &'a Value)>) -> Option<&'a Value> {
    let files: Vec<_> = files.collect();
    files
        .iter()
        .filter(|(width, _)| *width <= 1920)
        .max_by_key(|(width, _)| *width)
        .or_else(|| files.iter().min_by_key(|(width, _)| *width))
        .map(|(_, file)| *file)
}

fn pixabay_video(hit: &Value) -> Option<Found> {
    let (about, by) = (text(hit, "tags"), text(hit, "user"));
    let videos = hit["videos"].as_object()?;
    let file = best(
        videos
            .values()
            .filter(|v| v["url"].as_str().is_some_and(|u| !u.is_empty()))
            .map(|v| (number(&v["width"]), v)),
    )?;
    let preview = ["small", "medium", "tiny", "large"]
        .iter()
        .map(|size| text(&videos.get(*size).cloned().unwrap_or_default(), "thumbnail"))
        .find(|t| !t.is_empty())
        .unwrap_or_default();
    usable(Found {
        file_name: file_name("Pixabay", hit["id"].as_u64()?, &about, &by, "mp4"),
        about,
        by,
        page: text(hit, "pageURL"),
        preview,
        file: text(file, "url"),
        seconds: Some(number(&hit["duration"])),
        size: (number(&file["width"]), number(&file["height"])),
    })
}

fn pexels_picture(photo: &Value) -> Option<Found> {
    let (about, by) = (text(photo, "alt"), text(photo, "photographer"));
    let file = text(&photo["src"], "large2x");
    usable(Found {
        file_name: file_name(
            "Pexels",
            photo["id"].as_u64()?,
            &about,
            &by,
            ending(&file, "jpg"),
        ),
        about,
        by,
        page: text(photo, "url"),
        preview: text(&photo["src"], "medium"),
        file,
        seconds: None,
        size: (number(&photo["width"]), number(&photo["height"])),
    })
}

fn pexels_video(video: &Value) -> Option<Found> {
    let by = text(&video["user"], "name");
    let page = text(video, "url");
    let id = video["id"].as_u64()?;
    // Videos have no title; their page's address says what they show.
    let slug = page.trim_end_matches('/').rsplit('/').next();
    let about = slug
        .unwrap_or_default()
        .trim_end_matches(&id.to_string())
        .replace('-', " ")
        .trim()
        .to_string();
    let file = best(
        video["video_files"]
            .as_array()?
            .iter()
            .filter(|f| f["file_type"] == "video/mp4")
            .map(|f| (number(&f["width"]), f)),
    )?;
    usable(Found {
        file_name: file_name("Pexels", id, &about, &by, "mp4"),
        about,
        by,
        preview: text(video, "image"),
        file: text(file, "link"),
        seconds: Some(number(&video["duration"])),
        size: (number(&file["width"]), number(&file["height"])),
        page,
    })
}

/// A program, study or lesson of Lessons.church, or one of its plans, which
/// has nothing in it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Branch {
    /// Its id.
    #[serde(default)]
    pub id: String,
    /// Its name.
    #[serde(default)]
    pub name: String,
    /// What it is about.
    #[serde(default, deserialize_with = "maybe")]
    pub description: String,
    /// The address of its picture.
    #[serde(default, deserialize_with = "maybe")]
    pub image: String,
    /// What is in it.
    #[serde(
        default,
        alias = "programs",
        alias = "studies",
        alias = "lessons",
        alias = "venues"
    )]
    pub inside: Vec<Branch>,
}

/// Text that can be missing.
fn maybe<'de, D: serde::Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(from)?.unwrap_or_default())
}

/// Everything Lessons.church has. `None` if `answer` isn't that.
pub fn lessons(answer: &str) -> Option<Branch> {
    let mut all: Branch = serde_json::from_str(answer).ok()?;
    tidy(&mut all);
    (!all.inside.is_empty()).then_some(all)
}

fn tidy(branch: &mut Branch) {
    branch.name = branch.name.trim().to_string();
    branch.image = whole(&branch.image);
    branch.inside.iter_mut().for_each(tidy);
}

/// Something a lesson shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// Its name.
    pub name: String,
    /// The part of the lesson it belongs to.
    pub part: String,
    /// The file to download.
    pub file: String,
    /// What the file is called here.
    pub file_name: String,
    /// A video's length in seconds; `None` for a picture.
    pub seconds: Option<u32>,
    /// What is said and done after it, until the next one.
    pub notes: String,
}

/// A lesson with what it shows, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lesson {
    /// Its name, with the plan's.
    pub name: String,
    /// Who provides it and on what terms, in their words.
    pub about: String,
    /// What it shows.
    pub shown: Vec<Shown>,
}

/// `text` without the marks of Markdown; a link keeps its words.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let link = rest[open..].find("](").and_then(|middle| {
            let middle = open + middle;
            let end = middle + rest[middle..].find(')')?;
            Some((&rest[open + 1..middle], end + 1))
        });
        match link {
            Some((words, after)) => {
                out.push_str(&rest[..open]);
                out.push_str(words);
                rest = &rest[after..];
            }
            None => {
                out.push_str(&rest[..=open]);
                rest = &rest[open + 1..];
            }
        }
    }
    out.push_str(rest);
    let out = out.replace("**", "").replace("&nbsp;", " ");
    let mut lines: Vec<&str> = Vec::new();
    for line in out.lines().map(str::trim) {
        if !(line.is_empty() && lines.last().is_none_or(|l| l.is_empty())) {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_string()
}

/// Reads one plan of a lesson. `None` if `answer` isn't one.
pub fn lesson(answer: &str) -> Option<Lesson> {
    let feed: Value = serde_json::from_str(answer).ok()?;
    let mut shown: Vec<Shown> = Vec::new();
    // What leaders say and do before the lesson shows anything.
    let mut early = String::new();
    for section in feed["sections"].as_array()? {
        let part = text(section, "name").trim().to_string();
        for action in section["actions"].as_array().into_iter().flatten() {
            let kind = action["actionType"].as_str().unwrap_or_default();
            let mut any = false;
            for file in action["files"].as_array().into_iter().flatten() {
                let address = whole(&text(file, "url"));
                // Most files don't say what they are, but their addresses do.
                let kind = match file["fileType"].as_str() {
                    Some(kind) => kind,
                    None => match ending(&address, "") {
                        "mp4" | "mov" | "webm" => "video/",
                        "" => "",
                        _ => "image/",
                    },
                };
                let (video, picture) = (kind.starts_with("video/"), kind.starts_with("image/"));
                if !(video || picture) || !address.starts_with("https://") {
                    continue;
                }
                any = true;
                let mut name = text(file, "name").trim().to_string();
                let written = ending(&name, "");
                if !written.is_empty() {
                    name.truncate(name.len() - written.len() - 1);
                }
                let other = match kind {
                    "image/png" => "png",
                    "image/webp" => "webp",
                    "image/gif" => "gif",
                    "video/quicktime" => "mov",
                    "video/webm" => "webm",
                    _ if picture => "jpg",
                    _ => "mp4",
                };
                // A lesson can show the same file more than once.
                let before = shown.iter().find(|s| s.file == address);
                let file_name = match before {
                    Some(before) => before.file_name.clone(),
                    None => format!(
                        "{:02} {}.{}",
                        shown.len() + 1,
                        for_a_file(&name),
                        ending(&address, other)
                    ),
                };
                shown.push(Shown {
                    name,
                    part: part.clone(),
                    file: address,
                    file_name,
                    seconds: video.then(|| number(&file["seconds"])),
                    notes: String::new(),
                });
            }
            let said = plain(&text(action, "content"));
            if !any && matches!(kind, "say" | "do" | "note") && !said.is_empty() {
                let notes = shown.last_mut().map_or(&mut early, |s| &mut s.notes);
                if !notes.is_empty() {
                    notes.push_str("\n\n");
                }
                notes.push_str(&said);
            }
        }
    }
    if let Some(first) = shown.first_mut()
        && !early.is_empty()
    {
        if !first.notes.is_empty() {
            early.push_str("\n\n");
        }
        first.notes.insert_str(0, &early);
    }
    let (name, plan) = (text(&feed, "lessonName"), text(&feed, "name"));
    let name = [name.trim(), plan.trim()]
        .into_iter()
        .filter(|n| !n.is_empty())
        .collect::<Vec<_>>()
        .join(" \u{2013} ");
    Some(Lesson {
        name,
        about: plain(&text(&feed, "programAbout")),
        shown,
    })
}

impl Lesson {
    /// How many of its slides have something for the leaders.
    pub fn with_notes(&self) -> usize {
        self.shown.iter().filter(|s| !s.notes.is_empty()).count()
    }

    /// The lesson as a presentation: a slide for each thing it shows, with
    /// what is said and done as its stage notes. `files` are where they
    /// were kept, in the same order.
    pub fn item(&self, files: &[String]) -> Item {
        let slides = self
            .shown
            .iter()
            .zip(files)
            .enumerate()
            .map(|(n, (shown, path))| {
                let mut slide = Slide::text(n as u64 + 1, "");
                slide.elements.clear();
                slide.background = Some(MediaRef::once(path.clone()));
                slide.stage_notes = shown.notes.clone();
                slide
            })
            .collect();
        Item::new(1, self.name.clone(), slides)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pixabay_pictures() {
        let answer = r#"{"total":1,"hits":[
            {"id":195893,"pageURL":"https://pixabay.com/en/blossom-195893/","tags":"blossom, bloom",
             "webformatURL":"https://pixabay.com/get/35_640.jpg",
             "largeImageURL":"https://pixabay.com/get/ed_1280.jpg",
             "imageWidth":4000,"imageHeight":2250,"user":"Josch/13"},
            {"id":2,"tags":"no file"}]}"#;
        let list = found(Place::Pixabay, false, answer).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(
            list[0].file_name,
            "blossom, bloom by Josch 13 Pixabay 195893.jpg"
        );
        assert_eq!(list[0].size, (1280, 720));
        assert_eq!(list[0].seconds, None);
    }

    #[test]
    fn takes_the_full_hd_pixabay_video() {
        let answer = r#"{"hits":[{"id":125,"pageURL":"https://pixabay.com/videos/id-125/",
            "tags":"flowers","duration":12,"user":"Coverr","videos":{
            "large":{"url":"https://cdn/l.mp4","width":3840,"height":2160,"thumbnail":"https://cdn/l.jpg"},
            "medium":{"url":"https://cdn/m.mp4","width":1920,"height":1080,"thumbnail":"https://cdn/m.jpg"},
            "small":{"url":"https://cdn/s.mp4","width":1280,"height":720,"thumbnail":"https://cdn/s.jpg"},
            "tiny":{"url":"","width":0,"height":0}}}]}"#;
        let list = found(Place::Pixabay, true, answer).unwrap();
        assert_eq!(list[0].file, "https://cdn/m.mp4");
        assert_eq!(list[0].preview, "https://cdn/s.jpg");
        assert_eq!(list[0].seconds, Some(12));
    }

    #[test]
    fn reads_pexels() {
        let photos = r#"{"photos":[{"id":2014422,"width":3024,"height":4032,
            "url":"https://www.pexels.com/photo/2014422/","photographer":"Joey",
            "alt":"Brown rocks","src":{"large2x":"https://images.pexels.com/a.jpeg?dpr=2",
            "medium":"https://images.pexels.com/a.jpeg?h=350"}}]}"#;
        let list = found(Place::Pexels, false, photos).unwrap();
        assert_eq!(list[0].file_name, "Brown rocks by Joey Pexels 2014422.jpeg");
        let videos = r#"{"videos":[{"id":1448735,"duration":32,"image":"https://i/v.jpg",
            "url":"https://www.pexels.com/video/video-of-forest-1448735/","user":{"name":"Ruvim"},
            "video_files":[
            {"file_type":"video/mp4","width":640,"height":338,"link":"https://v/640.mp4"},
            {"file_type":"video/mp4","width":1920,"height":1012,"link":"https://v/1920.mp4"},
            {"file_type":"video/mp4","width":4096,"height":2160,"link":"https://v/4096.mp4"}]}]}"#;
        let list = found(Place::Pexels, true, videos).unwrap();
        assert_eq!(list[0].about, "video of forest");
        assert_eq!(list[0].file, "https://v/1920.mp4");
        assert_eq!(found(Place::Pexels, true, "busy"), None);
    }

    #[test]
    fn reads_the_tree_of_lessons() {
        let all = lessons(
            r#"{"programs":[{"id":"a","name":"Kids ","description":null,"studies":[
            {"id":"b","name":"Helper","lessons":[{"id":"c","name":"Week 1","venues":[
            {"id":"d","name":"Large Group ","apiUrl":"x"}]}]}]}]}"#,
        )
        .unwrap();
        let program = &all.inside[0];
        assert_eq!(program.name, "Kids");
        let plan = &program.inside[0].inside[0].inside[0];
        assert_eq!((plan.id.as_str(), plan.name.as_str()), ("d", "Large Group"));
        assert!(plan.inside.is_empty());
        assert_eq!(lessons("{}"), None);
    }

    #[test]
    fn a_lesson_becomes_slides_with_notes() {
        let lesson = lesson(
            r#"{"name":"Large Group ","lessonName":"Our Helper",
            "programAbout":"Free of charge by [The Church.](https://example.com/)",
            "sections":[{"name":"Welcome","actions":[
              {"actionType":"play","content":"Title","files":[{"url":"https://a/download/1",
               "name":"Title: Slide","fileType":"video/mp4","seconds":50}]},
              {"actionType":"say","content":"**Host**\n\n\n\nWelcome!\n\n"},
              {"actionType":"do","content":"Wave."},
              {"actionType":"play","content":"Picture","files":[{"url":"https://a/p.png?dt=1",
               "name":"Picture","fileType":"image/png"},
               {"url":"https://a/p.pdf","name":"Sheet","fileType":"application/pdf"},
               {"url":"https://a/p.pdf?dt=1","name":"Sheet"},{"name":"Lost.jpg"},
               {"url":"https://a/Big Verse Slide .jpg?dt=1","name":"Slides: Big Verse.jpg"},
               {"url":"https://a/Closing.mp4?dt=1","name":"mp4"}]}]}]}"#,
        )
        .unwrap();
        assert_eq!(lesson.about, "Free of charge by The Church.");
        assert_eq!(lesson.shown[0].file_name, "01 Title Slide.mp4");
        assert_eq!(lesson.shown[0].notes, "Host\n\nWelcome!\n\nWave.");
        assert_eq!(lesson.shown[1].file_name, "02 Picture.png");
        assert_eq!(lesson.shown[1].seconds, None);
        assert_eq!(lesson.shown.len(), 4);
        let verse = &lesson.shown[2];
        assert_eq!(verse.file, "https://a/Big%20Verse%20Slide%20.jpg?dt=1");
        assert_eq!(verse.file_name, "03 Slides Big Verse.jpg");
        assert_eq!(verse.seconds, None);
        assert_eq!(lesson.shown[3].seconds, Some(0));
        let item = lesson.item(&["/m/1.mp4".into(), "/m/2.png".into()]);
        assert_eq!(item.name, "Our Helper \u{2013} Large Group");
        assert_eq!(item.slides.len(), 2);
        assert_eq!(item.slides[1].background.as_ref().unwrap().path, "/m/2.png");
    }

    #[test]
    fn names_fit_every_system() {
        assert_eq!(for_a_file("a/b: \"c\"  d?."), "a b c d");
    }

    #[test]
    fn a_lesson_keeps_the_notes_before_its_first_video() {
        let answer = r#"{"lessonName":"L","name":"P","sections":[{"name":"A","actions":[
            {"actionType":"note","content":"Bring paper"},
            {"actionType":"play","files":[{"name":"One","url":"https://c/1.mp4"}]},
            {"actionType":"say","content":"Hello"}]}]}"#;
        let one = lesson(answer).unwrap();
        assert_eq!(one.shown[0].notes, "Bring paper\n\nHello");
        assert_eq!(one.with_notes(), 1);
    }
}
