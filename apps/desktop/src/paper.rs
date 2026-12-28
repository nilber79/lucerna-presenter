//! Runs of show, songs and presentations on paper: saved as a PDF, which
//! opens so it can be printed or sent.

use crate::language::{look_up, tf};
use gpui::Context;
use lucerna_core::{Element, Item, ItemKind, Presentation};

use crate::{
    folders,
    operator::OperatorWindow,
    pdf::{Look, Pdf},
    shell::show_date,
};

const TITLE: Look = Look {
    size: 20.0,
    bold: true,
    gray: 0.0,
};
const NAME: Look = Look {
    size: 11.5,
    bold: true,
    gray: 0.0,
};
const SMALL: Look = Look {
    size: 9.0,
    bold: false,
    gray: 0.4,
};
const WORDS: Look = Look {
    size: 11.0,
    bold: false,
    gray: 0.0,
};
/// Where names start, right of their numbers.
const IN: f32 = 26.0;

/// A run of show: a line or two for each row, or with every word.
pub fn show(presentation: &Presentation, all_words: bool) -> Option<Vec<u8>> {
    let mut pdf = Pdf::new(&presentation.name)?;
    pdf.text(0.0, Pdf::width(), &presentation.name, TITLE);
    if let Some(date) = &presentation.date {
        pdf.text(0.0, Pdf::width(), &show_date(date), SMALL);
    }
    pdf.space(12.0);
    let mut number = 0;
    for item in &presentation.items {
        if item.kind == ItemKind::Header {
            pdf.space(8.0);
            // Not alone at the end of a page.
            pdf.keep(60.0);
            pdf.text(0.0, Pdf::width(), &item.name, NAME);
            pdf.space(2.0);
            pdf.rule();
            pdf.space(6.0);
            continue;
        }
        number += 1;
        pdf.keep(34.0);
        let kind = match (&item.song, item.slides.len()) {
            (Some(song), _) if !song.details.key.trim().is_empty() => {
                tf("Song, key of {}", &[&song.details.key.trim()])
            }
            (None, 2..) => tf(
                "{}, {} slides",
                &[&look_up(item.kind_name()), &item.slides.len()],
            ),
            _ => look_up(item.kind_name()),
        };
        pdf.at_right(&kind, SMALL, NAME.size);
        pdf.beside(&number.to_string(), SMALL, NAME.size);
        pdf.text(IN, Pdf::width() - IN - 130.0, &item.name, NAME);
        about(&mut pdf, item);
        if all_words {
            pdf.space(4.0);
            words(&mut pdf, item);
        }
        pdf.space(if all_words { 14.0 } else { 8.0 });
    }
    Some(pdf.finish())
}

/// A song or presentation with all its words.
pub fn item(item: &Item) -> Option<Vec<u8>> {
    let mut pdf = Pdf::new(&item.name)?;
    pdf.text(0.0, Pdf::width(), &item.name, TITLE);
    about(&mut pdf, item);
    pdf.space(12.0);
    words(&mut pdf, item);
    Some(pdf.finish())
}

/// Who wrote a song and the order of its parts.
fn about(pdf: &mut Pdf, item: &Item) {
    let wide = Pdf::width() - IN;
    let Some(song) = &item.song else {
        return;
    };
    let order: Vec<String> = song
        .arrangement
        .iter()
        .filter_map(|i| Some(song.parts.get(*i)?.name.clone()))
        .collect();
    if !order.is_empty() {
        pdf.text(IN, wide, &order.join(", "), SMALL);
    }
    let credits = song.details.line();
    if !credits.is_empty() {
        pdf.text(IN, wide, &credits, SMALL);
    }
}

fn words(pdf: &mut Pdf, item: &Item) {
    let wide = Pdf::width() - IN;
    let part = Look {
        bold: true,
        ..SMALL
    };
    let mut block = |name: &str, words: &str, notes: &str| {
        if words.trim().is_empty() && notes.trim().is_empty() {
            return;
        }
        // The name and two lines stay together.
        pdf.keep(48.0);
        pdf.text(IN, wide, name, part);
        pdf.text(IN, wide, words.trim(), WORDS);
        if !notes.trim().is_empty() {
            pdf.text(IN, wide, &tf("Notes: {}", &[&notes.trim()]), SMALL);
        }
        pdf.space(8.0);
    };
    if let Some(song) = &item.song {
        for (index, p) in song.parts.iter().enumerate() {
            if !song.arrangement.is_empty() && !song.arrangement.contains(&index) {
                continue;
            }
            let notes: Vec<&str> = song
                .extras
                .iter()
                .filter(|e| e.part == p.name)
                .map(|e| e.notes.trim())
                .filter(|n| !n.is_empty())
                .collect();
            block(&p.name, &p.text, &notes.join("\n"));
        }
        return;
    }
    for (index, slide) in item.slides.iter().enumerate() {
        let words: Vec<String> = slide
            .elements
            .iter()
            .filter(|e| !e.hidden)
            .filter_map(Element::words)
            .filter(|w| !w.trim().is_empty())
            .collect();
        block(
            &tf("Slide {}", &[&(index + 1)]),
            &words.join("\n"),
            &slide.stage_notes,
        );
    }
}

impl OperatorWindow {
    /// Saves the run of show in `path` as a PDF.
    pub(crate) fn print_show(
        &mut self,
        path: &std::path::Path,
        all_words: bool,
        cx: &mut Context<Self>,
    ) {
        let document = self.document.read(cx);
        let made = if document.path() == Some(path) {
            Ok(document.presentation().clone())
        } else {
            lucerna_storage::open(path)
        };
        match made {
            Ok(presentation) => {
                self.save_pdf(&presentation.name, show(&presentation, all_words), cx)
            }
            Err(error) => self.document.update(cx, |d, cx| {
                d.tell(
                    tf("Could not open that run of show: {error}", &[&error]),
                    cx,
                )
            }),
        }
    }

    /// Saves a library presentation as a PDF.
    pub(crate) fn print_entry(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        match lucerna_storage::library::open(path) {
            Ok(found) => self.print_item(&found, cx),
            Err(error) => self.document.update(cx, |d, cx| {
                d.tell(
                    tf("Could not open that presentation: {error}", &[&error]),
                    cx,
                )
            }),
        }
    }

    /// Saves a song or presentation as a PDF.
    pub(crate) fn print_item(&mut self, found: &Item, cx: &mut Context<Self>) {
        self.save_pdf(&found.name, item(found), cx);
    }

    /// Asks where to save the PDF, saves it and opens it.
    pub(crate) fn save_pdf(&mut self, name: &str, pdf: Option<Vec<u8>>, cx: &mut Context<Self>) {
        let Some(pdf) = pdf else {
            return;
        };
        let name: String = name
            .chars()
            .map(|c| if "<>:\"/\\|?*".contains(c) { '-' } else { c })
            .collect();
        let path = cx.prompt_for_new_path(
            &folders::presentations(),
            Some(&format!("{}.pdf", name.trim())),
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = path.await {
                let saved = std::fs::write(&path, pdf);
                let _ = this.update(cx, |this, cx| {
                    let said = match saved {
                        Ok(()) => {
                            cx.open_with_system(&path);
                            tf("Saved {}", &[&path.display()])
                        }
                        Err(error) => tf("Could not save it: {error}", &[&error]),
                    };
                    this.document.update(cx, |d, cx| d.tell(said, cx));
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use lucerna_core::{PresentationId, Song, SongPart};

    use super::*;

    #[test]
    fn a_run_of_show_fills_as_many_pages_as_it_needs() {
        let song = Song::new(vec![
            SongPart::new(
                "Verse 1",
                "First line\nSecond line \u{2014} \u{201c}quoted\u{201d}",
            ),
            SongPart::new("Chorus", "Chorus line\n\u{c9}toile, \u{41c}\u{438}\u{440}"),
        ]);
        let mut items = vec![Item::row(1, "Before", ItemKind::Header)];
        items.extend((2..40).map(|n| Item::song(n, format!("Song {n}"), song.clone())));
        items.push(Item::row(50, "Lights down", ItemKind::Action(1)));
        let mut presentation = Presentation::new(1, "Sunday", items);
        presentation.id = PresentationId(1);
        presentation.date = Some("2026-12-27".into());
        let short = show(&presentation, false).unwrap();
        let long = show(&presentation, true).unwrap();
        let count = |pdf: &[u8]| pdf.windows(11).filter(|w| w == b"/Type/Page/").count();
        assert!(count(&short) >= 2);
        assert!(count(&long) > count(&short));
        assert!(short.starts_with(b"%PDF-") && short.ends_with(b"%%EOF\n"));
        // To look at by hand.
        if let Some(folder) = std::env::var_os("LUCERNA_PDF") {
            let folder = std::path::PathBuf::from(folder);
            std::fs::write(folder.join("short.pdf"), short).unwrap();
            std::fs::write(folder.join("long.pdf"), long).unwrap();
        }
    }
}
