//! Chords for the band, while that add-on is on: its card, the chords in
//! the words of a song, and the key the song is played in.

use gpui::{App, Context, Div, div, prelude::*};
use lucerna_core::{Color, Song};

use crate::{
    chord_view,
    commands_page::told,
    language::{t, tf},
    library_screen::labeled,
    metronome::add_on,
    operator::OperatorWindow,
    settings::AppSettings,
    slide_editor::HexTarget,
    ui::{choice, detail, icon_button, push_button, switch},
};

/// The highest fret to put a capo at.
const FRETS: u8 = 9;

/// Lets every screen know how chords are shown.
pub(crate) fn follow(settings: &gpui::Entity<AppSettings>, cx: &mut App) {
    let chords = settings.read(cx).get().chords.clone();
    let color = chords.color.as_deref().and_then(Color::from_hex);
    chord_view::set_color(color.unwrap_or(chord_view::GOLD));
    chord_view::turn(chords.on);
    crate::layouts::show_chords(chords.on, cx);
}

impl OperatorWindow {
    /// Whether the words box shows chords among the words.
    pub(crate) fn typing_chords(&self, cx: &App) -> bool {
        self.ui.chords_in_words && self.settings.read(cx).get().chords.on
    }

    /// The button over a song's words that shows its chords among them.
    pub(crate) fn chords_button(&self, cx: &mut Context<Self>) -> Option<gpui::Stateful<Div>> {
        if !self.settings.read(cx).get().chords.on {
            return None;
        }
        let on = self.ui.chords_in_words;
        Some(
            icon_button(
                "words-chords",
                "music",
                if on {
                    t("Show only the words")
                } else {
                    t("Show the chords among the words, to write or paste them")
                },
                on,
                true,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                // What was typed is kept as it was meant.
                this.finish_typing(cx);
                this.ui.chords_in_words ^= true;
                this.editing_item = None;
                cx.notify();
            })),
        )
    }

    /// The key a song is played in and its capo, for a song with chords.
    pub(crate) fn song_key(&self, song: &Song, cx: &mut Context<Self>) -> Option<Div> {
        if !self.settings.read(cx).get().chords.on || !song.has_chords() {
            return None;
        }
        let index = self.work_item();
        let written = song.written_key();
        let name = |steps: i8| {
            let sign = if steps > 0 { "+" } else { "" };
            match (written, steps) {
                (Some(key), 0) => tf("{} (as written)", &[&key.name()]),
                (Some(key), _) => format!("{} ({sign}{steps})", key.up(steps.into()).name()),
                (None, 0) => t("As written").into(),
                (None, _) => format!("{sign}{steps}"),
            }
        };
        let keys = (-5..=6)
            .map(|steps| {
                choice(name(steps), move |this: &mut Self, _, cx| {
                    this.change_details(index, move |d| d.steps = steps, cx)
                })
            })
            .collect();
        let fret = |capo: u8| match capo {
            0 => t("No capo").to_string(),
            capo => tf("Fret {}", &[&capo]),
        };
        let frets = (0..=FRETS)
            .map(|capo| {
                choice(fret(capo), move |this: &mut Self, _, cx| {
                    this.change_details(index, move |d| d.capo = capo, cx)
                })
            })
            .collect();
        let details = &song.details;
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(detail(t("Play in")))
                .child(self.dropdown("song-play-in", name(details.steps), 160.0, keys, cx))
                .child(detail(t("Capo")))
                .child(told(
                    self.dropdown("song-capo", fret(details.capo), 116.0, frets, cx),
                    "song-capo-info",
                    t(
                        "Play in moves every chord of this song to another key. With a capo, the \
                         band\u{2019}s screen has the chords to finger, and the song still sounds \
                         in the key you picked.",
                    ),
                )),
        )
    }

    fn change_details(
        &mut self,
        index: usize,
        change: impl FnOnce(&mut lucerna_core::SongDetails),
        cx: &mut Context<Self>,
    ) {
        self.undoable(cx, |d, cx| {
            d.change_song(index, cx, |s| change(&mut s.details))
        });
        self.save_library_copy(index, cx);
    }

    /// The card of the chords in the add-ons.
    pub(crate) fn chords_card(&self, cx: &mut Context<Self>) -> Div {
        let setting = self.settings.read(cx).get().chords.clone();
        let on = setting.on;
        let turn = switch("add-on-chords", if on { t("On") } else { t("Off") }, on).on_click(
            cx.listener(move |this, _, _, cx| {
                if this.may_set_up(cx) {
                    this.finish_typing(cx);
                    this.editing_item = None;
                    this.change_chords(|c| c.on = !on, cx);
                }
            }),
        );
        let card = add_on(
            "music",
            t("Chords"),
            t(
                "Shows the band the chords above the words, in any key. It adds a Chords button \
                 over the words of a song in Prepare, and the layout Words with chords for the \
                 output the band sees.",
            ),
            turn,
        );
        if !on {
            return card;
        }
        let color = setting.color.as_deref().and_then(Color::from_hex);
        card.child(self.chords_shown_on(cx)).child(labeled(
            t("Color"),
            self.color_button(
                "chords-color",
                HexTarget::Chords,
                Some(color.unwrap_or(chord_view::GOLD)),
                cx,
            ),
        ))
    }

    /// Which outputs show the chords: they need a layout with them.
    fn chords_shown_on(&self, cx: &mut Context<Self>) -> Div {
        let outputs = self.outputs.read(cx);
        let layouts = outputs.layouts(cx);
        let with: Vec<String> = outputs
            .list()
            .iter()
            .filter(|o| {
                let layout = layouts.iter().find(|(id, _)| *id == o.id);
                layout.is_some_and(|(_, l)| shows_chords(l))
            })
            .map(|o| o.name.clone())
            .collect();
        let told = if with.is_empty() {
            t("No output shows chords yet. In Outputs, give the band\u{2019}s output the layout Words with \
               chords, or your own with a box for them.")
            .to_string()
        } else {
            tf("Shown on: {}", &[&with.join(", ")])
        };
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(detail(told).flex_1().min_w_0())
            .child(
                push_button("chords-outputs", Some("monitor"), t("Outputs"), false).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.go_to(crate::library_screen::Section::Outputs, cx)
                    }),
                ),
            )
    }

    /// The chords got another color; none is Lucerna's own.
    pub(crate) fn color_chords(&mut self, color: Option<Color>, cx: &mut Context<Self>) {
        self.change_chords(|c| c.color = color.map(|c| c.to_hex()), cx);
    }

    fn change_chords(
        &mut self,
        change: impl FnOnce(&mut lucerna_storage::settings::ChordsSetting),
        cx: &mut Context<Self>,
    ) {
        self.settings
            .update(cx, |s, cx| s.update(|s| change(&mut s.chords), cx));
        let settings = self.settings.clone();
        follow(&settings, cx);
        cx.notify();
    }
}

/// Whether `layout` has a box with chords.
fn shows_chords(layout: &lucerna_core::Layout) -> bool {
    use lucerna_core::BoxContent::{CurrentChords, NextChords};
    let chords = |b: &lucerna_core::LayoutBox| matches!(b.content, CurrentChords | NextChords);
    layout.boxes.iter().any(chords)
}
