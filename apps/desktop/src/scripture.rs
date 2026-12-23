//! Bible passages: the translations on this computer, and showing a
//! passage as slides. Lucerna brings no translation along; the operator
//! gets one from the list below or adds a file. Until then nothing about
//! scripture shows in Present.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use gpui::{App, AppContext as _, Entity, Global};
use lucerna_bible::{Bible, Passage, SlideVerses, Verse};
use lucerna_core::{
    Color, Element, HAlign, Item, ItemId, REFERENCE, Rect, Run, RunFormat, Slide, SlideId, Slot,
    Template, WORDS,
};
use lucerna_storage::settings::ScriptureSetting;

use crate::{document::Document, folders, live::Live, settings::AppSettings};

/// A translation that can be fetched. All are in the public domain in the
/// United States and most of the world.
pub struct Offer {
    pub name: &'static str,
    pub short: &'static str,
    pub about: &'static str,
    file: &'static str,
}

/// From the Open Bibles collection, at one version of it, so what is
/// fetched is what was looked at.
const SOURCE: &str = "https://raw.githubusercontent.com/seven1m/open-bibles/\
                      3c3298f0e12b14f279c3080851e07745d8403d0a/";

pub const OFFERS: [Offer; 6] = [
    Offer {
        name: "King James Version",
        short: "KJV",
        about: "English, 1769. In the United Kingdom the Crown holds the rights.",
        file: "eng-kjv.osis.xml",
    },
    Offer {
        name: "World English Bible",
        short: "WEB",
        about: "English of today. God\u{2019}s name is written Yahweh.",
        file: "eng-web.usfx.xml",
    },
    Offer {
        name: "Berean Standard Bible",
        short: "BSB",
        about: "English of today.",
        file: "eng-bsb.usfx.xml",
    },
    Offer {
        name: "American Standard Version",
        short: "ASV",
        about: "English, 1901.",
        file: "eng-asv.zefania.xml",
    },
    Offer {
        name: "Reina-Valera 1909",
        short: "RV1909",
        about: "Spanish, 1909.",
        file: "spa-rv1909.usfx.xml",
    },
    Offer {
        name: "Luther 1912",
        short: "LUT1912",
        about: "German, 1912.",
        file: "deu-luther1912.osis.xml",
    },
];

/// The largest file fetched, in bytes. The largest offered has 18 million.
const MOST_BYTES: u64 = 40_000_000;

/// About how many letters fit on a slide in the usual size.
const ROOM: usize = 240;

/// A translation on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// Its file's name, without the ending.
    pub id: String,
    pub name: String,
    pub short: String,
    pub rights: String,
}

/// The passage shown last without being kept: the next one takes its row.
struct Passing {
    id: ItemId,
    slides: Vec<Slide>,
}

#[derive(Default)]
struct Scripture {
    list: Vec<Kept>,
    /// The translation in use, once read.
    bible: Option<(String, Arc<Bible>)>,
    passing: Option<Passing>,
    settings: ScriptureSetting,
}

impl Global for Scripture {}

fn folder() -> PathBuf {
    folders::library().join("Bibles")
}

fn file(id: &str) -> PathBuf {
    folder().join(format!("{id}.bible"))
}

/// Finds the translations and reads the one in use.
pub fn start(settings: &Entity<AppSettings>, cx: &mut App) {
    cx.set_global(Scripture::default());
    follow(settings, cx);
    cx.observe(settings, |settings, cx| {
        if settings.read(cx).get().scripture != cx.global::<Scripture>().settings {
            follow(&settings, cx);
        }
    })
    .detach();
}

/// Reads the list and the translation in use again.
fn follow(settings: &Entity<AppSettings>, cx: &mut App) {
    let setting = settings.read(cx).get().scripture.clone();
    let mut list: Vec<Kept> = std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "bible"))
        .filter_map(|p| {
            let about = Bible::about(&p)?;
            Some(Kept {
                id: p.file_stem()?.to_string_lossy().into_owned(),
                name: about.name,
                short: about.short,
                rights: about.rights,
            })
        })
        .collect();
    list.sort_by_key(|k| k.name.to_lowercase());
    let state = cx.global_mut::<Scripture>();
    state.list = list;
    state.settings = setting;
    let Some(wanted) = in_use(cx).map(|k| k.id.clone()) else {
        cx.global_mut::<Scripture>().bible = None;
        return;
    };
    if cx
        .global::<Scripture>()
        .bible
        .as_ref()
        .is_some_and(|(id, _)| *id == wanted)
    {
        return;
    }
    let path = file(&wanted);
    cx.spawn(async move |cx| {
        let read = cx.background_spawn(async move { Bible::load(&path) }).await;
        cx.update(|cx| {
            match read {
                Ok(bible) if in_use(cx).is_some_and(|k| k.id == wanted) => {
                    cx.global_mut::<Scripture>().bible = Some((wanted, Arc::new(bible)));
                }
                Ok(_) => {}
                Err(error) => eprintln!("Could not read the Bible {wanted}: {error}"),
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The translations on this computer.
pub fn list(cx: &App) -> &[Kept] {
    cx.try_global::<Scripture>().map_or(&[], |s| &s.list)
}

/// The translation in use.
pub fn in_use(cx: &App) -> Option<&Kept> {
    let state = cx.try_global::<Scripture>()?;
    state
        .list
        .iter()
        .find(|k| k.id == state.settings.bible)
        .or(state.list.first())
}

/// The words of the translation in use, once read.
pub fn bible(cx: &App) -> Option<Arc<Bible>> {
    let (_, bible) = cx.try_global::<Scripture>()?.bible.as_ref()?;
    Some(bible.clone())
}

/// Keeps a translation.
fn keep(bible: &Bible) -> Result<(), String> {
    let id: String = bible
        .short
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let path = file(if id.trim_matches('-').is_empty() {
        "Bible"
    } else {
        &id
    });
    std::fs::create_dir_all(folder()).map_err(|e| e.to_string())?;
    // Another program or a stop halfway must not leave half a Bible.
    let part = path.with_extension("part");
    std::fs::write(&part, bible.to_text())
        .and_then(|()| std::fs::rename(&part, &path))
        .map_err(|e| format!("Could not save it: {e}"))
}

/// Fetches a translation and keeps it. Runs in the background.
pub fn fetch(offer: &Offer) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();
    let lost = |e: ureq::Error| format!("Could not get the {}: {e}", offer.name);
    let text = agent
        .get(format!("{SOURCE}{}", offer.file))
        .header("User-Agent", "Lucerna-Presenter")
        .call()
        .map_err(lost)?
        .body_mut()
        .with_config()
        .limit(MOST_BYTES)
        .read_to_string()
        .map_err(lost)?;
    let mut bible = lucerna_bible::read(offer.name, &text)?;
    bible.name = offer.name.into();
    bible.short = offer.short.into();
    bible.rights = "Public domain".into();
    keep(&bible)
}

/// Reads the operator's own file and keeps it. Runs in the background.
pub fn add_file(path: &Path) -> Result<(), String> {
    let name = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let text = std::fs::read_to_string(path).map_err(|e| format!("Could not read {name}: {e}"))?;
    let bible = lucerna_bible::read(&name, &text).map_err(|e| format!("{name}: {e}"))?;
    keep(&bible)
}

/// Deletes a translation.
pub fn remove(settings: &Entity<AppSettings>, id: &str, cx: &mut App) {
    if let Err(error) = std::fs::remove_file(file(id)) {
        eprintln!("Could not delete the Bible {id}: {error}");
    }
    reload(settings, cx);
}

/// Reads the folder again after a change in it.
pub fn reload(settings: &Entity<AppSettings>, cx: &mut App) {
    // The one in use may have been put there anew.
    cx.global_mut::<Scripture>().bible = None;
    follow(settings, cx);
}

/// A passage that was looked up, shared out over slides.
pub struct Looked {
    /// Its reference, such as "John 3:16–18".
    pub label: String,
    pub slides: Vec<SlideVerses>,
    book: String,
    short: String,
}

impl Looked {
    fn new(passage: Passage, each: usize, short: &str) -> Self {
        Looked {
            label: lucerna_bible::label(&passage.book, &passage.verses),
            slides: lucerna_bible::slides(&passage.verses, each, ROOM),
            book: passage.book,
            short: short.to_string(),
        }
    }

    /// The first words, for lists.
    pub fn text(&self) -> String {
        words(self.slides.first().map_or(&[], Vec::as_slice))
    }

    /// The reference of one slide.
    pub fn slide_label(&self, slide: usize) -> String {
        lucerna_bible::label(&self.book, &self.slides[slide])
    }
}

/// Verses as one text.
pub fn words(verses: &[Verse]) -> String {
    verses
        .iter()
        .map(|v| v.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Looks up what was typed, if it is a reference to verses that exist.
pub fn look(typed: &str, cx: &App) -> Option<Looked> {
    let bible = bible(cx)?;
    let passage = bible.passage(&bible.reference(typed)?)?;
    let each = usize::from(cx.global::<Scripture>().settings.each);
    Some(Looked::new(passage, each, &bible.short))
}

/// A passage as an item of the run of show.
fn item(looked: &Looked, setting: &ScriptureSetting, template: Option<&Template>) -> Item {
    let mut before: Option<(usize, usize)> = None;
    let slides = looked
        .slides
        .iter()
        .enumerate()
        .map(|(n, verses)| {
            let mut runs = Vec::new();
            for verse in verses {
                if !runs.is_empty() {
                    runs.push(Run::plain(" "));
                }
                let at = (verse.chapter, verse.number);
                // The rest of a long verse has no number again.
                if setting.numbers && before != Some(at) {
                    runs.push(Run {
                        text: format!("{}\u{a0}", verse.number),
                        format: RunFormat {
                            color: Some(Color::rgb(0xa9, 0xb7, 0xd0)),
                            ..RunFormat::default()
                        },
                    });
                }
                before = Some(at);
                runs.push(Run::plain(verse.text.clone()));
            }
            let area = |y, height| Rect {
                x: 0.06,
                y,
                width: 0.88,
                height,
            };
            let mut text = Element::text("", area(0.07, 0.74));
            if let Some(text) = text.text_box_mut() {
                text.runs = runs;
                text.tidy();
            }
            text.slot = Some(Slot::Placeholder(WORDS.into()));
            let mut under = Element::text(
                format!("{} {}", looked.slide_label(n), looked.short),
                area(0.84, 0.09),
            );
            if let Some(text) = under.text_box_mut() {
                text.style.size = 0.045;
                text.style.bold = false;
                text.style.align = HAlign::Center;
            }
            under.slot = Some(Slot::Placeholder(REFERENCE.into()));
            let mut slide = Slide::text(n as u64 + 1, "");
            slide.id = SlideId(n as u64 + 1);
            slide.elements = vec![text, under];
            match template {
                Some(template) => template.apply(&slide),
                None => slide,
            }
        })
        .collect();
    Item::new(0, format!("{} {}", looked.label, looked.short), slides)
}

fn made(typed: &str, document: &Entity<Document>, cx: &App) -> Result<Item, String> {
    if list(cx).is_empty() {
        return Err("There is no Bible yet. Get one in Library, Bibles".into());
    }
    let looked =
        look(typed, cx).ok_or_else(|| format!("There is no passage \u{201c}{typed}\u{201d}"))?;
    let setting = &cx.global::<Scripture>().settings;
    let templates = document.read(cx).templates();
    let template = templates.iter().find(|t| t.name == setting.template);
    Ok(item(&looked, setting, template))
}

/// Adds a passage to the run of show for good, after row `after`. Returns
/// where it went.
pub fn add(
    document: &Entity<Document>,
    typed: &str,
    after: Option<usize>,
    cx: &mut App,
) -> Result<usize, String> {
    let item = made(typed, document, cx)?;
    Ok(document.update(cx, |d, cx| d.add_item(after, item, cx)))
}

/// Shows a passage at once, from slide `slide`. It gets a row of its own
/// below the live one (or below `picked` with nothing live), so Next goes
/// on with the show after it. The next passage takes that row over, unless
/// it was changed. Returns the row.
pub fn show(
    document: &Entity<Document>,
    live: &Entity<Live>,
    typed: &str,
    slide: usize,
    picked: Option<usize>,
    cx: &mut App,
) -> Result<usize, String> {
    let item = made(typed, document, cx)?;
    let slides = item.slides.clone();
    let old = cx.global_mut::<Scripture>().passing.take();
    let row = |id: ItemId, cx: &App| {
        let items = &document.read(cx).presentation().items;
        items.iter().position(|i| i.id == id)
    };
    // The row to take over, if the operator didn't make it their own.
    let old = old.filter(|old| {
        row(old.id, cx)
            .is_some_and(|at| document.read(cx).presentation().items[at].slides == old.slides)
    });
    let after = live.read(cx).snapshot().cursor.map(|c| c.item).or(picked);
    let at = document.update(cx, |d, cx| d.add_item(after, item, cx));
    let Some(id) = document.read(cx).presentation().items.get(at).map(|i| i.id) else {
        return Err("Could not add the passage to the run of show".into());
    };
    let cursor = lucerna_core::Cursor::new(at, slide.min(slides.len() - 1));
    let failed = live.update(cx, |l, cx| {
        l.show(cursor, cx);
        l.last_error().map(str::to_string)
    });
    if let Some(problem) = failed {
        return Err(format!("Could not show the passage: {problem}"));
    }
    if let Some(at) = old.and_then(|old| row(old.id, cx)) {
        document.update(cx, |d, cx| d.remove_item(at, cx));
    }
    cx.global_mut::<Scripture>().passing = Some(Passing { id, slides });
    row(id, cx).ok_or_else(|| "The passage is gone".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looked(each: usize) -> Looked {
        let verse = |number, text: &str| Verse {
            chapter: 3,
            number,
            until: Some(number),
            text: text.into(),
        };
        let passage = Passage {
            book: "John".into(),
            verses: vec![
                verse(16, "For God so loved."),
                verse(17, "For God sent not."),
            ],
        };
        Looked::new(passage, each, "KJV")
    }

    #[test]
    fn a_passage_becomes_slides_with_its_reference() {
        let mut setting = ScriptureSetting::default();
        let one = item(&looked(0), &setting, None);
        assert_eq!(one.name, "John 3:16\u{2013}17 KJV");
        assert_eq!(one.slides.len(), 1);
        assert_eq!(
            one.slides[0].elements[0].words().unwrap(),
            "16\u{a0}For God so loved. 17\u{a0}For God sent not."
        );
        setting.numbers = false;
        let two = item(&looked(1), &setting, None);
        assert_eq!(two.slides.len(), 2);
        assert_eq!(
            two.slides[1].elements[0].words().unwrap(),
            "For God sent not."
        );
        assert_eq!(two.slides[1].elements[1].words().unwrap(), "John 3:17 KJV");
    }

    #[test]
    fn a_template_gives_its_look() {
        let mut slide = Slide::text(1, "");
        slide.elements[0].slot = Some(Slot::Placeholder(WORDS.into()));
        slide.elements[0].bounds.width = 0.5;
        let template = Template::from_slide("Verse", &slide);
        let made = item(&looked(1), &ScriptureSetting::default(), Some(&template));
        assert_eq!(made.slides[0].elements[0].bounds.width, 0.5);
        assert_eq!(
            made.slides[0].elements[0].words().unwrap(),
            "16\u{a0}For God so loved."
        );
        // It has no place for the reference, so that keeps its own.
        assert_eq!(made.slides[0].elements[1].words().unwrap(), "John 3:16 KJV");
    }
}
