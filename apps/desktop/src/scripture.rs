//! Bible passages: the translations on this computer, and showing a
//! passage as slides. Lucerna brings no translation along; the operator
//! gets one from the list below or adds a file. Until then nothing about
//! scripture shows in Present.

use crate::language::{t, tf, tr};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use gpui::{App, AppContext as _, Entity, Global};
use lucerna_bible::{Bible, Passage, Reference, SlideVerses, Verse};
use lucerna_core::{
    Color, Command, Element, HAlign, Item, REFERENCE, Rect, Run, RunFormat, Slide, SlideId, Slot,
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
        name: tr!("King James Version"),
        short: "KJV",
        about: tr!("English, 1769. In the United Kingdom the Crown holds the rights."),
        file: "eng-kjv.osis.xml",
    },
    Offer {
        name: tr!("World English Bible"),
        short: "WEB",
        about: tr!("English of today. God\u{2019}s name is written Yahweh."),
        file: "eng-web.usfx.xml",
    },
    Offer {
        name: tr!("Berean Standard Bible"),
        short: "BSB",
        about: tr!("English of today."),
        file: "eng-bsb.usfx.xml",
    },
    Offer {
        name: tr!("American Standard Version"),
        short: "ASV",
        about: tr!("English, 1901."),
        file: "eng-asv.zefania.xml",
    },
    Offer {
        name: tr!("Reina-Valera 1909"),
        short: "RV1909",
        about: tr!("Spanish, 1909."),
        file: "spa-rv1909.usfx.xml",
    },
    Offer {
        name: tr!("Luther 1912"),
        short: "LUT1912",
        about: tr!("German, 1912."),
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

/// The chapter that was put on the screens last, outside the run of show.
#[derive(Debug, Clone)]
pub struct Shown {
    /// The book's place in the translation, and the chapter.
    pub book: usize,
    pub chapter: usize,
    /// The first and last verse on each slide.
    pub slides: Vec<(usize, usize)>,
    item: Arc<Item>,
    /// How it was made: another look or translation makes it anew.
    look: ScriptureSetting,
}

#[derive(Default)]
struct Scripture {
    list: Vec<Kept>,
    /// The translation in use, once read.
    bible: Option<(String, Arc<Bible>)>,
    shown: Option<Shown>,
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
    let bibles = list.iter().map(|k| file(&k.id)).collect();
    cx.background_spawn(async move { crate::spelling::load(bibles) })
        .detach();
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
        let read = cx
            .background_spawn(async move {
                // Made ready to search too, so the first search is quick.
                Bible::load(&path).inspect(|b| {
                    b.searchable();
                })
            })
            .await;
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
        t("Bible")
    } else {
        &id
    });
    std::fs::create_dir_all(folder()).map_err(|e| e.to_string())?;
    // Another program or a stop halfway must not leave half a Bible.
    let part = path.with_extension("part");
    std::fs::write(&part, bible.to_text())
        .and_then(|()| std::fs::rename(&part, &path))
        .map_err(|e| tf("Could not save it: {e}", &[&e]))
}

/// Fetches a translation and keeps it. Runs in the background.
pub fn fetch(offer: &Offer) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();
    let lost = |e: ureq::Error| tf("Could not get the {}: {e}", &[&offer.name, &e]);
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
    bible.rights = t("Public domain").into();
    keep(&bible)
}

/// Reads the operator's own file and keeps it. Runs in the background.
pub fn add_file(path: &Path) -> Result<(), String> {
    let name = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let text = std::fs::read_to_string(path)
        .map_err(|e| tf("Could not read {name}: {e}", &[&name, &e]))?;
    let bible = lucerna_bible::read(&name, &text).map_err(|e| tf("{name}: {e}", &[&name, &e]))?;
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
    /// The slide the first verse asked for is on: a passage shown on the
    /// fly has the rest of its chapter around it.
    pub first: usize,
    book: String,
    short: String,
}

impl Looked {
    fn new(passage: Passage, each: usize, short: &str) -> Self {
        Looked {
            label: lucerna_bible::label(&passage.book, &passage.verses),
            slides: lucerna_bible::slides(&passage.verses, each, ROOM),
            first: 0,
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
pub fn look(typed: &str, together: bool, cx: &App) -> Option<Looked> {
    let bible = bible(cx)?;
    let passage = bible.passage(&bible.reference(typed)?)?;
    let each = if together {
        0
    } else {
        usize::from(cx.global::<Scripture>().settings.each)
    };
    Some(Looked::new(passage, each, &bible.short))
}

/// The chapter of what was typed, cut so that a slide starts where the
/// passage does. With `together` the passage goes on as few slides as it fits.
/// The rest goes verse by verse, or as many together as the operator chose. Also its book and chapter. A passage from more than one
/// chapter is only itself.
fn around(typed: &str, together: bool, cx: &App) -> Option<(usize, usize, Looked)> {
    let bible = bible(cx)?;
    let reference = bible.reference(typed)?;
    let asked = bible.passage(&reference)?;
    let each = usize::from(cx.global::<Scripture>().settings.each);
    let asked_each = if together { 0 } else { each };
    let mut looked = Looked::new(asked, asked_each, &bible.short);
    let (book, parts) = (reference.book, reference.parts);
    let chapter = looked.slides.first()?.first()?.chapter;
    let verses: Vec<&Verse> = looked.slides.iter().flatten().collect();
    let (from, to) = (verses.first()?.number, verses.last()?.number);
    if parts.len() == 1 && verses.iter().all(|v| v.chapter == chapter) {
        let whole = bible.passage(&Reference {
            book,
            parts: vec![((chapter, 0), (chapter, usize::MAX))],
        })?;
        let part = |keep: &dyn Fn(usize) -> bool| {
            let verses: Vec<Verse> = whole
                .verses
                .iter()
                .filter(|v| keep(v.number))
                .cloned()
                .collect();
            lucerna_bible::slides(&verses, each.max(1), ROOM)
        };
        let mut slides = part(&|n| n < from);
        looked.first = slides.len();
        slides.append(&mut looked.slides);
        slides.extend(part(&|n| n > to));
        looked.slides = slides;
        looked.label = tf("{} {chapter}", &[&one_book(&whole.book), &chapter]);
    }
    Some((book, chapter, looked))
}

fn one_book(book: &str) -> &str {
    if book == "Psalms" { "Psalm" } else { book }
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

fn made(
    typed: &str,
    together: bool,
    document: &Entity<Document>,
    cx: &App,
) -> Result<Item, String> {
    if list(cx).is_empty() {
        return Err(t("There is no Bible yet. Get one in Library, Bibles").into());
    }
    let looked = look(typed, together, cx)
        .ok_or_else(|| tf("There is no passage \u{201c}{typed}\u{201d}", &[&typed]))?;
    let setting = &cx.global::<Scripture>().settings;
    let template = template(document, setting, cx);
    let mut made = item(&looked, setting, template.as_ref());
    if template.is_none() {
        let font = document.read(cx).new_text_font(cx);
        crate::new_font::on_item(&mut made, font.as_deref());
    }
    Ok(made)
}

/// The template passages are made in, if one is chosen and still there.
fn template(document: &Entity<Document>, look: &ScriptureSetting, cx: &App) -> Option<Template> {
    let templates = document.read(cx).templates();
    templates.iter().find(|t| t.name == look.template).cloned()
}

/// A template with a box for the verses and one for where they are from,
/// to change to taste.
pub fn new_template(name: &str) -> Template {
    let verse = Verse {
        chapter: 3,
        number: 16,
        until: Some(16),
        text: "For God so loved the world, that he gave his only begotten Son.".into(),
    };
    let passage = Passage {
        book: "John".into(),
        verses: vec![verse],
    };
    let looked = Looked::new(passage, 1, "KJV");
    let made = item(&looked, &ScriptureSetting::default(), None);
    Template::from_slide(name, &made.slides[0])
}

/// Adds a passage to the run of show for good, after row `after`. Returns
/// where it went.
pub fn add(
    document: &Entity<Document>,
    typed: &str,
    together: bool,
    after: Option<usize>,
    cx: &mut App,
) -> Result<usize, String> {
    let item = made(typed, together, document, cx)?;
    Ok(document.update(cx, |d, cx| d.add_item(after, item, cx)))
}

/// Shows a passage at once, aside from the run of show, which keeps its
/// place: nothing is added to it. Next goes on through the chapter.
pub fn show(
    document: &Entity<Document>,
    live: &Entity<Live>,
    typed: &str,
    together: bool,
    cx: &mut App,
) -> Result<(), String> {
    if list(cx).is_empty() {
        return Err(t("There is no Bible yet. Get one in Library, Bibles").into());
    }
    let (book, chapter, looked) = around(typed, together, cx)
        .ok_or_else(|| tf("There is no passage \u{201c}{typed}\u{201d}", &[&typed]))?;
    let look = cx.global::<Scripture>().settings.clone();
    let template = template(document, &look, cx);
    let mut item = item(&looked, &look, template.as_ref());
    if template.is_none() {
        let font = document.read(cx).new_text_font(cx);
        crate::new_font::on_item(&mut item, font.as_deref());
    }
    for (n, slide) in item.slides.iter_mut().enumerate() {
        // Another passage is another slide, so it comes in as slides do.
        slide.id = SlideId(((book * 1000 + chapter) * 10_000 + n + 1) as u64);
    }
    let shown = Shown {
        book,
        chapter,
        slides: looked
            .slides
            .iter()
            .map(|s| {
                (
                    s.first().map_or(0, |v| v.number),
                    s.last().map_or(0, |v| v.number),
                )
            })
            .collect(),
        item: Arc::new(item),
        look,
    };
    cx.global_mut::<Scripture>().shown = Some(shown.clone());
    show_slide(live, &shown, looked.first, cx)
}

fn show_slide(
    live: &Entity<Live>,
    shown: &Shown,
    slide: usize,
    cx: &mut App,
) -> Result<(), String> {
    let command = Command::ShowAside(shown.item.clone(), slide);
    live.update(cx, |l, cx| l.try_apply(command, cx))
        .map_err(|problem| tf("Could not show the passage: {problem}", &[&problem]))
}

/// Shows one verse. In the chapter that is on already this only moves to
/// it, if a slide starts with it.
pub fn show_verse(
    document: &Entity<Document>,
    live: &Entity<Live>,
    (book, chapter, verse): (usize, usize, usize),
    cx: &mut App,
) -> Result<(), String> {
    if let Some((shown, _)) = on_screen(live, cx)
        && (shown.book, shown.chapter) == (book, chapter)
        && shown.look == cx.global::<Scripture>().settings
        && let Some(slide) = shown.slides.iter().position(|(from, to)| {
            // Verses put together on a slide are not one verse.
            *from == verse && (shown.look.each != 1 || to == from)
        })
    {
        let shown = shown.clone();
        return show_slide(live, &shown, slide, cx);
    }
    let name = bible(cx)
        .and_then(|b| b.books.get(book).map(|b| b.name.clone()))
        .ok_or(t("The Bible isn\u{2019}t read yet"))?;
    show(
        document,
        live,
        &tf("{name} {chapter}:{verse}", &[&name, &chapter, &verse]),
        false,
        cx,
    )
}

/// The passage on the screens outside the run of show, and its slide.
pub fn on_screen<'a>(live: &Entity<Live>, cx: &'a App) -> Option<(&'a Shown, usize)> {
    let snapshot = live.read(cx).snapshot();
    let aside = snapshot.aside.as_ref()?;
    let shown = cx.try_global::<Scripture>()?.shown.as_ref()?;
    Arc::ptr_eq(&aside.item, &shown.item).then_some((shown, aside.slide))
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
