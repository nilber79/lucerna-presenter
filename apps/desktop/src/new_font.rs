//! The font for new text: chosen in Setup, Appearance, and put into what is
//! made from then on. What was there before keeps its look.

use crate::language::t;
use gpui::{App, Context, Div, div, prelude::*, px};
use lucerna_core::{Element, ElementKind, Item};

use crate::{
    operator::OperatorWindow,
    present::info,
    settings::AppSettings,
    theme,
    ui::{choice, heading},
};

/// Gives an element's words `font`, unless they have one of their own.
pub(crate) fn on_element(element: &mut Element, font: Option<&str>) {
    let Some(font) = font else {
        return;
    };
    let style = match &mut element.kind {
        ElementKind::Text(text) => &mut text.style,
        ElementKind::Data(data) => &mut data.style,
        _ => return,
    };
    style.font.get_or_insert_with(|| font.to_string());
}

/// Gives a new song or presentation `font`. One in a template keeps the
/// template's.
pub(crate) fn on_item(item: &mut Item, font: Option<&str>) {
    if font.is_none() {
        return;
    }
    if let Some(song) = &mut item.song {
        if song.template.is_some() {
            return;
        }
        // The look of one slide is the look of the whole song.
        let Some(mut slide) = song.slides().into_iter().next() else {
            return;
        };
        for element in &mut slide.elements {
            on_element(element, font);
        }
        song.set_slide(0, &slide);
        item.rebuild();
        return;
    }
    for slide in &mut item.slides {
        for element in &mut slide.elements {
            on_element(element, font);
        }
    }
}

/// The font chosen for new text; `None` is Lucerna's own.
pub(crate) fn chosen(settings: &gpui::Entity<AppSettings>, cx: &App) -> Option<String> {
    settings.read(cx).get().new_text_font.clone()
}

impl OperatorWindow {
    /// Reads the names of the fonts, once.
    pub(crate) fn read_fonts(&mut self, cx: &App) {
        if self.font_names.is_empty() {
            self.font_names = cx.text_system().all_font_names();
            self.font_names.sort();
            self.font_names.dedup();
        }
    }

    /// Where the font is chosen.
    pub(crate) fn new_font_row(&self, cx: &mut Context<Self>) -> Div {
        let font = chosen(&self.settings, cx);
        let missing = font
            .as_ref()
            .is_some_and(|f| !self.font_names.is_empty() && !self.font_names.contains(f));
        let choices = std::iter::once(theme::FONT.to_string())
            .chain(
                self.font_names
                    .iter()
                    .filter(|n| *n != theme::FONT)
                    .cloned(),
            )
            .map(|name| {
                let font = (name != theme::FONT).then(|| name.clone());
                choice(name, move |this: &mut Self, _, cx| {
                    let font = font.clone();
                    this.settings
                        .update(cx, |s, cx| s.update(|s| s.new_text_font = font, cx))
                })
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(heading(t("Font for new text")))
                    .child(info(
                        "new-font",
                        t(
                            "New text boxes, tables, presentations, songs, templates and Bible \
                         passages start with this font. What you have already stays as it is, and \
                         a template keeps its own font. Any font that is installed on this \
                         computer is in the list.",
                        ),
                    )),
            )
            .child(self.dropdown(
                "new-font",
                font.unwrap_or_else(|| theme::FONT.into()),
                260.0,
                choices,
                cx,
            ))
            .children(missing.then(|| {
                div()
                    .text_size(px(12.0))
                    .text_color(theme::soft_gold())
                    .child(t("That font isn\u{2019}t installed on this computer."))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lucerna_core::{DataBox, Rect, Slide, Song, SongPart, Template};

    fn font_of(element: &Element) -> Option<String> {
        element.text_box()?.style.font.clone()
    }

    #[test]
    fn a_new_song_has_the_font_on_every_slide() {
        let parts = vec![SongPart::new("Verse 1", "One\nTwo\nThree\nFour")];
        let mut item = Item::song(1, "New", Song::new(parts));
        on_item(&mut item, Some("Arial"));
        assert_eq!(item.slides.len(), 2);
        for slide in &item.slides {
            assert_eq!(font_of(&slide.elements[0]).as_deref(), Some("Arial"));
        }
    }

    #[test]
    fn an_empty_new_song_keeps_the_font_for_words_to_come() {
        let mut item = Item::song(1, "New", Song::new(vec![SongPart::new("Verse 1", "")]));
        on_item(&mut item, Some("Arial"));
        let song = item.song.as_mut().unwrap();
        song.parts[0].text = "Words".into();
        assert_eq!(
            font_of(&song.slides()[0].elements[0]).as_deref(),
            Some("Arial")
        );
    }

    #[test]
    fn fonts_of_their_own_and_templates_stay() {
        let mut slide = Slide::text(1, "Words");
        slide.elements[0].text_box_mut().unwrap().style.font = Some("Georgia".into());
        let mut item = Item::new(1, "New", vec![slide.clone()]);
        on_item(&mut item, Some("Arial"));
        assert_eq!(
            font_of(&item.slides[0].elements[0]).as_deref(),
            Some("Georgia")
        );
        let mut song = Song::new(vec![SongPart::new("Verse 1", "One")]);
        song.template = Some(Template::from_slide("Mine", &Slide::text(1, "Words")));
        let mut item = Item::song(1, "New", song.clone());
        on_item(&mut item, Some("Arial"));
        assert_eq!(item.song.unwrap().template, song.template);
    }

    #[test]
    fn a_new_table_has_the_font() {
        let mut table = Element::new(ElementKind::Data(DataBox::default()), Rect::FULL);
        on_element(&mut table, Some("Arial"));
        let ElementKind::Data(data) = &table.kind else {
            panic!("a table");
        };
        assert_eq!(data.style.font.as_deref(), Some("Arial"));
    }
}
