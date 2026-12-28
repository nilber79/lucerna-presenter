//! Light or dark: the page in Setup where it is chosen, and what decides it
//! for each picture of the window. What outputs show doesn't change with it.

use crate::language::{LANGUAGES, t, tr};
use gpui::{Context, Div, Stateful, Window, WindowAppearance, div, prelude::*, px};
use lucerna_storage::settings::ThemeSetting;

use crate::{
    library_lists::listing,
    library_screen::page,
    operator::OperatorWindow,
    present::info,
    theme,
    ui::{choice, detail, heading},
};

const CHOICES: [(ThemeSetting, &str, &str); 3] = [
    (
        ThemeSetting::Dark,
        tr!("Dark"),
        tr!("Easy on the eyes in a dim booth"),
    ),
    (
        ThemeSetting::Light,
        tr!("Light"),
        tr!("Easier to read in a bright room"),
    ),
    (
        ThemeSetting::System,
        tr!("Same as the computer"),
        tr!("Changes when the computer does"),
    ),
];

/// Whether the system asks for light windows.
fn system_is_light(window: &Window) -> bool {
    matches!(
        window.appearance(),
        WindowAppearance::Light | WindowAppearance::VibrantLight
    )
}

impl OperatorWindow {
    /// Has the window drawn in the theme that was chosen.
    pub(crate) fn follow_theme(&self, window: &Window, cx: &gpui::App) {
        theme::set_light(match self.settings.read(cx).get().theme {
            ThemeSetting::Dark => false,
            ThemeSetting::Light => true,
            ThemeSetting::System => system_is_light(window),
        });
    }

    pub(crate) fn appearance_section(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let now = self.settings.read(cx).get().theme;
        let mut cards = div().flex().flex_wrap().gap_4();
        for (theme, name, about) in CHOICES {
            let (name, about) = (t(name), t(about));
            let light = match theme {
                ThemeSetting::Dark => false,
                ThemeSetting::Light => true,
                ThemeSetting::System => system_is_light(window),
            };
            let on = now == theme;
            cards = cards.child(
                div()
                    .id(name)
                    .w(px(220.0))
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .rounded_md()
                    .border_2()
                    .border_color(if on {
                        theme::preview_blue()
                    } else {
                        theme::line()
                    })
                    .bg(theme::deep_navy())
                    .cursor_pointer()
                    .when(!on, |d| d.hover(|s| s.border_color(theme::mist())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings
                            .update(cx, |s, cx| s.update(|s| s.theme = theme, cx));
                        cx.refresh_windows();
                    }))
                    .child(sample(light))
                    .child(name)
                    .child(detail(about)),
            );
        }
        listing("appearance")
            .child(page(
                t("Appearance"),
                t("Colors and language of this window, and the font new text starts with. The colors don\u{2019}t change \
                 your slides or what the outputs show."),
            ))
            .child(cards)
            .child(self.language_row(cx))
            .child(self.new_font_row(cx))
    }

    /// Where the language of the interface is chosen.
    fn language_row(&self, cx: &mut Context<Self>) -> Div {
        let own = |code: Option<&str>| match code {
            None => t("Same as the computer").to_string(),
            Some(code) => LANGUAGES
                .iter()
                .find(|l| l.code == code)
                .map_or("English", |l| l.name)
                .to_string(),
        };
        let codes = [None, Some("en")];
        let choices = codes
            .into_iter()
            .chain(LANGUAGES.iter().map(|l| Some(l.code)))
            .map(|code| {
                choice(own(code), move |this: &mut Self, _, cx| {
                    let code = code.map(str::to_string);
                    crate::language::choose(code.as_deref());
                    this.settings
                        .update(cx, |s, cx| s.update(|s| s.language = code, cx));
                    cx.refresh_windows();
                })
            })
            .collect();
        let now = own(self.settings.read(cx).get().language.as_deref());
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
                    .child(heading(t("Language")))
                    .child(info(
                        "language-info",
                        t(
                            "The language of Lucerna itself. Your songs, slides and names stay as \
                             you wrote them. If a word reads wrong, please \
                             report it on Lucerna\u{2019}s page on GitHub.",
                        ),
                    )),
            )
            .child(self.dropdown("language", now, 260.0, choices, cx))
    }
}

/// The window, very small, in one of the themes.
fn sample(light: bool) -> Div {
    let color = |of: fn() -> gpui::Hsla| theme::in_theme(light, of);
    let bar = |width: f32, of: fn() -> gpui::Hsla| {
        div().w(px(width)).h(px(6.0)).rounded_sm().bg(color(of))
    };
    let list = div()
        .w(px(58.0))
        .h_full()
        .p_2()
        .flex()
        .flex_col()
        .gap_2()
        .bg(color(theme::deep_navy))
        .border_r_1()
        .border_color(color(theme::line))
        .child(bar(38.0, theme::soft_white))
        .child(bar(30.0, theme::mist))
        .child(bar(34.0, theme::mist));
    let slides =
        div()
            .flex_1()
            .p_2()
            .flex()
            .gap_2()
            .children([theme::warm_gold, theme::line_strong].map(|edge| {
                div()
                    .w(px(52.0))
                    .h(px(30.0))
                    .rounded_sm()
                    .bg(theme::output_black())
                    .border_2()
                    .border_color(color(edge))
            }));
    div()
        .h(px(96.0))
        .flex()
        .overflow_hidden()
        .rounded_sm()
        .border_1()
        .border_color(color(theme::line_strong))
        .bg(color(theme::midnight_navy))
        .child(list)
        .child(slides)
}
