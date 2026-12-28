//! Light or dark: the page in Setup where it is chosen, and what decides it
//! for each picture of the window. What outputs show doesn't change with it.

use gpui::{Context, Div, Stateful, Window, WindowAppearance, div, prelude::*, px};
use lucerna_storage::settings::ThemeSetting;

use crate::{
    library_lists::listing, library_screen::page, operator::OperatorWindow, theme, ui::detail,
};

const CHOICES: [(ThemeSetting, &str, &str); 3] = [
    (
        ThemeSetting::Dark,
        "Dark",
        "Easy on the eyes in a dim booth",
    ),
    (
        ThemeSetting::Light,
        "Light",
        "Easier to read in a bright room",
    ),
    (
        ThemeSetting::System,
        "Same as the computer",
        "Changes when the computer does",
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
                "Appearance",
                "Colors of this window, and the font new text starts with. The colors don\u{2019}t change \
                 your slides or what the outputs show.",
            ))
            .child(cards)
            .child(self.new_font_row(cx))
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
