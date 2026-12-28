//! Cut, copy and paste in the designer: things on a slide, words of a text
//! box with how they look, and text or pictures from other programs. What
//! was copied last wins, here or elsewhere.

use crate::language::tf;
use gpui::{App, ClipboardEntry, ClipboardItem, Context, Window};
use lucerna_core::{Element, ElementKind, Picture, Rect, RunFormat, TextBox, TextStyle};

use crate::{operator::OperatorWindow, slide_editor::words_of};

/// What was copied in the designer last.
#[derive(Default)]
pub(crate) struct Copied {
    /// What the system's clipboard got, to know whether it is still that.
    text: String,
    what: What,
}

#[derive(Default)]
enum What {
    #[default]
    Nothing,
    /// Things on a slide.
    Elements(Vec<Element>),
    /// Words, as pieces with how long each is and how it looks.
    Words(Vec<(usize, RunFormat)>),
}

/// How the words from `start` to `end` look, piece by piece, without
/// leaning on the look of their box.
fn pieces(text: &TextBox, start: usize, end: usize) -> Vec<(usize, RunFormat)> {
    let style = &text.style;
    let mut at = 0;
    let mut out = Vec::new();
    for run in &text.runs {
        let (from, to) = (at.max(start), (at + run.text.len()).min(end));
        at += run.text.len();
        if from < to {
            let f = run.format.clone();
            out.push((
                to - from,
                RunFormat {
                    font: f.font.or(style.font.clone()),
                    size: f.size.or(Some(style.size)),
                    color: f.color.or(Some(style.color)),
                    bold: f.bold.or(Some(style.bold)),
                    italic: f.italic.or(Some(style.italic)),
                    underline: f.underline.or(Some(style.underline)),
                },
            ));
        }
    }
    out
}

/// Gives the words from `at` on the looks of `pieces`.
fn look_like(text: &mut TextBox, mut at: usize, pieces: &[(usize, RunFormat)]) {
    let style: TextStyle = text.style.clone();
    for (long, look) in pieces {
        text.format_range(at, at + long, |f| {
            *f = look.clone();
            f.follow(&style);
        });
        at += long;
    }
}

/// Where something pasted from another program goes.
const MIDDLE: Rect = Rect {
    x: 0.2,
    y: 0.4,
    width: 0.6,
    height: 0.2,
};

impl OperatorWindow {
    /// Whether there is something to cut or copy.
    pub(crate) fn can_copy(&self, cx: &App) -> bool {
        match self.design.as_ref().and_then(|d| d.editing_words) {
            Some(_) => self.chosen_words(cx).is_some(),
            None => !self.picked(cx).is_empty(),
        }
    }

    /// Copies the selected words, or the selected things, and with `cut`
    /// takes them away.
    pub(crate) fn copy_design(&mut self, cut: bool, cx: &mut Context<Self>) {
        let typing = self.design.as_ref().and_then(|d| d.editing_words);
        let (text, what) = if let Some(index) = typing {
            let Some(range) = self.typed_choice(cx) else {
                return;
            };
            self.commit_typing(cx);
            let slide = self.design_slide(cx);
            let Some(words) = slide
                .as_ref()
                .and_then(|s| self.words_in(s.elements.get(index)?, cx))
            else {
                return;
            };
            let Some(text) = words.text().get(range.clone()).map(str::to_string) else {
                return;
            };
            (text, What::Words(pieces(&words, range.start, range.end)))
        } else {
            if self.copy_cells(cx) {
                self.copied = Copied::default();
                if cut {
                    self.empty_cells(cx);
                }
                return cx.notify();
            }
            let picked = self.picked(cx);
            let Some(slide) = self.design_slide(cx).filter(|_| !picked.is_empty()) else {
                return;
            };
            let all: Vec<Element> = picked.iter().map(|i| slide.elements[*i].clone()).collect();
            (words_of(&all), What::Elements(all))
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        self.copied = Copied { text, what };
        if cut {
            if typing.is_some() {
                self.design_words.update(cx, |e, cx| e.type_in("", cx));
            } else {
                self.delete_selected(cx);
            }
        }
        cx.notify();
    }

    /// Pastes what was copied last. `plain` leaves out how words looked, so
    /// they look like the box they go into.
    pub(crate) fn paste_design(
        &mut self,
        plain: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let text = item.text().unwrap_or_default().replace("\r\n", "\n");
        let own = !text.is_empty() && text == self.copied.text;
        let looks = match &self.copied.what {
            What::Words(pieces) if own && !plain => pieces.clone(),
            _ => Vec::new(),
        };
        if !text.is_empty() && self.paste_in_cells(&text, cx) {
            return;
        }
        if self
            .design
            .as_ref()
            .is_some_and(|d| d.editing_words.is_some())
        {
            if text.is_empty() {
                return;
            }
            let at = self.design_words.read(cx).selection().start;
            self.design_words.update(cx, |e, cx| e.type_in(&text, cx));
            if !looks.is_empty() {
                self.commit_typing(cx);
                self.edit_text(cx, |t| look_like(t, at, &looks));
            }
            return;
        }
        if let What::Elements(copied) = &self.copied.what
            && own
            && !plain
        {
            let copied = copied.clone();
            let pasted = self.paste_elements(copied, cx);
            // The copies stay copied, so a second paste shifts again.
            self.copied.what = What::Elements(pasted);
            return;
        }
        if text.is_empty() {
            let picture = item.into_entries().find_map(|entry| match entry {
                ClipboardEntry::Image(image) => Some(image),
                _ => None,
            });
            if let Some(image) = picture {
                self.paste_picture(&image, cx);
            }
            return;
        }
        let mut words = TextBox::plain(&text);
        look_like(&mut words, 0, &looks);
        self.add_element(ElementKind::Text(words), MIDDLE, cx);
        window.focus(&self.focus, cx);
    }

    /// Keeps a picture from the clipboard in the library's pictures and puts
    /// it on the slide.
    fn paste_picture(&mut self, image: &gpui::Image, cx: &mut Context<Self>) {
        let folder = crate::folders::library().join("Pictures");
        let name = jiff::Zoned::now()
            .strftime("Pasted %Y-%m-%d %H%M%S")
            .to_string();
        let path = folder.join(format!("{name}.{}", image.format.extension()));
        let written =
            std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, &image.bytes));
        if let Err(error) = written {
            self.document.update(cx, |d, cx| {
                d.tell(tf("Could not keep the picture: {error}", &[&error]), cx)
            });
            return;
        }
        self.add_element(
            ElementKind::Picture(Picture {
                fit: lucerna_core::PictureFit::Fit,
                ..Picture::new(path.to_string_lossy())
            }),
            Rect {
                x: 0.25,
                y: 0.25,
                width: 0.5,
                height: 0.5,
            },
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_words_keep_their_look_and_fit_into_the_box_they_go_to() {
        let mut from = TextBox::plain("Welcome to church");
        from.style.italic = true;
        from.style.bold = false;
        from.format_range(0, 7, |f| f.bold = Some(true));
        // "come to"
        let looks = pieces(&from, 3, 10);
        assert_eq!(looks.iter().map(|p| p.0).collect::<Vec<_>>(), [4, 3]);
        let mut to = TextBox::plain("Please come to us");
        to.style.italic = true;
        to.style.bold = false;
        look_like(&mut to, 7, &looks);
        assert_eq!(to.format_at(8).bold, Some(true));
        // What the box does anyway isn't set for the words.
        assert_eq!(to.format_at(8).italic, None);
        assert_eq!(to.format_at(13), RunFormat::default());
        assert_eq!(to.format_at(1), RunFormat::default());
    }
}
