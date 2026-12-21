//! The stage display: current and next slide, notes and a clock, for the
//! people on stage. Built only from `StageView`.

use std::time::Duration;

use gpui::{
    Context, Div, Entity, FontWeight, Pixels, Size, Subscription, Task, Window, div, prelude::*,
    px, size,
};
use lucerna_core::{LiveSnapshot, StageSlide, StageView};

use crate::{live::Live, slide, theme};

/// Root view of a stage output window.
pub struct StageWindow {
    live: Entity<Live>,
    _observe: Subscription,
    _clock: Task<()>,
}

impl StageWindow {
    /// Creates the view, redrawing on live changes and once a second for the
    /// clock.
    pub fn new(live: Entity<Live>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&live, |_, _, cx| cx.notify());
        let clock = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self {
            live,
            _observe: observe,
            _clock: clock,
        }
    }
}

impl Render for StageWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.live.read(cx).snapshot();
        let area = window.viewport_size();
        let unit = (f32::from(area.height) / 60.0).max(8.0);
        stage_screen(&snapshot, area, unit).size_full()
    }
}

/// The stage display for `snapshot`, laid out for an area of `area`,
/// with text sized from `unit`. The operator window draws it small in its
/// monitor boxes.
pub fn stage_screen(snapshot: &LiveSnapshot, area: Size<Pixels>, unit: f32) -> Div {
    let view = StageView::from_snapshot(snapshot);
    let width = f32::from(area.width);
    let height = f32::from(area.height);
    let audience = if snapshot.blanked {
        ("Audience: blank", theme::warm_gold())
    } else if !view.audience_sees_slide {
        ("Audience: nothing showing", theme::mist())
    } else {
        ("Audience: showing slide", theme::soft_white())
    };
    let clock = jiff::Zoned::now().strftime("%H:%M:%S").to_string();

    let top = div()
        .flex()
        .justify_between()
        .items_center()
        .text_size(px(unit * 2.2))
        .child(div().text_color(audience.1).child(audience.0))
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::soft_white())
                .child(clock),
        );

    let current_size = slide::fit(size(px(width * 0.62), px(height * 0.62)));
    let next_size = slide::fit(size(px(width * 0.32), px(height * 0.32)));

    div()
        .w(area.width)
        .h(area.height)
        .overflow_hidden()
        .flex()
        .flex_col()
        .gap(px(unit))
        .p(px(unit * 1.5))
        .bg(theme::midnight_navy())
        .font_family(theme::FONT)
        .text_color(theme::soft_white())
        .child(top)
        .child(
            div()
                .flex()
                .gap(px(unit * 1.5))
                .child(panel("Now", view.current.as_ref(), current_size, unit))
                .child(panel("Next", view.next.as_ref(), next_size, unit)),
        )
        .child(notes(view.current.as_ref(), unit))
}

fn panel(
    title: &'static str,
    stage_slide: Option<&StageSlide>,
    canvas: gpui::Size<gpui::Pixels>,
    unit: f32,
) -> Div {
    let heading = match stage_slide {
        Some(stage_slide) => format!("{title} · {}", stage_slide.item_name),
        None => title.to_string(),
    };
    let elements = stage_slide.map(|s| s.elements.as_slice()).unwrap_or(&[]);
    div()
        .flex()
        .flex_col()
        .gap(px(unit * 0.5))
        .child(
            div()
                .text_size(px(unit * 1.8))
                .text_color(theme::mist())
                .child(heading),
        )
        .child(slide::canvas(elements, canvas))
}

fn notes(current: Option<&StageSlide>, unit: f32) -> Div {
    let text = current.map(|s| s.notes.as_str()).unwrap_or_default();
    div()
        .flex_1()
        .p(px(unit))
        .rounded(px(unit * 0.5))
        .bg(theme::deep_navy())
        .text_size(px(unit * 2.4))
        .text_color(if text.is_empty() {
            theme::slate()
        } else {
            theme::gold_light()
        })
        .child(if text.is_empty() {
            "No notes".to_string()
        } else {
            text.to_string()
        })
}
