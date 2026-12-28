//! How Present shows the slides of an item: as pictures side by side, as a
//! list with the words beside each picture, or as words alone. All three
//! zoom, and a slide works the same way in each.

use crate::language::{t, tr};
use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, Hsla, MouseButton, MouseDownEvent,
    ScrollEvent, SharedString, Stateful, div, prelude::*, px, size,
};
use lucerna_core::{Cursor, Item, MediaRef, Slide};

use crate::{
    docks::Dock,
    icons::icon,
    media_library::MediaDrag,
    operator::{OperatorWindow, media_tag},
    present::tooltip_view,
    slide, theme,
    ui::{detail, icon_button},
};

/// The room between slides.
const GAP: f32 = 16.0;

/// The smallest and largest zoom, and one step of it.
const ZOOM: (f32, f32) = (0.4, 3.0);
pub(crate) const ZOOM_STEP: f32 = 1.15;

/// The ways to look at slides, by their names in the settings.
const VIEWS: [(&str, &str, &str); 3] = [
    ("grid", "layout-grid", tr!("Grid: the slides side by side")),
    (
        "list",
        "list",
        tr!("List: each slide with its words beside it"),
    ),
    ("lyrics", "type", tr!("Lyrics: only the words")),
];

/// What stands under or beside a slide.
struct Label {
    /// The slide's place, from 0.
    n: usize,
    /// The part of the song.
    part: String,
    /// When it comes on along with a recording.
    time: Option<AnyElement>,
}

/// What a slide is marked with while it is live or comes next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct State {
    live: bool,
    next: bool,
}

impl State {
    fn ring(self) -> Hsla {
        if self.live {
            theme::warm_gold()
        } else if self.next {
            theme::preview_blue()
        } else {
            gpui::transparent_black()
        }
    }
}

/// The words of a slide, a line for each of its lines.
fn words(slide: &Slide) -> String {
    slide
        .elements
        .iter()
        .filter(|e| !e.hidden)
        .filter_map(lucerna_core::Element::words)
        .filter(|w| !w.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
        .replace(lucerna_core::SOFT_BREAK, "\n")
        .replace('\t', "   ")
}

/// Less, the zoom now (a click goes back to the usual size), and more.
pub(crate) fn zoom_control(
    id: &'static str,
    shown: impl Into<SharedString>,
    usual: &'static str,
    cx: &mut Context<OperatorWindow>,
    change: impl Fn(&mut OperatorWindow, Option<f32>, &mut Context<OperatorWindow>) + Copy + 'static,
) -> Div {
    let step =
        |name: &'static str, tip: &'static str, by: f32, cx: &mut Context<OperatorWindow>| {
            icon_button(format!("{id}-{name}"), name, tip, false, true)
                .size(px(28.0))
                .on_click(cx.listener(move |this, _, _, cx| change(this, Some(by), cx)))
        };
    div()
        .flex()
        .flex_none()
        .items_center()
        .child(step(
            "zoom-out",
            t("Zoom out (Ctrl and the wheel)"),
            1.0 / ZOOM_STEP,
            cx,
        ))
        .child(
            div()
                .id(ElementId::Name(format!("{id}-usual").into()))
                .w(px(44.0))
                .text_center()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .cursor_pointer()
                .hover(|s| s.text_color(theme::soft_white()))
                .tooltip(move |_, cx| tooltip_view(usual.into(), cx))
                .on_click(cx.listener(move |this, _, _, cx| change(this, None, cx)))
                .child(shown.into()),
        )
        .child(step(
            "zoom-in",
            t("Zoom in (Ctrl and the wheel)"),
            ZOOM_STEP,
            cx,
        ))
}

/// How much one turn of the wheel with Ctrl zooms, if it does.
pub(crate) fn wheel_zoom(e: &ScrollEvent, cx: &gpui::App) -> Option<f32> {
    if !e.modifiers.secondary(cx) {
        return None;
    }
    let lines = f32::from(e.delta.pixel_delta(px(20.0)).y) / 60.0;
    (lines != 0.0).then(|| ZOOM_STEP.powf(lines.clamp(-3.0, 3.0)))
}

/// `now` zoomed by `by`, in whole steps: letters are drawn anew for every
/// size, and each size stays in the graphics memory, so a wheel turned
/// back and forth must come by the same few sizes. `turn` keeps what is
/// left of a step, for wheels and touchpads that send little by little.
pub(crate) fn step_zoom(now: f32, by: f32, range: (f32, f32), turn: &mut f32) -> f32 {
    *turn += by.ln() / ZOOM_STEP.ln();
    let steps = if turn.abs() > 0.999 {
        turn.round()
    } else {
        0.0
    };
    *turn -= steps;
    if steps == 0.0 {
        return now;
    }
    let at = |zoom: f32| zoom.ln() / ZOOM_STEP.ln();
    ZOOM_STEP.powf((at(now).round() + steps).clamp(at(range.0).ceil(), at(range.1).floor()))
}

impl OperatorWindow {
    /// What a slide has behind it and does by itself, as tags in the corner of
    /// its picture.
    pub(crate) fn slide_marks(&self, slide: &Slide, cx: &Context<Self>) -> Div {
        let cue = &slide.cue;
        let tag = |name: &'static str| {
            media_tag()
                .h(px(16.0))
                .child(icon(name, 11.0, theme::ink()))
        };
        let mut marks = div().flex().flex_none().items_center().gap(px(3.0));
        if let Some(ms) = cue.next_after_ms {
            marks = marks.child(
                tag("timer")
                    .id("timer-tag")
                    .child(crate::present::seconds_text(ms))
                    .tooltip(|_, cx| {
                        tooltip_view(t("Goes to the next slide after this time").into(), cx)
                    }),
            );
        }
        if !cue.steps.is_empty() {
            let count = cue.steps.len();
            let told: Vec<String> = cue
                .steps
                .iter()
                .map(|s| self.slide_step_label(s, cx))
                .collect();
            let told = told.join("\n");
            marks = marks.child(
                tag("zap")
                    .id("steps-tag")
                    .when(count > 1, |d| d.child(count.to_string()))
                    .tooltip(move |_, cx| tooltip_view(told.clone(), cx)),
            );
        }
        if let Some(sound) = &cue.audio {
            let name = crate::background_bar::media_name(sound);
            marks = marks.child(
                tag("music")
                    .id("sound-tag")
                    .tooltip(move |_, cx| tooltip_view(name.clone(), cx))
                    .when(cue.next_after_sound, |d| {
                        d.child(icon("skip-forward", 11.0, theme::ink()))
                    }),
            );
        }
        marks.children(slide.background.as_ref().map(|b| {
            crate::operator::video_tag(&b.path)
                .h(px(16.0))
                .when(crate::slide_menu::next_at_end(b), |d| {
                    d.child(icon("skip-forward", 11.0, theme::ink()))
                })
        }))
    }

    pub(crate) fn zoom_present(&mut self, by: Option<f32>, cx: &mut Context<Self>) {
        let was = self.settings.read(cx).get().present_zoom;
        let zoom = by.map_or(1.0, |by| step_zoom(was, by, ZOOM, &mut self.ui.zoom_turn));
        if zoom == was {
            return;
        }
        self.settings
            .update(cx, |s, cx| s.update_soon(|s| s.present_zoom = zoom, cx));
        cx.notify();
    }

    /// The view buttons and the zoom, over the slides.
    pub(crate) fn view_controls(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get();
        let (view, zoom) = (settings.present_view.clone(), settings.present_zoom);
        let mut row = div().flex().flex_none().items_center().gap_1();
        for (name, picture, tip) in VIEWS {
            row = row.child(
                icon_button(format!("view-{name}"), picture, t(tip), view == name, true)
                    .size(px(30.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings
                            .update(cx, |s, cx| s.update(|s| s.present_view = name.into(), cx));
                        cx.notify();
                    })),
            );
        }
        row.child(div().w(px(8.0))).child(zoom_control(
            "present-zoom",
            format!("{:.0}%", zoom * 100.0),
            t("Back to 100%"),
            cx,
            |this, by, cx| this.zoom_present(by, cx),
        ))
    }

    /// Every slide of `item`, in the view chosen.
    pub(crate) fn slide_view(&self, item: &Item, index: usize, cx: &mut Context<Self>) -> Div {
        if item.slides.is_empty() {
            return div().child(detail(t("No slides in this item.")));
        }
        let (view, zoom) = {
            let settings = self.settings.read(cx).get();
            (
                settings.present_view.clone(),
                settings.present_zoom.clamp(ZOOM.0, ZOOM.1),
            )
        };
        let docks =
            self.dock_width(Dock::PresentLeft, cx) + self.dock_width(Dock::PresentRight, cx);
        let room = f32::from(self.viewport.width) - docks - 64.0;
        // At the usual size, as many columns as fill the room with slides
        // about this wide.
        let column = |wanted: f32| {
            let columns = (room / wanted).round().max(1.0);
            let usual = (room - GAP * (columns - 1.0)) / columns;
            (usual * zoom).min(room).floor().max(90.0)
        };
        let (live, preview) = {
            let live = self.live.read(cx);
            (live.snapshot().shown_cursor(), live.preview())
        };
        let mut all = div();
        all = match view.as_str() {
            "list" => all.flex().flex_col().gap_1(),
            _ => all.flex().flex_wrap().gap(px(GAP)),
        };
        for (n, s) in item.slides.iter().enumerate() {
            let cursor = Cursor::new(index, n);
            let is_live = live == Some(cursor);
            let state = State {
                live: is_live,
                next: preview == Some(cursor) && !is_live,
            };
            let label = Label {
                n,
                part: if item.song.is_some() {
                    item.slide_label(n)
                } else {
                    String::new()
                },
                time: self.slide_times(item, n, cx),
            };
            let card = match view.as_str() {
                "list" => self.list_row(s, label, state, zoom, cx),
                "lyrics" => self
                    .lyrics_card(s, label, state, zoom, cx)
                    .w(px(column(300.0))),
                _ => self.grid_card(s, label, state, column(250.0), cx),
            };
            all = all.child(self.slide_works(card, cursor, cx));
        }
        // Ctrl and the wheel zoom instead of scrolling, also over the empty
        // room below small slides.
        all.flex_grow(1.)
            .flex_shrink_0()
            .content_start()
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                if let Some(by) = wheel_zoom(e, cx) {
                    cx.stop_propagation();
                    this.zoom_present(Some(by), cx);
                }
            }))
    }

    /// What a click, a right click and a dropped file do with a slide.
    fn slide_works(&self, card: Div, cursor: Cursor, cx: &mut Context<Self>) -> Stateful<Div> {
        card.id(ElementId::Name(
            format!("slide-{}-{}", cursor.item, cursor.slide).into(),
        ))
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            this.live.update(cx, |live, cx| live.show(cursor, cx));
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.open_slide_menu(e.position, cursor, cx);
            }),
        )
        .drag_over::<MediaDrag>(|s, _, _, _| s.opacity(0.6))
        .on_drop(cx.listener(move |this, drag: &MediaDrag, _, cx| {
            let path = drag.path.to_string_lossy().into_owned();
            this.change_show_slide(cursor, cx, |s| {
                if crate::music::is_audio(&path) {
                    s.cue.audio = Some(path);
                } else {
                    s.background = Some(MediaRef::looping(path));
                }
            });
        }))
    }

    fn grid_card(
        &self,
        s: &Slide,
        label: Label,
        state: State,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let picture = width - 6.0;
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap_1()
            .w(px(width))
            .child(self.slide_picture(s, state, picture, true, cx))
            .child(
                div()
                    .px_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.0))
                    .child(format!("{}", label.n + 1))
                    .child(part_name(label.part, state))
                    .children(label.time),
            )
    }

    /// The slide's picture, ringed while it is live or next.
    fn slide_picture(
        &self,
        s: &Slide,
        state: State,
        width: f32,
        marks: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let backdrop = self.slide_backdrop(s, cx);
        let area = size(px(width), px(width / slide::ASPECT));
        div()
            .flex_none()
            .p(px(3.0))
            .rounded_md()
            .bg(state.ring())
            .when(!state.live && !state.next, |d| {
                d.hover(|s| s.bg(theme::line_strong()))
            })
            .child(
                slide::canvas_with_video(&s.elements, s.fill, backdrop, area)
                    .rounded_sm()
                    .children(marks.then(|| {
                        self.slide_marks(s, cx)
                            .absolute()
                            .bottom(px(4.0))
                            .right(px(4.0))
                    })),
            )
    }

    fn list_row(
        &self,
        s: &Slide,
        label: Label,
        state: State,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .px_2()
            .py_1()
            .rounded_md()
            .when(state.live, |d| d.bg(theme::selected()))
            .hover(|s| s.bg(theme::raised()))
            .child(
                div()
                    .w(px(24.0))
                    .flex_none()
                    .text_right()
                    .text_size(px(12.0))
                    .text_color(theme::mist())
                    .child(format!("{}", label.n + 1)),
            )
            .child(self.slide_picture(s, state, 112.0 * zoom, false, cx))
            .when(!label.part.is_empty(), |d| {
                d.child(
                    div()
                        .w(px(84.0))
                        .flex_none()
                        .flex()
                        .text_size(px(12.0))
                        .child(part_name(label.part, state)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px((14.0 * zoom).clamp(11.0, 30.0)))
                    .children(
                        words(s)
                            .lines()
                            .take(((3.0 * zoom).round() as usize).clamp(2, 6))
                            .map(|line| div().truncate().child(line.to_string())),
                    ),
            )
            .children(label.time)
            .child(self.slide_marks(s, cx))
    }

    fn lyrics_card(
        &self,
        s: &Slide,
        label: Label,
        state: State,
        zoom: f32,
        cx: &Context<Self>,
    ) -> Div {
        let text = words(s);
        let color = if label.part.is_empty() {
            theme::line_strong()
        } else {
            theme::part_color(&label.part)
        };
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap_1()
            .p_3()
            .rounded_md()
            .bg(theme::raised())
            .border_2()
            .border_color(if state.live || state.next {
                state.ring()
            } else {
                gpui::transparent_black()
            })
            .hover(|s| s.bg(theme::line()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.0))
                    .child(div().size(px(8.0)).flex_none().rounded_full().bg(color))
                    .child(format!("{}", label.n + 1))
                    .child(part_name(label.part, state))
                    .children(label.time)
                    .child(self.slide_marks(s, cx)),
            )
            .child(if text.is_empty() {
                detail(t("No words"))
            } else {
                div()
                    .text_size(px((15.0 * zoom).clamp(10.0, 40.0)))
                    .child(text)
            })
    }
}

fn part_name(label: String, state: State) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_color(theme::part_color(&label))
        .when(state.live, |d| d.font_weight(FontWeight::SEMIBOLD))
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooming_goes_by_the_same_sizes() {
        let mut turn = 0.0;
        let mut zoom = 1.0;
        let mut seen = std::collections::BTreeSet::new();
        for n in 0..400 {
            // Back and forth, a third of a step at a time and in leaps.
            let by: f32 = [0.33, -0.7, 2.6, -3.0, 1.0][n % 5];
            zoom = step_zoom(zoom, ZOOM_STEP.powf(by), ZOOM, &mut turn);
            assert!((ZOOM.0..=ZOOM.1).contains(&zoom), "{zoom}");
            seen.insert((zoom * 1000.0).round() as i32);
        }
        assert!(seen.len() <= 15, "{seen:?}");
        // A click is one step, and one back is where it was.
        let mut turn = 0.0;
        let up = step_zoom(1.0, ZOOM_STEP, ZOOM, &mut turn);
        assert!((up - ZOOM_STEP).abs() < 1e-4);
        assert!((step_zoom(up, 1.0 / ZOOM_STEP, ZOOM, &mut turn) - 1.0).abs() < 1e-4);
    }
}
