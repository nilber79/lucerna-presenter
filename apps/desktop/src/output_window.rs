//! An output window: its layout drawn full screen, at the shape of the
//! output's resolution (letterboxed if that differs from the display's).

use std::time::Duration;

use gpui::{Context, Entity, FontWeight, Subscription, Task, Window, div, prelude::*, px, size};
use lucerna_core::BoxContent;

use crate::{
    layout_view::{self, Inputs},
    live::Live,
    media::Media,
    outputs::{OutputId, Outputs},
    theme,
    timers::Timers,
};

/// Root view of an output window.
pub struct OutputWindow {
    id: OutputId,
    live: Entity<Live>,
    media: Entity<Media>,
    outputs: Entity<Outputs>,
    timers: Entity<Timers>,
    _observers: [Subscription; 4],
    _clock: Task<()>,
}

impl OutputWindow {
    /// Creates the view, redrawing when live state, media or the output's
    /// settings change, and once a second for clocks.
    pub fn new(
        id: OutputId,
        live: Entity<Live>,
        media: Entity<Media>,
        outputs: Entity<Outputs>,
        timers: Entity<Timers>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let observers = [
            cx.observe(&live, |_, _, cx| cx.notify()),
            cx.observe(&media, |_, _, cx| cx.notify()),
            cx.observe(&outputs, |_, _, cx| cx.notify()),
            cx.observe(&timers, |_, _, cx| cx.notify()),
        ];
        let clock = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self {
            id,
            live,
            media,
            outputs,
            timers,
            _observers: observers,
            _clock: clock,
        }
    }
}

impl Render for OutputWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.live.read(cx).snapshot();
        let Some(output) = self
            .outputs
            .read(cx)
            .list()
            .into_iter()
            .find(|o| o.id == self.id)
        else {
            return div().size_full().bg(theme::output_black());
        };
        let layout = crate::layouts::find(&output.layout, cx);
        let outputs = self.outputs.read(cx).layouts(cx);
        let shows_slides = layout
            .boxes
            .iter()
            .any(|b| matches!(b.content, BoxContent::Slide | BoxContent::OutputCopy(_)));
        let (backdrop, animating, overlay) = self.media.update(cx, |media, cx| {
            if !shows_slides {
                return (None, false, None);
            }
            media.audience_drew();
            let backdrop = if snapshot.blanked {
                None
            } else {
                media.backdrop(cx)
            };
            let overlay = media.overlay().then(|| media.measurements());
            (backdrop, media.animating(), overlay)
        });
        // Keep drawing every display refresh while video plays (also when
        // black, so the measurement overlay keeps counting).
        if animating || overlay.is_some() {
            window.request_animation_frame();
        }
        let area = window.viewport_size();
        let screen = layout_view::screen_size(area, output.resolution);
        let timers = self.timers.read(cx).list();
        let mut root = div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::output_black())
            .child(layout_view::draw(
                &layout,
                Inputs {
                    snapshot: &snapshot,
                    backdrop,
                    timers: &timers,
                    outputs: &outputs,
                },
                size(screen.width, screen.height),
            ));
        if let Some(lines) = overlay {
            root = root.child(overlay_box(lines));
        }
        root
    }
}

/// The F9 measurement box in the top-left corner.
fn overlay_box(lines: Vec<String>) -> impl IntoElement {
    div()
        .absolute()
        .top(px(16.0))
        .left(px(16.0))
        .p_3()
        .rounded_md()
        .bg(theme::midnight_navy().opacity(0.85))
        .border_1()
        .border_color(theme::warm_gold())
        .font_family(theme::FONT)
        .text_size(px(16.0))
        .text_color(theme::soft_white())
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::warm_gold())
                .child("Measurements (F9)"),
        )
        .children(lines.into_iter().map(|line| div().child(line)))
}
