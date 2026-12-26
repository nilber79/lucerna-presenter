//! The right-click menu of a slide in Present: what takes the show on to
//! the next slide, and what happens when the slide comes on.

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, Pixels, Point, SharedString, Stateful, div,
    prelude::*, px,
};
use lucerna_core::{AtEnd, Cursor, MediaRef, Slide};

use crate::{
    icons::icon,
    operator::{OperatorWindow, Screen},
    outputs_screen::{FADES, fade_label},
    scrollbar::Scrolls,
    text_edit::EditorEvent,
    theme,
    ui::{Field, detail, heading, menu_row, switch},
};

/// A list the menu opens in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opened {
    Actions,
    Transitions,
}

/// The open menu: where, for which slide, and which of its lists is open.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SlideMenu {
    at: Point<Pixels>,
    cursor: Cursor,
    opened: Option<Opened>,
}

type Change = Box<dyn Fn(&mut Slide)>;

/// Whether `media` comes to an end by itself.
pub(crate) fn ends(media: &MediaRef) -> bool {
    !media.is_live() && !crate::media::is_image(&media.path)
}

/// Goes on to the next slide when the slide's video ends, or stops that. A
/// video that loops never ends, so it plays once.
fn set_next_at_end(slide: &mut Slide, on: bool) {
    if let Some(media) = &mut slide.background {
        media.looping = !on;
        media.at_end = if on { AtEnd::Next } else { AtEnd::Hold };
    }
}

/// Whether the slide's video takes the show on when it ends.
pub(crate) fn next_at_end(media: &MediaRef) -> bool {
    !media.looping && media.at_end == AtEnd::Next
}

fn group() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .px_3()
        .py_2()
        .border_t_1()
        .border_color(theme::line_strong())
}

/// A row that opens a list in place: what it sets, and what is chosen.
fn opener(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    chosen: String,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .h(px(30.0))
        .px_1()
        .mx(px(-4.0))
        .rounded_sm()
        .cursor_pointer()
        .hover(|s| s.bg(theme::line()))
        .child(icon(name, 15.0, theme::mist()))
        .child(label)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_right()
                .text_color(theme::mist())
                .child(chosen),
        )
        .child(icon("chevron-down", 14.0, theme::mist()))
}

impl OperatorWindow {
    pub(crate) fn open_slide_menu(
        &mut self,
        at: Point<Pixels>,
        cursor: Cursor,
        cx: &mut Context<Self>,
    ) {
        self.ui.field = None;
        self.ui.slide_menu = Some(SlideMenu {
            at,
            cursor,
            opened: None,
        });
        cx.notify();
    }

    fn toggle_slide_list(&mut self, which: Opened, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.ui.slide_menu {
            menu.opened = (menu.opened != Some(which)).then_some(which);
        }
        cx.notify();
    }

    /// Changes a slide of the open run of show.
    pub(crate) fn change_show_slide(
        &mut self,
        cursor: Cursor,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Slide),
    ) {
        self.document.update(cx, |d, cx| {
            let Some(mut slide) = d.presentation().slide(cursor.item, cursor.slide).cloned() else {
                return;
            };
            change(&mut slide);
            d.set_slide(cursor, slide, cx);
        });
        cx.notify();
    }

    /// The open slide menu.
    pub(crate) fn slide_menu_layer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.ui.slide_menu?;
        let cursor = menu.cursor;
        let presentation = self.document.read(cx).presentation().clone();
        let item = presentation.items.get(cursor.item)?;
        let slide = item.slides.get(cursor.slide)?;
        let song = item.song.is_some();
        let list = div()
            .id("slide-menu")
            .w(px(310.0))
            .rounded_md()
            .bg(theme::raised())
            .border_1()
            .border_color(theme::line_strong())
            .shadow_lg()
            .text_size(px(13.0))
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.field_event(EditorEvent::Done, cx);
                this.ui.slide_menu = None;
                cx.notify();
            }))
            .child(
                div()
                    .px_3()
                    .pt_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(crate::present::describe_slide(&presentation, cursor)),
            )
            .child(div().p_1().child(
                menu_row("slide-menu-edit", "pencil", "Edit in Prepare").on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.ui.slide_menu = None;
                        this.leave_bench(cx);
                        this.selected_item = cursor.item;
                        this.screen = Screen::Prepare;
                        this.open_design(cursor, cx);
                    },
                )),
            ))
            .child(self.slide_menu_next(slide, cursor, song, cx))
            .child(self.slide_menu_start(slide, menu, cx))
            .child(self.slide_menu_background(slide, cursor, song, cx));
        Some(
            gpui::deferred(
                gpui::anchored()
                    .position(menu.at)
                    .snap_to_window_with_margin(px(8.0))
                    .child(list),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }

    /// What takes the show on to the next slide.
    fn slide_menu_next(
        &self,
        slide: &Slide,
        cursor: Cursor,
        song: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut group = group().child(heading("Go to the next slide"));
        // A song's background belongs to the whole song.
        if let Some(media) = slide.background.as_ref().filter(|m| ends(m) && !song) {
            let on = next_at_end(media);
            group = group.child(
                switch("slide-next-video", "When the video ends", on)
                    .h(px(28.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_show_slide(cursor, cx, |s| set_next_at_end(s, !on))
                    })),
            );
        }
        if slide.cue.audio.is_some() {
            let on = slide.cue.next_after_sound;
            group = group.child(
                switch("slide-next-sound", "When the sound ends", on)
                    .h(px(28.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_show_slide(cursor, cx, |s| s.cue.next_after_sound = !on)
                    })),
            );
        }
        group.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .h(px(28.0))
                .child(icon("timer", 15.0, theme::mist()))
                .child("After")
                .child(self.boxed_field(
                    Field::NextAfter(Some(cursor)),
                    &next_after_text(slide.cue.next_after_ms),
                    "Off",
                    cx,
                ))
                .child(detail("seconds"))
                .child(crate::present::info(
                    "slide-next-info",
                    "How long the slide stays up: 7, 0.01 or 1:30. Leave it empty to stay until \
                     you click.",
                )),
        )
    }

    /// What happens when the slide comes on.
    fn slide_menu_start(&self, slide: &Slide, menu: SlideMenu, cx: &mut Context<Self>) -> Div {
        let cursor = menu.cursor;
        let actions = self.sequences.read(cx).list();
        let action = match slide.cue.action {
            None => "None".to_string(),
            Some(id) => actions
                .iter()
                .find(|a| a.id == id)
                .map_or("A deleted action".into(), |a| a.name.clone()),
        };
        let mut choices: Vec<(SharedString, bool, Change)> = Vec::new();
        match menu.opened {
            Some(Opened::Actions) => {
                let now = slide.cue.action;
                choices.push((
                    "None".into(),
                    now.is_none(),
                    Box::new(|s| s.cue.action = None),
                ));
                for a in actions {
                    let id = a.id;
                    choices.push((
                        a.name.clone().into(),
                        now == Some(id),
                        Box::new(move |s| s.cue.action = Some(id)),
                    ));
                }
            }
            Some(Opened::Transitions) => {
                let now = slide.cue.fade_ms;
                choices.push((
                    "As the presentation".into(),
                    now.is_none(),
                    Box::new(|s| s.cue.fade_ms = None),
                ));
                for ms in FADES {
                    choices.push((
                        fade_label(ms).into(),
                        now == Some(ms),
                        Box::new(move |s| s.cue.fade_ms = Some(ms)),
                    ));
                }
            }
            None => {}
        }
        let list = |choices: Vec<(SharedString, bool, Change)>, cx: &mut Context<Self>| {
            let mut list = div()
                .id("slide-menu-list")
                .max_h(px(180.0))
                .scrolls_over("slide-menu-list")
                .rounded_sm()
                .bg(theme::deep_navy());
            for (n, (label, on, change)) in choices.into_iter().enumerate() {
                list = list.child(
                    div()
                        .id(n)
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::line()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change_show_slide(cursor, cx, |s| change(s));
                            if let Some(menu) = &mut this.ui.slide_menu {
                                menu.opened = None;
                            }
                        }))
                        .child(
                            div()
                                .size(px(14.0))
                                .children(on.then(|| icon("check", 14.0, theme::warm_gold()))),
                        )
                        .child(div().flex_1().min_w_0().truncate().child(label)),
                );
            }
            list
        };
        let mut group = group().child(heading("When it comes on")).child(
            opener("slide-menu-action", "zap", "Run action", action).on_click(
                cx.listener(|this, _, _, cx| this.toggle_slide_list(Opened::Actions, cx)),
            ),
        );
        if menu.opened == Some(Opened::Actions) {
            group = group.child(list(std::mem::take(&mut choices), cx));
        }
        group = group.child(self.file_line(
            "slide-menu-sound",
            "music",
            "Play sound",
            slide.cue.audio.as_deref(),
            cx,
            move |this, cx| {
                this.choose_file("Play with the slide", cx, move |this, path, cx| {
                    this.change_show_slide(cursor, cx, |s| s.cue.audio = Some(path))
                })
            },
            move |this, cx| {
                this.change_show_slide(cursor, cx, |s| {
                    s.cue.audio = None;
                    s.cue.next_after_sound = false;
                })
            },
        ));
        let fade = slide
            .cue
            .fade_ms
            .map_or("As the presentation".into(), fade_label);
        group = group.child(
            opener("slide-menu-fade", "blend", "Transition", fade).on_click(
                cx.listener(|this, _, _, cx| this.toggle_slide_list(Opened::Transitions, cx)),
            ),
        );
        if menu.opened == Some(Opened::Transitions) {
            group = group.child(list(choices, cx));
        }
        group
    }

    fn slide_menu_background(
        &self,
        slide: &Slide,
        cursor: Cursor,
        song: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        group()
            .child(heading(if song {
                "Behind the whole song"
            } else {
                "Behind it"
            }))
            .child(self.file_line(
                "slide-menu-background",
                "image",
                "Background",
                slide.background.as_ref().map(|b| b.path.as_str()),
                cx,
                move |this, cx| {
                    this.choose_file("Put behind the slide", cx, move |this, path, cx| {
                        this.change_show_slide(cursor, cx, |s| {
                            s.background = Some(MediaRef::looping(path))
                        })
                    })
                },
                move |this, cx| this.change_show_slide(cursor, cx, |s| s.background = None),
            ))
    }

    /// A row for a file: a click chooses one, the x takes it away.
    #[allow(clippy::too_many_arguments)]
    fn file_line(
        &self,
        id: &'static str,
        name: &'static str,
        label: &'static str,
        path: Option<&str>,
        cx: &mut Context<Self>,
        choose: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        remove: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Div {
        div()
            .flex()
            .items_center()
            .child(
                div()
                    .id(id)
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(30.0))
                    .px_1()
                    .mx(px(-4.0))
                    .rounded_sm()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::line()))
                    .on_click(cx.listener(move |this, _, _, cx| choose(this, cx)))
                    .child(icon(name, 15.0, theme::mist()))
                    .child(div().flex_none().child(label))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_right()
                            .text_color(theme::mist())
                            .child(path.map_or("Choose\u{2026}".into(), |p| {
                                crate::background_bar::media_name(p)
                            })),
                    ),
            )
            .children(path.is_some().then(|| {
                div()
                    .id(ElementId::Name(format!("{id}-remove").into()))
                    .size(px(26.0))
                    .ml_1()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::line()))
                    .tooltip(|_, cx| crate::present::tooltip_view("Take it away".into(), cx))
                    .on_click(cx.listener(move |this, _, _, cx| remove(this, cx)))
                    .child(icon("x", 14.0, theme::mist()))
            }))
    }
}

/// A slide's time as it is typed: "0.01", "7", "1:30".
pub(crate) fn next_after_text(ms: Option<u32>) -> String {
    ms.map_or(String::new(), |ms| {
        crate::present::seconds_text(ms)
            .trim_end_matches(" s")
            .to_string()
    })
}

/// Reads what was typed for a slide's time: nothing (or 0) is off.
pub(crate) fn parse_next_after(text: &str) -> Option<Option<u32>> {
    let text = text.trim().trim_end_matches('s').trim();
    if text.is_empty() || text.eq_ignore_ascii_case("off") {
        return Some(None);
    }
    let ms = (crate::library_lists::parse_seconds(text)? * 1000.0).round();
    let ms = ms.min(24.0 * 3_600_000.0) as u32;
    Some((ms > 0).then_some(ms.max(10)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slides_time_reads_as_typed() {
        assert_eq!(parse_next_after("0.01"), Some(Some(10)));
        assert_eq!(parse_next_after("7 s"), Some(Some(7000)));
        assert_eq!(parse_next_after("1:30"), Some(Some(90_000)));
        assert_eq!(parse_next_after(""), Some(None));
        assert_eq!(parse_next_after("0"), Some(None));
        assert_eq!(parse_next_after("soon"), None);
        for ms in [10, 500, 7000, 90_000, 61_250] {
            assert_eq!(parse_next_after(&next_after_text(Some(ms))), Some(Some(ms)));
        }
    }
}
